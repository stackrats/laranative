// Package push sends push notifications from the app's server: to Android phones through Firebase
// Cloud Messaging, and to iPhones through APNs, Apple's push service, with the phones' tokens kept
// per user.
//
// The phone signs in (package account) and sends its token with [ShareToken]; the server's route,
// in routes/api.go behind the phones' tokens, keeps it, with the sign-in it came with (the hash of
// the phone's device token):
//
//	route.Post("/laranative/push-tokens", func(r *web.Request) *web.Response {
//		user := auth.User[models.User](r.Context())
//		if err := push.KeepTokenFrom(r, strconv.FormatInt(user.ID, 10)); err != nil {
//			return web.Fail(err)
//		}
//		return web.NoContent()
//	})
//
// As the phone signs out, its sign-in's push tokens are forgotten, so it's sent nothing more of the
// account's: the sign-out route calls [ForgetTokensFrom] beside account.RevokeToken, and
// [ForgetUser] goes with account.RevokeAll.
//
// Then the server sends to all of a user's phones with [Send], or as a notification, through
// [Channel]:
//
//	func (u *User) PushUser() string { return strconv.FormatInt(u.ID, 10) }
//
//	func (n TaskShared) Messages(user *models.User) (notification.Messages, error) {
//		return notification.Messages{Channels: []any{push.NewMessage("Task shared", n.Title)}}, nil
//	}
//
// A token the push service says is no longer the phone's is forgotten as it says so.
//
// The services' keys are the server's settings, in its .env: FIREBASE_CREDENTIALS (the Firebase
// project's service account key: the JSON file's path, or the JSON), and APNS_KEY (the .p8 key from
// Apple's developer site: its path, or its text), APNS_KEY_ID, APNS_TEAM_ID, APNS_TOPIC (the app's
// ID; NATIVE_APP_ID if it isn't set) and APNS_SANDBOX (true for apps built for development).
package push

import (
	"context"
	"crypto"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/rsa"
	"crypto/sha256"
	"crypto/x509"
	"encoding/base64"
	"encoding/json"
	"encoding/pem"
	"errors"
	"fmt"
	"maps"
	"net/url"
	"os"
	"strings"
	"sync"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/httpclient"
	"go.laravel.com/notification"
	"go.laravel.com/schema"
	"go.laravel.com/web"

	"laranative.com/go/account"
	"laranative.com/go/device"
	"laranative.com/go/internal/accounts"
	"laranative.com/go/notifications"
)

// tokens is the server's table of phones' push tokens.
const tokens = "laranative_push_tokens"

// TokensPath is the server's route for phones' push tokens, which [ShareToken] posts to.
const TokensPath = "/api/laranative/push-tokens"

// firebaseScope is Firebase's scope for sending messages.
const firebaseScope = "https://www.googleapis.com/auth/firebase.messaging"

// reuse is how long a Google access token or an APNs token is used before a new one: both last an
// hour, and APNs refuses new ones more often than every twenty minutes.
const reuse = 50 * time.Minute

// Platform is which push service a token is for.
type Platform string

const (
	// Android phones get push through Firebase Cloud Messaging.
	Android Platform = "android"
	// IOS phones get push through APNs.
	IOS Platform = "ios"
)

func parsePlatform(text string) (Platform, bool) {
	switch strings.ToLower(strings.TrimSpace(text)) {
	case "android":
		return Android, true
	case "ios", "iphone", "ipados":
		return IOS, true
	}
	return "", false
}

// Device is a phone to send to: its platform and push token.
type Device struct {
	Platform Platform `json:"platform"`
	Token    string   `json:"token"`
}

// Message is a notification for phones: its title and text, the data the app gets with it, and the
// number on the app's icon.
type Message struct {
	Title  string            `json:"title,omitempty"`
	Body   string            `json:"body,omitempty"`
	Data   map[string]string `json:"data,omitempty"`
	Badge  *int              `json:"badge,omitempty"`
	Silent bool              `json:"silent,omitempty"`
}

// NewMessage is a notification with a title and text.
func NewMessage(title, body string) Message {
	return Message{Title: title, Body: body}
}

