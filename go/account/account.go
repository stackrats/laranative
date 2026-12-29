// Package account signs the phone in to the app's server: a token for this device, kept in the
// phone's Keychain or Keystore, which the server's API routes check. The phone's own data stays in
// its SQLite; the server, with its MySQL or Postgres, is where it's shared (package tables keeps
// tables in step with it).
//
// On the server, a route for signing in issues a token when the password's right, and
// [auth.Via] finds who a token is for:
//
//	route.Post("/api/laranative/tokens", signIn).Middleware(middleware.ThrottlePerMinute(10))
//	route.Middleware(auth.Via(func(r *web.Request) (*models.User, error) {
//		id, ok, err := account.TokenUser(r)
//		if err != nil || !ok {
//			return nil, err
//		}
//		return db.Table("users").Where("id", "=", id).First[models.User](r.Context())
//	})).Post("/api/sync/tasks", syncTasks)
//
// An account with two-factor authentication on (Laravel's own) is asked for a code too: the server
// answers {"two_factor": true}, which is [ErrCodeNeeded] on the phone, and [SignInWithCode] signs
// in with it.
//
// Tokens are 40 random letters and digits, and the server keeps only their SHA-256, in
// laranative_tokens, which [Migrate] makes.
package account

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/netip"
	"net/url"
	"strings"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/hash"
	"go.laravel.com/httpclient"
	"go.laravel.com/schema"
	"go.laravel.com/str"
	"go.laravel.com/web"

	laranative "laranative.com/go"
	"laranative.com/go/device"
	"laranative.com/go/internal/accounts"
	"laranative.com/go/notifications"
	"laranative.com/go/securestorage"
)

// key is where the phone keeps its account, in secure storage.
const key = "laranative.account"

// tokens is the server's table of devices' tokens.
const tokens = "laranative_tokens"

// TokensPath is the server's route for signing in and out, which the app's routes answer.
const TokensPath = "/api/laranative/tokens"

// Account is the phone's account on the app's server: where it is, who's signed in, the email they
// signed in with (empty, for an account kept by an earlier version), and this device's token.
// With the server, the email says whose the phone's data is.
type Account struct {
	Server string `json:"server"`
	Name   string `json:"name"`
	Email  string `json:"email"`
	Token  string `json:"token"`
}

// identity is whose the phone's data is: the server, and the email signed in with. The tables
// kept in step are kept for it (tables.Keep).
func (a Account) identity() string { return accounts.Identity(a.Server, a.Email) }

// String is the account without its token, which stays out of logs.
func (a Account) String() string {
	return fmt.Sprintf("Account{Server: %q, Name: %q}", a.Server, a.Name)
}

// GoString is the account without its token, for %#v.
func (a Account) GoString() string { return a.String() }

// mayUseHTTP is whether a password may go to server over plain HTTP: only to this computer, the
// local network or an emulator's host, as while developing. Anywhere else, it's HTTPS.
func mayUseHTTP(host string) bool {
	host = strings.ToLower(host)
	if host == "localhost" || strings.HasSuffix(host, ".localhost") || strings.HasSuffix(host, ".local") || strings.HasSuffix(host, ".test") {
		return true
	}
	ip, err := netip.ParseAddr(host)
	return err == nil && (ip.IsLoopback() || ip.IsPrivate() || ip.IsLinkLocalUnicast())
}

// signInServer is server as the phone signs in to it, read as a URL, so no spelling of its scheme
// gets past: HTTPS, or plain HTTP to this computer, the local network or an emulator's host only
// (see mayUseHTTP), with no name or password in it, and none of a query or fragment.
func signInServer(server string) (string, error) {
	parsed, err := url.Parse(strings.TrimSpace(server))
	if err != nil || parsed.Host == "" {
		return "", errors.New("That isn't a server's address: write it as https://example.com.")
	}
	if parsed.User != nil {
		return "", errors.New("The server's address can't hold a name or password.")
	}
	switch strings.ToLower(parsed.Scheme) {
	case "https":
	case "http":
		if !mayUseHTTP(parsed.Hostname()) {
			return "", errors.New("Sign in over HTTPS: the server's address starts with http://.")
		}
	default:
		return "", errors.New("The server's address starts with https://.")
	}
	parsed.Scheme = strings.ToLower(parsed.Scheme)
	parsed.Host = strings.ToLower(parsed.Host)
	parsed.RawQuery, parsed.Fragment = "", ""
	return strings.TrimRight(parsed.String(), "/"), nil
}

// URL is the server's address for path.
func (a Account) URL(path string) string {
	return strings.TrimRight(a.Server, "/") + "/" + strings.TrimLeft(path, "/")
}

// Remote is the server's route at path, such as /api/sync/tasks, asked with this device's token.
func (a Account) Remote(path string) laranative.Remote {
	return laranative.Remote{URL: a.URL(path), Bearer: a.Token}
}

