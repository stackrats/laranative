package feature_test

import (
	"os"
	"slices"
	"strconv"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/httpclienttest"
	"go.laravel.com/laraveltest"
	"go.laravel.com/schema"
	"go.laravel.com/webtest"

	"laranative.com/go/account"
	"laranative.com/go/push"

	"app/tests"
)

func pushFixture(t *testing.T, name string) []byte {
	t.Helper()
	text, err := os.ReadFile("../../../../go/push/testdata/" + name)
	if err != nil {
		t.Fatal(err)
	}
	return text
}

func sharePushToken(client *laraveltest.Client, token string, body map[string]string) *webtest.Response {
	return client.WithToken(token).PostJSON("/api/laranative/push-tokens", body)
}

func TestASignedInPhoneSharesItsPushToken(t *testing.T) {
	client := tests.New(t)
	ada := user(t, client, "ada@example.com")
	grace := user(t, client, "grace@example.com")
	adaToken, graceToken := signIn(t, client, "ada@example.com"), signIn(t, client, "grace@example.com")
	id := func(u int64) string { return strconv.FormatInt(u, 10) }

	// Only a signed-in phone, with a token and a platform...
	client.PostJSON("/api/laranative/push-tokens", map[string]string{"token": "fcm-1", "platform": "android"}).AssertStatus(401)
	sharePushToken(client, adaToken, map[string]string{"token": "fcm-1", "platform": "windows"}).AssertStatus(422)
	sharePushToken(client, adaToken, map[string]string{"platform": "android"}).AssertStatus(422)
	sharePushToken(client, adaToken, map[string]string{"token": "fcm-1", "platform": "android"}).AssertStatus(204)
	sharePushToken(client, adaToken, map[string]string{"token": "apns-1", "platform": "ios"}).AssertStatus(204)
	devices, err := push.Devices(client.Context(), id(ada.ID))
	want := []push.Device{{Platform: push.Android, Token: "fcm-1"}, {Platform: push.IOS, Token: "apns-1"}}
	if err != nil || !slices.Equal(devices, want) {
		t.Fatalf("Ada's two phones, not %v (%v)", devices, err)
	}

	// A phone that signs in as someone else since notifies them instead...
	sharePushToken(client, graceToken, map[string]string{"token": "fcm-1", "platform": "android"}).AssertStatus(204)
	if devices, _ := push.Devices(client.Context(), id(ada.ID)); !slices.Equal(devices, want[1:]) {
		t.Fatalf("Ada's iPhone alone, not %v", devices)
	}
	if devices, _ := push.Devices(client.Context(), id(grace.ID)); !slices.Equal(devices, want[:1]) {
		t.Fatalf("Grace's phone, not %v", devices)
	}
}

func TestTheServerSendsToEachPhoneThroughItsService(t *testing.T) {
	client := tests.New(t)
	ada := user(t, client, "ada@example.com")
	token := signIn(t, client, "ada@example.com")
	for _, phone := range [][2]string{{"fcm-1", "android"}, {"fcm-gone", "android"}, {"apns-1", "ios"}, {"apns-gone", "ios"}} {
		sharePushToken(client, token, map[string]string{"token": phone[0], "platform": phone[1]}).AssertStatus(204)
	}

	fake := httpclienttest.New(client).
		Respond("oauth2.googleapis.com/token", httpclienttest.JSON(map[string]any{"access_token": "google-access", "expires_in": 3600})).
		Respond("fcm.googleapis.com/*", httpclienttest.AnswerFunc(func(req *httpclienttest.Request) httpclienttest.Answer {
			if strings.Contains(string(req.Body), "fcm-gone") {
				return httpclienttest.JSON(map[string]any{"error": map[string]any{"details": []any{map[string]any{"errorCode": "UNREGISTERED"}}}}).WithStatus(404)
			}
			return httpclienttest.JSON(map[string]any{"name": "projects/laranative-test/messages/1"})
		})).
		Respond("api.push.apple.com/3/device/apns-1", httpclienttest.JSON(map[string]any{})).
		Respond("api.push.apple.com/3/device/apns-gone", httpclienttest.JSON(map[string]any{"reason": "Unregistered"}).WithStatus(410)).
		PreventStrayRequests()

	sender, err := push.NewSender().Firebase(pushFixture(t, "firebase-test-service-account.json"))
	if err == nil {
		sender, err = sender.APNs(pushFixture(t, "apns-test-key.p8"), "KEY123", "TEAM456", "com.example.hello")
	}
	if err != nil {
		t.Fatal(err)
	}
	m := push.NewMessage("Tasks changed", "Buy milk").With("task", "t-1").WithBadge(1)
	sent, err := sender.ToUser(client.Context(), strconv.FormatInt(ada.ID, 10), m)
	if err != nil || sent != (push.Sent{Delivered: 2, Failed: 2, Forgotten: 2}) {
		t.Fatalf("two delivered and two gone, not %+v (%v)", sent, err)
	}

	// Firebase got its message, with Google's access token for the service account...
	fake.AssertSent(func(req *httpclienttest.Request) bool {
		return strings.HasPrefix(req.URL, "https://fcm.googleapis.com/v1/projects/laranative-test/messages:send") &&
			req.Header.Get("Authorization") == "Bearer google-access" &&
			strings.Contains(string(req.Body), `"token":"fcm-1"`) && strings.Contains(string(req.Body), `"task":"t-1"`)
	})
	// ...and APNs its own, for the app, signed with the APNs key...
	fake.AssertSent(func(req *httpclienttest.Request) bool {
		return strings.HasSuffix(req.URL, "/3/device/apns-1") &&
			req.Header.Get("apns-topic") == "com.example.hello" &&
			strings.HasPrefix(req.Header.Get("Authorization"), "bearer ey") &&
			strings.Contains(string(req.Body), `"title":"Tasks changed"`)
	})
	// ...and the tokens they said are gone are forgotten.
	devices, _ := push.Devices(client.Context(), strconv.FormatInt(ada.ID, 10))
	if !slices.Equal(devices, []push.Device{{Platform: push.Android, Token: "fcm-1"}, {Platform: push.IOS, Token: "apns-1"}}) {
		t.Fatalf("the phones still there, not %v", devices)
	}
}