// With is the message with data for the app, as key: such as the ID of what the notification is
// about, for the screen its tap opens. Each value reaches the phone as text.
func (m Message) With(key string, value any) Message {
	data := maps.Clone(m.Data)
	if data == nil {
		data = map[string]string{}
	}
	data[key] = fmt.Sprint(value)
	m.Data = data
	return m
}

// WithBadge is the message with the number on the app's icon: 0 takes it away.
func (m Message) WithBadge(badge int) Message {
	m.Badge = &badge
	return m
}

// WithoutSound is the message, silent.
func (m Message) WithoutSound() Message {
	m.Silent = true
	return m
}

// firebase is Firebase's message for token.
func (m Message) firebase(token string) map[string]any {
	note := map[string]any{}
	if m.Title != "" {
		note["title"] = m.Title
	}
	if m.Body != "" {
		note["body"] = m.Body
	}
	android := map[string]any{}
	if !m.Silent {
		android["sound"] = "default"
	}
	if m.Badge != nil {
		android["notification_count"] = *m.Badge
	}
	data := m.Data
	if data == nil {
		data = map[string]string{}
	}
	return map[string]any{"message": map[string]any{
		"token":        token,
		"notification": note,
		"data":         data,
		"android":      map[string]any{"priority": "high", "notification": android},
	}}
}

// apns is APNs's payload: aps, and the data beside it, where the iPhone's app reads it.
func (m Message) apns() map[string]any {
	alert := map[string]any{}
	if m.Title != "" {
		alert["title"] = m.Title
	}
	if m.Body != "" {
		alert["body"] = m.Body
	}
	aps := map[string]any{"alert": alert}
	if !m.Silent {
		aps["sound"] = "default"
	}
	if m.Badge != nil {
		aps["badge"] = *m.Badge
	}
	payload := map[string]any{}
	for key, value := range m.Data {
		payload[key] = value
	}
	payload["aps"] = aps
	return payload
}

// Sent is what a send did: how many phones it reached, how many it didn't, and the tokens it
// forgot because their service said they're no longer the phone's.
type Sent struct {
	Delivered, Failed, Forgotten int
}

type firebase struct {
	project, email, keyID, tokenURI string
	key                             *rsa.PrivateKey

	mu     sync.Mutex
	access string
	made   time.Time
}

type apns struct {
	keyID, teamID, topic string
	key                  *ecdsa.PrivateKey

	mu    sync.Mutex
	token string
	made  time.Time
}

// Sender sends push notifications, with the services' keys: [SenderFromEnv] reads them from the
// server's settings, and [Send] uses those.
type Sender struct {
	firebase *firebase
	apns     *apns
	sandbox  bool
}

// NewSender is a sender with no services yet: add them with [Sender.Firebase] and [Sender.APNs].
func NewSender() *Sender { return &Sender{} }

// setting is the environment's value for key, without quotes.
func setting(key string) string {
	return strings.Trim(strings.TrimSpace(os.Getenv(key)), `"`)
}

// fileOrText is a setting's value: the file at its path, if it names one, or else the value itself.
func fileOrText(value string) ([]byte, error) {
	value = strings.TrimSpace(value)
	if strings.HasPrefix(value, "{") || strings.HasPrefix(value, "-----") {
		return []byte(value), nil
	}
	return os.ReadFile(value)
}

// SenderFromEnv is a sender for the services the server's settings have keys for. A service with
// no key isn't used: a send to its phones fails.
func SenderFromEnv() (*Sender, error) {
	sender := NewSender()
	if credentials := setting("FIREBASE_CREDENTIALS"); credentials != "" {
		text, err := fileOrText(credentials)
		if err != nil {
			return nil, fmt.Errorf("push: couldn't read FIREBASE_CREDENTIALS: %w", err)
		}
		if sender, err = sender.Firebase(text); err != nil {
			return nil, err
		}
	}
	if key := setting("APNS_KEY"); key != "" {
		keyID, teamID := setting("APNS_KEY_ID"), setting("APNS_TEAM_ID")
		if keyID == "" || teamID == "" {
			return nil, errors.New("push: APNS_KEY is set, but APNS_KEY_ID and APNS_TEAM_ID are needed too")
		}
		topic := setting("APNS_TOPIC")
		if topic == "" {
			topic = setting("NATIVE_APP_ID")
		}
		if topic == "" {
			return nil, errors.New("push: APNs needs the app's ID: set APNS_TOPIC, such as com.example.notes")
		}
		text, err := fileOrText(key)
		if err != nil {
			return nil, fmt.Errorf("push: couldn't read APNS_KEY: %w", err)
		}
		if sender, err = sender.APNs(text, keyID, teamID, topic); err != nil {
			return nil, err
		}
		switch strings.ToLower(setting("APNS_SANDBOX")) {
		case "true", "1", "yes", "on":
			sender = sender.Sandbox()
		}
	}
	return sender, nil
}

