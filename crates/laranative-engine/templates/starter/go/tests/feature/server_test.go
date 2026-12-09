// The server's side: phones signing in, each for a token of its own, and keeping their user's
// tasks in step through it, as two phones' requests show.

package feature_test

import (
	"slices"
	"strconv"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"

	"laranative.com/go/push"
	"laranative.com/go/tables"

	"app/database/factories"
	"app/models"
	"app/tests"
)

// user makes a user to sign in as, with the password "password".
func user(client *laraveltest.Client, email string) models.User {
	return client.Create(factories.User, func(u *models.User) { u.Email = email })
}

// signIn signs in as email from the phone called device, as the phone does: its token.
func signIn(t *testing.T, client *laraveltest.Client, email, device string) string {
	t.Helper()
	signedIn := client.PostJSON("/api/laranative/tokens", map[string]string{"email": email, "password": "password", "device": device})
	token := signedIn.AssertOK().JSON[map[string]string]()["token"]
	if token == "" {
		t.Fatalf("a token, not %s", signedIn.Body)
	}
	return token
}

// sync is a phone's sync of its tasks, as token's user: what it changed since cursor, and what the
// server sends back.
func sync(client *laraveltest.Client, token string, cursor int64, rows ...map[string]any) tables.Exchange {
	return client.WithToken(token).PostJSON("/api/sync/tasks", tables.Exchange{Cursor: cursor, Rows: rows}).
		AssertOK().JSON[tables.Exchange]()
}

func TestAPhoneSignsInForATokenOfItsOwn(t *testing.T) {
	client := tests.New(t)
	user(client, "ada@example.com")

	// A wrong password, or someone who isn't a user, gets nothing...
	client.PostJSON("/api/laranative/tokens", map[string]string{"email": "ada@example.com", "password": "guess", "device": "Pixel 9"}).
		AssertUnauthorized().
		AssertSee("The email or password is wrong.")
	client.PostJSON("/api/laranative/tokens", map[string]string{"email": "nobody@example.com", "password": "password"}).
		AssertUnauthorized()

	// ...and the right one, a token, which the routes behind it take, and nothing else.
	token := signIn(t, client, "ada@example.com", "Pixel 9")
	if len(token) != 40 {
		t.Fatalf("a token of 40 letters and digits, not %q", token)
	}
	client.PostJSON("/api/sync/tasks", tables.Exchange{}).AssertUnauthorized()
	client.WithToken("not-a-token").PostJSON("/api/sync/tasks", tables.Exchange{}).AssertUnauthorized()
	if rows := sync(client, token, 0).Rows; len(rows) != 0 {
		t.Fatalf("no tasks yet, not %v", rows)
	}

	// Signing out forgets it: the phone's token is no use to anyone.
	client.WithToken(token).DeleteJSON("/api/laranative/tokens").AssertOK()
	client.WithToken(token).PostJSON("/api/sync/tasks", tables.Exchange{}).AssertUnauthorized()
}