// ErrCodeNeeded is that the account has two-factor authentication on, so it signs in with a code
// too: ask for the one its authenticator app shows, or a recovery code, and use [SignInWithCode].
var ErrCodeNeeded = errors.New("This account signs in with a code too: the one its authenticator app shows, or a recovery code.")

// SignIn signs the phone in to the app's server at server, with email and password, and keeps the
// token it gives this device in the phone's Keychain or Keystore. The server's route at
// [TokensPath] answers, with {"token": "..."}.
//
// An account with two-factor authentication on fails with [ErrCodeNeeded], for [SignInWithCode]. A
// server on the internet is asked over HTTPS: plain HTTP is only for this computer and the local
// network, while developing.
func SignIn(ctx context.Context, server, email, password string) (Account, error) {
	return signIn(ctx, server, email, map[string]any{"email": email, "password": password})
}

// SignInWithCode is [SignIn], for an account with two-factor authentication on, with the code its
// authenticator app shows, or one of its recovery codes. The server has it as code. A code that's
// wrong is the server's to say, as a password is.
func SignInWithCode(ctx context.Context, server, email, password, code string) (Account, error) {
	return signIn(ctx, server, email, map[string]any{"email": email, "password": password, "code": strings.TrimSpace(code)})
}

func signIn(ctx context.Context, server, email string, form map[string]any) (Account, error) {
	server, err := signInServer(server)
	if err != nil {
		return Account{}, err
	}
	form["device"] = "A phone"
	if info, err := device.GetInfo(ctx); err == nil && info.Model != nil {
		form["device"] = *info.Model
	}
	res, err := httpclient.JSON(form).
		Header("Accept", "application/json").
		Timeout(20*time.Second).
		// The password goes to this address alone: a redirect is an answer, not somewhere else to
		// send it...
		CheckRedirect(func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }).
		Post(ctx, server+TokensPath)
	if err != nil {
		return Account{}, err
	}
	if !res.Successful() {
		said, _ := res.JSON[map[string]any]()
		if message, ok := said["message"].(string); ok && message != "" {
			return Account{}, errors.New(message)
		}
		if res.Status == 401 || res.Status == 403 {
			return Account{}, errors.New("The email or password is wrong.")
		}
		return Account{}, fmt.Errorf("The server answered HTTP %d.", res.Status)
	}
	answer, err := res.JSON[map[string]any]()
	if err != nil {
		return Account{}, err
	}
	if needed, _ := answer["two_factor"].(bool); needed {
		return Account{}, ErrCodeNeeded
	}
	token, _ := answer["token"].(string)
	if token == "" {
		return Account{}, errors.New("The server signed in without a token.")
	}
	who, _ := answer["name"].(string)
	if who == "" {
		who = email
	}
	account := Account{Server: server, Name: who, Email: strings.TrimSpace(email), Token: token}
	// Someone else was signed in, or to another server: they're signed out first, as SignOut does,
	// so nothing of theirs stays. The same account again keeps what's waiting to go, but no table
	// kept for anyone else (whose account's gone from the phone, say).
	before, signedIn, err := Current(ctx)
	if err != nil {
		return Account{}, err
	}
	if signedIn && before.identity() != account.identity() {
		err = leave(ctx, &before)
	} else {
		err = accounts.ForgetOthers(ctx, account.identity())
	}
	if err != nil {
		return Account{}, err
	}
	stored, _ := json.Marshal(account)
	if err := securestorage.Set(ctx, key, string(stored)); err != nil {
		return Account{}, err
	}
	return account, nil
}

// Current is the account the phone's signed in to, if it is.
func Current(ctx context.Context) (Account, bool, error) {
	stored, ok, err := securestorage.Get(ctx, key)
	if err != nil || !ok {
		return Account{}, false, err
	}
	var account Account
	if json.Unmarshal([]byte(stored), &account) != nil || account.Token == "" {
		return Account{}, false, nil
	}
	return account, true, nil
}

// SignOut forgets the phone's token, and asks the server to forget it too (which it may not hear,
// offline: the token's no use to anyone without the phone), and with it the push token the phone
// shared (the sign-out route calls push.ForgetTokensFrom). The phone stops receiving pushes
// (notifications.UnregisterForPush), and nothing of the account's stays: every table kept in step
// or watched is forgotten (tables.Forget), its rows and where it's up to. Edits waiting to go
// (made offline) have a last try at the server first; what still can't go is dropped with the
// rest. tables.IsWaiting says beforehand whether there's any.
//
// It fails when the tables can't be forgotten: the account's signed out even so.
func SignOut(ctx context.Context) error {
	var leaving *Account
	if account, ok, err := Current(ctx); err == nil && ok {
		leaving = &account
	}
	return leave(ctx, leaving)
}