// privateKey is the PKCS #8 key in a PEM block, such as -----BEGIN PRIVATE KEY-----.
func privateKey(text []byte) (any, error) {
	block, _ := pem.Decode(text)
	if block == nil {
		return nil, errors.New("the key isn't PEM text")
	}
	return x509.ParsePKCS8PrivateKey(block.Bytes)
}

// Firebase is the sender, sending to Android phones through Firebase, with its project's service
// account key: the JSON the Firebase console downloads (Project settings, Service accounts).
func (s *Sender) Firebase(serviceAccount []byte) (*Sender, error) {
	var account struct {
		ProjectID    string `json:"project_id"`
		ClientEmail  string `json:"client_email"`
		PrivateKey   string `json:"private_key"`
		PrivateKeyID string `json:"private_key_id"`
		TokenURI     string `json:"token_uri"`
	}
	if json.Unmarshal(serviceAccount, &account) != nil || account.ProjectID == "" || account.ClientEmail == "" {
		return nil, errors.New("push: FIREBASE_CREDENTIALS isn't a service account key's JSON")
	}
	parsed, err := privateKey([]byte(account.PrivateKey))
	key, ok := parsed.(*rsa.PrivateKey)
	if err != nil || !ok {
		return nil, errors.New("push: the service account's private key can't sign")
	}
	if account.TokenURI == "" {
		account.TokenURI = "https://oauth2.googleapis.com/token"
	}
	copied := *s
	copied.firebase = &firebase{
		project: account.ProjectID, email: account.ClientEmail, keyID: account.PrivateKeyID,
		tokenURI: account.TokenURI, key: key,
	}
	return &copied, nil
}

// APNs is the sender, sending to iPhones through APNs, with a key from Apple's developer site
// (Keys, with Apple Push Notifications service): its .p8 text, its ID, your team's ID, and the
// app's ID.
func (s *Sender) APNs(p8 []byte, keyID, teamID, topic string) (*Sender, error) {
	parsed, err := privateKey(p8)
	key, ok := parsed.(*ecdsa.PrivateKey)
	if err != nil || !ok {
		return nil, errors.New("push: APNS_KEY isn't an APNs key (.p8)")
	}
	if key.Curve != elliptic.P256() {
		return nil, errors.New("push: APNS_KEY must use the P-256 curve (.p8)")
	}
	copied := *s
	copied.apns = &apns{
		keyID: strings.TrimSpace(keyID), teamID: strings.TrimSpace(teamID), topic: strings.TrimSpace(topic), key: key,
	}
	return &copied, nil
}

// Sandbox is the sender, sending through APNs's sandbox, for apps built for development (from
// Xcode, or laranative run ios): their tokens are the sandbox's. TestFlight and the App Store use
// the real one.
func (s *Sender) Sandbox() *Sender {
	copied := *s
	copied.sandbox = true
	return &copied
}

// jwt is a signed JWT: its header and claims, each base64url, and then sign's signature of them.
func jwt(header, claims map[string]any, sign func(signing []byte) ([]byte, error)) (string, error) {
	encode := func(part map[string]any) string {
		text, _ := json.Marshal(part)
		return base64.RawURLEncoding.EncodeToString(text)
	}
	signing := encode(header) + "." + encode(claims)
	signature, err := sign([]byte(signing))
	if err != nil {
		return "", err
	}
	return signing + "." + base64.RawURLEncoding.EncodeToString(signature), nil
}