func TestTwoPhonesKeepTheirUsersTasksInStep(t *testing.T) {
	client := tests.New(t)
	user(client, "ada@example.com")
	user(client, "grace@example.com")
	phone := signIn(t, client, "ada@example.com", "Pixel 9")
	tablet := signIn(t, client, "ada@example.com", "iPad")
	graces := signIn(t, client, "grace@example.com", "Pixel 8")

	// Ada adds a task on her phone, which the server keeps as hers...
	task := map[string]any{
		"uuid": "t-1", "title": "Buy milk", "done": false,
		"created_at": "2026-12-08T09:00:00Z", "updated_at": "2026-12-08T09:00:00Z",
	}
	phonesCursor := sync(client, phone, 0, task).Cursor

	// ...and her tablet gets it.
	got := sync(client, tablet, 0)
	if len(got.Rows) != 1 || got.Rows[0]["title"] != "Buy milk" {
		t.Fatalf("Ada's task on her tablet, not %v", got.Rows)
	}
	tabletsCursor := got.Cursor

	// The tablet ticks it done, and the phone gets that, from where it was up to...
	sync(client, tablet, tabletsCursor, map[string]any{"uuid": "t-1", "title": "Buy milk", "done": true, "updated_at": "2026-12-08T10:00:00Z"})
	got = sync(client, phone, phonesCursor)
	// (Done: a boolean, from Postgres; 1, from MySQL, which keeps booleans as numbers.)
	if len(got.Rows) != 1 || (got.Rows[0]["done"] != true && got.Rows[0]["done"] != float64(1)) {
		t.Fatalf("the task done, on the phone, not %v", got.Rows)
	}

	// ...then deletes it, and the phone hears that too.
	sync(client, tablet, tabletsCursor, map[string]any{
		"uuid": "t-1", "title": "Buy milk", "done": true,
		"updated_at": "2026-12-08T11:00:00Z", "deleted_at": "2026-12-08T11:00:00Z",
	})
	got = sync(client, phone, phonesCursor)
	if len(got.Rows) != 1 || got.Rows[0]["deleted_at"] == nil {
		t.Fatalf("the task deleted, on the phone, not %v", got.Rows)
	}

	// An older edit changes nothing, and Grace neither gets Ada's tasks nor can change them.
	sync(client, phone, 0, map[string]any{"uuid": "t-1", "title": "Buy bread", "done": false, "updated_at": "2026-12-08T08:00:00Z"})
	theirs := map[string]any{"uuid": "t-1", "title": "Mine now", "done": false, "updated_at": "2027-01-01T00:00:00Z"}
	if rows := sync(client, graces, 0, theirs).Rows; len(rows) != 0 {
		t.Fatalf("none of Ada's tasks for Grace, not %v", rows)
	}
	titles, err := db.Table("tasks").Where("uuid", "=", "t-1").Pluck[string](client.Context(), "title")
	if err != nil || !slices.Equal(titles, []string{"Buy milk"}) {
		t.Fatalf("Ada's task as she left it, not %v (%v)", titles, err)
	}

	// A phone that's synced gets only what's changed since.
	if later := sync(client, phone, tables.Version()+60_000); len(later.Rows) != 0 {
		t.Fatalf("nothing new, not %v", later.Rows)
	}
}

func TestTheServersOwnScreensShowNobodysTasks(t *testing.T) {
	client := tests.New(t)
	user(client, "ada@example.com")
	synced := sync(client, signIn(t, client, "ada@example.com", "Pixel 9"), 0, map[string]any{
		"uuid": "t-1", "title": "Buy milk", "done": false,
		"created_at": "2026-12-08T09:00:00Z", "updated_at": "2026-12-08T09:00:00Z",
	})
	if len(synced.Rows) != 1 {
		t.Fatalf("Ada's task on the server, not %v", synced.Rows)
	}

	// The phone's screens are the server's routes too, but its tasks are its users', not the
	// screens': a browser neither sees them nor changes them.
	client.Get("/").AssertOK().AssertDontSee("Buy milk").AssertSee("Nothing to do")
	client.PostJSON("/tasks/t-1/done", nil).AssertRedirect("/")
	client.DeleteJSON("/tasks/t-1").AssertRedirect("/")
	client.AssertDatabaseHas("tasks", db.Values{"uuid": "t-1", "done": false, "deleted_at": nil})
}

func TestASignedInPhoneSharesItsPushTokenUntilItSignsOut(t *testing.T) {
	client := tests.New(t)
	ada := user(client, "ada@example.com")
	token := signIn(t, client, "ada@example.com", "Pixel 9")
	pushToken := map[string]string{"token": "fcm-1", "platform": "android"}

	client.PostJSON("/api/laranative/push-tokens", pushToken).AssertUnauthorized()
	client.WithToken(token).PostJSON("/api/laranative/push-tokens", pushToken).AssertNoContent()

	devices, err := push.Devices(client.Context(), strconv.FormatInt(ada.ID, 10))
	if err != nil || !slices.Equal(devices, []push.Device{{Platform: push.Android, Token: "fcm-1"}}) {
		t.Fatalf("Ada's phone, not %v (%v)", devices, err)
	}

	// Signing out forgets it with the phone's token, so the phone's sent nothing more of Ada's.
	client.WithToken(token).DeleteJSON("/api/laranative/tokens").AssertOK()
	if devices, err := push.Devices(client.Context(), strconv.FormatInt(ada.ID, 10)); err != nil || len(devices) != 0 {
		t.Fatalf("no phones of Ada's, not %v (%v)", devices, err)
	}
}