// leave signs a out of the phone (nil: no one's signed in, but something of someone's may be
// left, such as when the phone's secure storage was cleared).
func leave(ctx context.Context, a *Account) error {
	if a != nil {
		// What's waiting goes first, if it can, while the token still works...
		accounts.LastTry(ctx, a.identity(), a.Remote)
		_, _ = httpclient.Token(a.Token).Timeout(10*time.Second).Delete(ctx, a.URL(TokensPath))
	}
	// ...no more pushes, as far as the phone can tell, even offline (without the push plugin, there
	// are none)...
	_ = notifications.UnregisterForPush(ctx)
	if err := securestorage.Delete(ctx, key); err != nil {
		return err
	}
	// ...and nothing of theirs stays for whoever signs in next.
	return accounts.ForgetAll(ctx)
}

// Migrate makes the server's table of devices' tokens, from one of the app's migrations.
func Migrate(ctx context.Context) error {
	if exists, err := schema.HasTable(ctx, tokens); err != nil || exists {
		return err
	}
	return schema.Create(ctx, tokens, func(table *schema.Blueprint) {
		table.ID()
		table.String("user")
		table.String("device")
		table.String("hash").Unique()
		table.BigInteger("last_used").Nullable()
		table.BigInteger("created")
		table.Index("user")
	})
}

func digest(token string) string { return accounts.Digest(token) }

func now() int64 { return time.Now().UnixMilli() }

// IssueToken is a new token for the user whose ID is user and whose password hash is passwordHash,
// for their phone named device, if password is theirs; false when it isn't, or there's no such
// user (user empty). The check takes as long either way, so it doesn't say which emails are users'.
//
// It checks the password alone. When the app's users may have two-factor authentication on, check
// them with Laravel's auth.Validate and auth.VerifyTwoFactor, and use [CreateToken].
func IssueToken(ctx context.Context, user, passwordHash, password, device string) (string, bool, error) {
	if user == "" || passwordHash == "" {
		_, _ = hash.Make(ctx, password)
		return "", false, nil
	}
	if !hash.Check(password, passwordHash) {
		return "", false, nil
	}
	token, err := CreateToken(ctx, user, device)
	return token, err == nil, err
}

// CreateToken is a new token for the phone named device of the user whose ID is user, who you've
// checked is signing in: their password, and their code if they have two-factor authentication on.
// [IssueToken] checks a password itself.
//
//	user, err := auth.Validate[models.User](r, form.Email, form.Password)
//	if err != nil {
//		return web.Fail(err)
//	}
//	if user == nil {
//		return web.Abortf(401, "The email or password is wrong.")
//	}
//	if auth.HasTwoFactor(user) {
//		if form.Code == "" {
//			return web.Fail(auth.ErrTwoFactorRequired)
//		}
//		if _, err := auth.VerifyTwoFactor(r, user, form.Code); err != nil {
//			return web.Fail(err)
//		}
//	}
//	token, err := account.CreateToken(r, strconv.FormatInt(user.ID, 10), form.Device)
func CreateToken(ctx context.Context, user, device string) (string, error) {
	token := str.Random(40)
	device = strings.TrimSpace(device)
	if device == "" {
		device = "A phone"
	}
	if letters := []rune(device); len(letters) > 120 {
		device = string(letters[:120])
	}
	err := db.Table(tokens).Insert(ctx, db.Values{
		"user": user, "device": device, "hash": digest(token), "created": now(),
	})
	if err != nil {
		return "", err
	}
	return token, nil
}

// TokenUser is who r's token is for (the user's ID, as [IssueToken] kept it), if it carries one
// this server issued and hasn't revoked.
func TokenUser(r *web.Request) (string, bool, error) {
	token := r.BearerToken()
	if token == "" {
		return "", false, nil
	}
	ctx := r.Context()
	found := db.Table(tokens).Where("hash", "=", digest(token))
	users, err := found.Pluck[string](ctx, "user")
	if err != nil || len(users) == 0 {
		return "", false, err
	}
	_, err = found.Update(ctx, db.Values{"last_used": now()})
	return users[0], true, err
}

// RevokeToken forgets r's token, as the phone signs out. The sign-out route calls
// push.ForgetTokensFrom too, so the push tokens the phone shared signed in with it go, and it's
// sent nothing more of the account's. (This package can't: push imports it.)
func RevokeToken(r *web.Request) error {
	token := r.BearerToken()
	if token == "" {
		return nil
	}
	_, err := db.Table(tokens).Where("hash", "=", digest(token)).Delete(r.Context())
	return err
}

// RevokeAll forgets every token of user's, signing out all their phones; push.ForgetUser forgets
// their phones' push tokens too.
func RevokeAll(ctx context.Context, user string) error {
	_, err := db.Table(tokens).Where("user", "=", user).Delete(ctx)
	return err
}