// accessToken is a Google access token for Firebase, from the service account: kept for most of
// the hour it lasts.
func (f *firebase) accessToken(ctx context.Context) (string, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	if f.access != "" && time.Since(f.made) < reuse {
		return f.access, nil
	}
	now := time.Now().Unix()
	header := map[string]any{"alg": "RS256", "typ": "JWT"}
	if f.keyID != "" {
		header["kid"] = f.keyID
	}
	claims := map[string]any{"iss": f.email, "scope": firebaseScope, "aud": f.tokenURI, "iat": now, "exp": now + 3600}
	assertion, err := jwt(header, claims, func(signing []byte) ([]byte, error) {
		sum := sha256.Sum256(signing)
		return rsa.SignPKCS1v15(rand.Reader, f.key, crypto.SHA256, sum[:])
	})
	if err != nil {
		return "", err
	}
	res, err := httpclient.Form(url.Values{
		"grant_type": {"urn:ietf:params:oauth:grant-type:jwt-bearer"},
		"assertion":  {assertion},
	}).Timeout(20*time.Second).Post(ctx, f.tokenURI)
	if err != nil {
		return "", err
	}
	if !res.Successful() {
		return "", fmt.Errorf("push: Google refused the service account's key (HTTP %d)", res.Status)
	}
	answer, err := res.JSON[map[string]any]()
	if err != nil {
		return "", err
	}
	token, _ := answer["access_token"].(string)
	if token == "" {
		return "", errors.New("push: Google gave no access token")
	}
	f.access, f.made = token, time.Now()
	return token, nil
}

// bearer is the token APNs wants: a JWT the key signs, kept for most of the hour it lasts.
func (a *apns) bearer() (string, error) {
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.token != "" && time.Since(a.made) < reuse {
		return a.token, nil
	}
	token, err := jwt(map[string]any{"alg": "ES256", "kid": a.keyID}, map[string]any{"iss": a.teamID, "iat": time.Now().Unix()},
		func(signing []byte) ([]byte, error) {
			sum := sha256.Sum256(signing)
			r, s, err := ecdsa.Sign(rand.Reader, a.key, sum[:])
			if err != nil {
				return nil, err
			}
			// JWT's ES256 is r and s, 32 bytes each...
			signature := make([]byte, 64)
			r.FillBytes(signature[:32])
			s.FillBytes(signature[32:])
			return signature, nil
		})
	if err != nil {
		return "", err
	}
	a.token, a.made = token, time.Now()
	return token, nil
}

type outcome int

const (
	delivered outcome = iota
	failed
	gone
)

// ToUser sends m to every phone of user's, as [KeepToken] kept them.
func (s *Sender) ToUser(ctx context.Context, user string, m Message) (Sent, error) {
	devices, err := Devices(ctx, user)
	if err != nil {
		return Sent{}, err
	}
	return s.To(ctx, devices, m)
}

// To sends m to devices. A token its service says is no longer the phone's is forgotten.
func (s *Sender) To(ctx context.Context, devices []Device, m Message) (Sent, error) {
	var sent Sent
	for _, device := range devices {
		var result outcome
		var err error
		switch device.Platform {
		case Android:
			result, err = s.toAndroid(ctx, device.Token, m)
		case IOS:
			result, err = s.toIPhone(ctx, device.Token, m)
		default:
			continue
		}
		if err != nil {
			return sent, err
		}
		switch result {
		case delivered:
			sent.Delivered++
		case failed:
			sent.Failed++
		case gone:
			if err := ForgetToken(ctx, device.Token); err != nil {
				return sent, err
			}
			sent.Failed++
			sent.Forgotten++
		}
	}
	return sent, nil
}

func (s *Sender) toAndroid(ctx context.Context, token string, m Message) (outcome, error) {
	if s.firebase == nil {
		return failed, errors.New("push: push to Android needs Firebase's key: set FIREBASE_CREDENTIALS")
	}
	access, err := s.firebase.accessToken(ctx)
	if err != nil {
		return failed, err
	}
	res, err := httpclient.JSON(m.firebase(token)).Token(access).Timeout(20*time.Second).
		Post(ctx, "https://fcm.googleapis.com/v1/projects/"+s.firebase.project+"/messages:send")
	if err != nil {
		return failed, err
	}
	if res.Successful() {
		return delivered, nil
	}
	// The token's gone (the app was removed, or its data cleared), or never was a token...
	var said struct {
		Error struct {
			Message string `json:"message"`
			Details []struct {
				ErrorCode string `json:"errorCode"`
			} `json:"details"`
		} `json:"error"`
	}
	_ = json.Unmarshal(res.Body, &said)
	code := ""
	if len(said.Error.Details) > 0 {
		code = said.Error.Details[0].ErrorCode
	}
	if res.Status == 404 || code == "UNREGISTERED" ||
		(code == "INVALID_ARGUMENT" && strings.Contains(said.Error.Message, "registration token")) {
		return gone, nil
	}
	return failed, nil
}