func TestAPhoneThatSignsOutIsSentNothingMore(t *testing.T) {
	client := tests.New(t)
	ctx := client.Context()
	ada := user(t, client, "ada@example.com")
	id := strconv.FormatInt(ada.ID, 10)
	phone, tablet := signIn(t, client, "ada@example.com"), signIn(t, client, "ada@example.com")

	// A table of push tokens an earlier version made, without the sign-in each came with, and a
	// token kept in it then... (MySQL can't make a table in a test's transaction: there, it's made
	// by the migrations.)
	mysql := db.From(ctx).Dialect() == db.MySQL
	before := []string{}
	if !mysql {
		if err := schema.Drop(ctx, "laranative_push_tokens"); err != nil {
			t.Fatal(err)
		}
		err := schema.Create(ctx, "laranative_push_tokens", func(table *schema.Blueprint) {
			table.ID()
			table.String("user")
			table.String("platform")
			table.String("token").Unique()
			table.BigInteger("updated")
			table.Index("user")
		})
		if err == nil {
			err = db.Table("laranative_push_tokens").Insert(ctx, db.Values{"user": id, "platform": "android", "token": "fcm-before", "updated": 1})
		}
		if err != nil {
			t.Fatal(err)
		}
		before = []string{"fcm-before"}
	}

	// ...gains it as her phone and tablet share theirs, each signed in.
	sharePushToken(client, phone, map[string]string{"token": "fcm-phone", "platform": "android"}).AssertStatus(204)
	sharePushToken(client, tablet, map[string]string{"token": "apns-tablet", "platform": "ios"}).AssertStatus(204)
	tokens := func() []string {
		devices, err := push.Devices(ctx, id)
		if err != nil {
			t.Fatal(err)
		}
		found := []string{}
		for _, device := range devices {
			found = append(found, device.Token)
		}
		return found
	}
	if got := tokens(); !slices.Equal(got, append(before, "fcm-phone", "apns-tablet")) {
		t.Fatalf("Ada's phones, not %v", got)
	}

	// The phone signs out: its sign-in goes, and the push token it shared with it, so it's sent
	// nothing more of Ada's...
	client.WithToken(phone).DeleteJSON("/api/laranative/tokens").AssertOK()
	if got := tokens(); !slices.Equal(got, append(before, "apns-tablet")) {
		t.Fatalf("the tablet's left, not %v", got)
	}

	// ...and signing all her phones out forgets every one, the earlier version's too.
	if err := account.RevokeAll(ctx, id); err != nil {
		t.Fatal(err)
	}
	if err := push.ForgetUser(ctx, id); err != nil {
		t.Fatal(err)
	}
	if got := tokens(); len(got) != 0 {
		t.Fatalf("none left, not %v", got)
	}
}