func (s *Sender) toIPhone(ctx context.Context, token string, m Message) (outcome, error) {
	if s.apns == nil {
		return failed, errors.New("push: push to iPhones needs an APNs key: set APNS_KEY")
	}
	bearer, err := s.apns.bearer()
	if err != nil {
		return failed, err
	}
	host := "api.push.apple.com"
	if s.sandbox {
		host = "api.sandbox.push.apple.com"
	}
	res, err := httpclient.JSON(m.apns()).
		Header("Authorization", "bearer "+bearer).
		Header("apns-topic", s.apns.topic).
		Header("apns-push-type", "alert").
		Header("apns-priority", "10").
		Timeout(20*time.Second).
		Post(ctx, "https://"+host+"/3/device/"+url.PathEscape(token))
	if err != nil {
		return failed, err
	}
	if res.Successful() {
		return delivered, nil
	}
	var said struct {
		Reason string `json:"reason"`
	}
	_ = json.Unmarshal(res.Body, &said)
	if res.Status == 410 || said.Reason == "BadDeviceToken" || said.Reason == "Unregistered" {
		return gone, nil
	}
	return failed, nil
}

// fromEnv is the sender [Send] uses: the server's settings', made once.
var fromEnv = sync.OnceValues(SenderFromEnv)

// Send sends m to every phone of user's, with the keys in the server's settings.
func Send(ctx context.Context, user string, m Message) (Sent, error) {
	sender, err := fromEnv()
	if err != nil {
		return Sent{}, err
	}
	return sender.ToUser(ctx, user, m)
}

// Notifiable is a recipient of push notifications: its user's ID, as [KeepToken] kept it. An empty
// ID skips push for it.
type Notifiable interface {
	PushUser() string
}

// Channel is the notification channel for push, for laravel.Options.NotificationChannels. A
// notification sends a [Message] in its Messages' Channels to a [Notifiable].
func Channel() notification.Channel {
	return notification.NewChannel("laranative-push", Notifiable.PushUser,
		func(ctx context.Context, user string, m Message) error {
			_, err := Send(ctx, user, m)
			return err
		})
}

// Migrate makes the server's table of phones' push tokens, from one of the app's migrations. A
// table an earlier version made gets the column it lacks, session, the sign-in each token came
// with: on MySQL, from a new migration that calls it again.
func Migrate(ctx context.Context) error {
	exists, err := schema.HasTable(ctx, tokens)
	if err != nil {
		return err
	}
	if !exists {
		return schema.Create(ctx, tokens, func(table *schema.Blueprint) {
			table.ID()
			table.String("user")
			table.String("platform")
			table.String("token").Unique()
			table.String("session").Nullable()
			table.BigInteger("updated")
			table.Index("user")
			table.Index("session")
		})
	}
	if has, err := schema.HasColumn(ctx, tokens, "session"); err != nil || has {
		return err
	}
	return schema.Alter(ctx, tokens, func(table *schema.Blueprint) {
		table.String("session").Nullable()
		table.Index("session")
	})
}

// existing is whether there's a table of push tokens, brought up to date: there's none until a
// phone shares one.
func existing(ctx context.Context) (bool, error) {
	if exists, err := schema.HasTable(ctx, tokens); err != nil || !exists {
		return false, err
	}
	return true, Migrate(ctx)
}

// KeepToken keeps token as a phone of user's, replacing whoever had it: a phone that's signed in
// as someone else since now notifies them. It's kept with no sign-in, so signing out doesn't
// forget it: [KeepTokenFrom] keeps a phone's with its sign-in.
func KeepToken(ctx context.Context, user string, platform Platform, token string) error {
	return keep(ctx, user, platform, token, nil)
}

// keep keeps token as a phone of user's, shared signed in as session (its device token's hash).
func keep(ctx context.Context, user string, platform Platform, token string, session *string) error {
	token = strings.TrimSpace(token)
	if token == "" || len(token) > 255 {
		return web.Errorf(422, "That isn't a push token.")
	}
	if err := Migrate(ctx); err != nil {
		return err
	}
	return db.Table(tokens).UpdateOrInsert(ctx, db.Values{"token": token},
		db.Values{"user": user, "platform": string(platform), "session": session, "updated": time.Now().UnixMilli()})
}

// KeepTokenFrom keeps the token in r's JSON, {"token": "...", "platform": "android"}, as a phone
// of user's: the route [ShareToken] posts to. It's kept with the sign-in r carries (its bearer
// token), and forgotten as that signs out ([ForgetTokensFrom]).
func KeepTokenFrom(r *web.Request, user string) error {
	body, err := r.JSON[map[string]any]()
	if err != nil {
		return web.Errorf(422, "Send the token as JSON.")
	}
	token, _ := body["token"].(string)
	name, _ := body["platform"].(string)
	platform, ok := parsePlatform(name)
	if !ok {
		return web.Errorf(422, "The platform is android or ios.")
	}
	var session *string
	if bearer := r.BearerToken(); bearer != "" {
		hashed := accounts.Digest(bearer)
		session = &hashed
	}
	return keep(r.Context(), user, platform, token, session)
}

// ForgetTokensFrom forgets the push tokens the phone shared signed in with r's token, as it signs
// out: the sign-out route calls it, beside account.RevokeToken.
func ForgetTokensFrom(r *web.Request) error {
	bearer := r.BearerToken()
	if bearer == "" {
		return nil
	}
	if exists, err := existing(r.Context()); err != nil || !exists {
		return err
	}
	_, err := db.Table(tokens).Where("session", "=", accounts.Digest(bearer)).Delete(r.Context())
	return err
}

// ForgetToken forgets token: the phone signed out, or its service said it's gone.
func ForgetToken(ctx context.Context, token string) error {
	if err := Migrate(ctx); err != nil {
		return err
	}
	_, err := db.Table(tokens).Where("token", "=", strings.TrimSpace(token)).Delete(ctx)
	return err
}

// ForgetUser forgets every phone of user's, as signing all their phones out does: call it beside
// account.RevokeAll.
func ForgetUser(ctx context.Context, user string) error {
	if exists, err := existing(ctx); err != nil || !exists {
		return err
	}
	_, err := db.Table(tokens).Where("user", "=", user).Delete(ctx)
	return err
}

type kept struct {
	Platform string `db:"platform"`
	Token    string `db:"token"`
}

// Devices is user's phones, as [KeepToken] kept them.
func Devices(ctx context.Context, user string) ([]Device, error) {
	if err := Migrate(ctx); err != nil {
		return nil, err
	}
	rows, err := db.Table(tokens).Where("user", "=", user).OrderBy("id").Get[kept](ctx)
	if err != nil {
		return nil, err
	}
	devices := make([]Device, 0, len(rows))
	for _, row := range rows {
		if platform, ok := parsePlatform(row.Platform); ok {
			devices = append(devices, Device{Platform: platform, Token: row.Token})
		}
	}
	return devices, nil
}

// ShareToken registers the phone for push, and sends its token to the app's server, signed in as
// a, so it can send to this phone: {"token", "platform"} to [TokensPath], which the server keeps
// with [KeepTokenFrom]. It returns the token.
func ShareToken(ctx context.Context, a account.Account) (string, error) {
	token, err := notifications.RegisterForPush(ctx)
	if err != nil {
		return "", err
	}
	platform := Android
	if info, err := device.GetInfo(ctx); err == nil && info.Platform != nil && strings.EqualFold(*info.Platform, "ios") {
		platform = IOS
	}
	remote := a.Remote(TokensPath)
	res, err := httpclient.JSON(map[string]string{"token": token, "platform": string(platform)}).
		Token(remote.Bearer).Header("Accept", "application/json").Timeout(20*time.Second).Post(ctx, remote.URL)
	if err != nil {
		return "", err
	}
	if !res.Successful() {
		return "", fmt.Errorf("The server answered HTTP %d.", res.Status)
	}
	return token, nil
}
