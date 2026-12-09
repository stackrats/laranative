package feature_test

import (
	"encoding/json"
	"fmt"
	"slices"
	gosync "sync"
	"testing"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/factory"
	"go.laravel.com/httpclienttest"
	"go.laravel.com/laraveltest"

	laranative "laranative.com/go"
	"laranative.com/go/tables"

	"app/database/factories"
	"app/models"
	"app/tests"
)

// user makes a user to sign in as, with the password "password".
func user(t *testing.T, client *laraveltest.Client, email string) models.User {
	t.Helper()
	made, err := factories.User.State(func(_ *factory.Faker, u *models.User) { u.Email = email }).Create(client.Context())
	if err != nil {
		t.Fatal(err)
	}
	return made
}

// signIn signs in as email, as a phone does: its token.
func signIn(t *testing.T, client *laraveltest.Client, email string) string {
	t.Helper()
	answer := client.PostJSON("/api/laranative/tokens", map[string]string{"email": email, "password": "password", "device": "Pixel 9"}).
		AssertOK().JSON[map[string]string]()
	if len(answer["token"]) != 40 {
		t.Fatalf("a token of 40 letters and digits, not %q", answer["token"])
	}
	return answer["token"]
}

// sync is a phone's sync of its tasks, as token's user.
func sync(client *laraveltest.Client, token string, cursor int64, rows []map[string]any, clock int64) tables.Exchange {
	return client.WithToken(token).PostJSON("/api/sync/tasks", tables.Exchange{Cursor: cursor, Rows: rows, Clock: clock}).
		AssertOK().JSON[tables.Exchange]()
}

func TestAPhoneSignsInForATokenOfItsOwn(t *testing.T) {
	client := tests.New(t)
	user(t, client, "ada@example.com")

	client.PostJSON("/api/laranative/tokens", map[string]string{"email": "ada@example.com", "password": "guess"}).AssertStatus(401)
	client.PostJSON("/api/laranative/tokens", map[string]string{"email": "nobody@example.com", "password": "password"}).AssertStatus(401)

	token := signIn(t, client, "ada@example.com")
	client.PostJSON("/api/sync/tasks", tables.Exchange{}).AssertStatus(401)
	client.WithToken("not-a-token").PostJSON("/api/sync/tasks", tables.Exchange{}).AssertStatus(401)
	if rows := sync(client, token, 0, nil, 0).Rows; len(rows) != 0 {
		t.Fatalf("no tasks yet, not %v", rows)
	}

	// Signing out forgets it: the phone's token is no use to anyone.
	client.WithToken(token).DeleteJSON("/api/laranative/tokens").AssertOK()
	client.WithToken(token).PostJSON("/api/sync/tasks", tables.Exchange{}).AssertStatus(401)
}

func TestTheServerKeepsEachUsersTasksAndTheNewerEdit(t *testing.T) {
	client := tests.New(t)
	ada := user(t, client, "ada@example.com")
	user(t, client, "grace@example.com")
	adaToken := signIn(t, client, "ada@example.com")
	graceToken := signIn(t, client, "grace@example.com")

	// Ada's phone sends a task, with a column it may not write, and another's user ID...
	task := map[string]any{
		"uuid": "t-1", "title": "Buy milk", "done": false,
		"created_at": "2025-12-08T09:00:00Z", "updated_at": "2025-12-08T09:00:00Z",
		"user_id": 99, "synced_at": 1,
	}
	answer := sync(client, adaToken, 0, []map[string]any{task}, 0)
	if len(answer.Rows) != 1 || answer.Rows[0]["title"] != "Buy milk" {
		t.Fatalf("the task back, not %v", answer.Rows)
	}
	if _, ok := answer.Rows[0]["user_id"]; ok {
		t.Fatalf("only the columns phones may have, not %v", answer.Rows[0])
	}
	owners, err := db.Table("tasks").Where("uuid", "=", "t-1").Pluck[int64](client.Context(), "user_id")
	if err != nil || len(owners) != 1 || owners[0] != ada.ID {
		t.Fatalf("Ada's task, not %v (%v)", owners, err)
	}

	// An older edit of it changes nothing; a newer one does...
	sync(client, adaToken, 0, []map[string]any{{"uuid": "t-1", "title": "Buy bread", "done": false, "updated_at": "2025-12-08T08:00:00Z"}}, 0)
	answer = sync(client, adaToken, 0, []map[string]any{{"uuid": "t-1", "title": "Buy oat milk", "done": true, "updated_at": "2025-12-08T10:00:00Z"}}, 0)
	if answer.Rows[0]["title"] != "Buy oat milk" {
		t.Fatalf("the newer edit, not %v", answer.Rows[0])
	}

	// ...and Grace neither gets Ada's tasks, nor can change them.
	theirs := sync(client, graceToken, 0, []map[string]any{{"uuid": "t-1", "title": "Mine now", "done": false, "updated_at": "2026-01-01T00:00:00Z"}}, 0)
	if len(theirs.Rows) != 0 {
		t.Fatalf("none of Ada's tasks for Grace, not %v", theirs.Rows)
	}
	titles, _ := db.Table("tasks").Where("uuid", "=", "t-1").Pluck[string](client.Context(), "title")
	if !slices.Equal(titles, []string{"Buy oat milk"}) {
		t.Fatalf("Ada's task as she left it, not %v", titles)
	}

	// A phone that's synced gets only what's changed since.
	if later := sync(client, adaToken, tables.Version()+60_000, nil, 0); len(later.Rows) != 0 {
		t.Fatalf("nothing new, not %v", later.Rows)
	}
}

func TestAPhoneWhoseClockIsWrongStillHasItsEditsInOrder(t *testing.T) {
	client := tests.New(t)
	user(t, client, "ada@example.com")
	token := signIn(t, client, "ada@example.com")
	at := func(milliseconds int64) string { return time.UnixMilli(milliseconds).UTC().Format(time.RFC3339Nano) }

	// One phone, its clock right, edits a task a minute ago; another, an hour slow, edits it just
	// now: by its clock, before the first edit, but made after it.
	now := tables.Version()
	sync(client, token, 0, []map[string]any{{"uuid": "t-1", "title": "Buy milk", "done": false, "updated_at": at(now - 60_000)}}, now)
	slow := now - 3_600_000
	answer := sync(client, token, 0, []map[string]any{{"uuid": "t-1", "title": "Buy oat milk", "done": false, "updated_at": at(slow)}}, slow)
	if len(answer.Rows) != 1 || answer.Rows[0]["title"] != "Buy oat milk" || answer.Clock < now {
		t.Fatalf("the slow phone's later edit, not %v", answer)
	}
}

func TestAPhoneCantSendAnEditFromTheFuture(t *testing.T) {
	client := tests.New(t)
	user(t, client, "ada@example.com")
	token := signIn(t, client, "ada@example.com")
	at := func(milliseconds int64) string { return time.UnixMilli(milliseconds).UTC().Format(time.RFC3339Nano) }

	// A phone claims an edit a year from now, or its clock at 1970, which moves its times as far...
	now := tables.Version()
	year := int64(365 * 24 * 3_600_000)
	sync(client, token, 0, []map[string]any{{"uuid": "t-1", "title": "Mine forever", "done": false, "updated_at": at(now + year)}}, now)
	sync(client, token, 0, []map[string]any{{"uuid": "t-2", "title": "Mine too", "done": false, "updated_at": at(now)}}, 1)

	// ...but the server keeps them as made now, so the next real edit of each still wins.
	answer := sync(client, token, 0, []map[string]any{
		{"uuid": "t-1", "title": "Buy milk", "done": false, "updated_at": at(now + 90_000)},
		{"uuid": "t-2", "title": "Buy bread", "done": false, "updated_at": at(now + 90_000)},
	}, now+90_000)
	titles := []string{}
	for _, row := range answer.Rows {
		titles = append(titles, fmt.Sprint(row["title"]))
	}
	slices.Sort(titles)
	if !slices.Equal(titles, []string{"Buy bread", "Buy milk"}) {
		t.Fatalf("the later edits, not %v", titles)
	}
}

func TestAPhoneSendsItsChangesAndKeepsTheServers(t *testing.T) {
	client := tests.New(t)
	ctx := client.Context()

	// The phone's tasks: two it changed since it last synced...
	row := func(uuid, title, updated string) db.Values {
		at, _ := time.Parse(time.DateTime, updated)
		return db.Values{"uuid": uuid, "title": title, "done": false, "created_at": at, "updated_at": at}
	}
	if err := db.Table("tasks").Insert(ctx, row("mine", "Call the plumber", "2025-12-08 09:00:00"), row("edited-here", "Water the plants", "2025-12-08 11:00:00")); err != nil {
		t.Fatal(err)
	}

	// ...and the server's, with a task from another of the user's phones, and an older edit of one
	// this phone changed since.
	var sent []tables.Exchange
	httpclienttest.New(client).Respond("notebook.test/api/sync/tasks", httpclienttest.AnswerFunc(func(req *httpclienttest.Request) httpclienttest.Answer {
		var exchange tables.Exchange
		_ = json.Unmarshal(req.Body, &exchange)
		sent = append(sent, exchange)
		return httpclienttest.JSON(map[string]any{
			"cursor": 1_765_000_000_000,
			"rows": []map[string]any{
				{"uuid": "from-the-tablet", "title": "Book the dentist", "done": false, "created_at": "2025-12-08 10:00:00", "updated_at": "2025-12-08 10:00:00", "deleted_at": nil},
				{"uuid": "edited-here", "title": "Water the plant", "done": false, "created_at": "2025-12-08 08:00:00", "updated_at": "2025-12-08 08:00:00", "deleted_at": nil},
			},
		})
	}))

	remote := laranative.Remote{URL: "https://notebook.test/api/sync/tasks", Bearer: "token"}
	if waiting, err := tables.IsWaiting(ctx, "tasks"); err != nil || !waiting {
		t.Fatalf("changes waiting, not %v (%v)", waiting, err)
	}
	synced, err := tables.Sync(ctx, "tasks", remote)
	if err != nil || synced.Sent != 2 || synced.Received != 1 {
		t.Fatalf("two sent and one kept, not %+v (%v)", synced, err)
	}
	uuids := []string{}
	for _, row := range sent[0].Rows {
		uuids = append(uuids, fmt.Sprint(row["uuid"]))
		if _, ok := row["id"]; ok {
			t.Fatalf("no IDs, which are each database's own: %v", row)
		}
	}
	slices.Sort(uuids)
	if !slices.Equal(uuids, []string{"edited-here", "mine"}) {
		t.Fatalf("both changes sent, not %v", uuids)
	}

	titles, _ := db.Table("tasks").OrderBy("uuid").Pluck[string](ctx, "title")
	if !slices.Equal(titles, []string{"Water the plants", "Book the dentist", "Call the plumber"}) {
		t.Fatalf("the tablet's task and its own newer edit, not %v", titles)
	}
	if waiting, _ := tables.IsWaiting(ctx, "tasks"); waiting {
		t.Fatal("nothing waiting once it's synced")
	}
	if _, err := tables.Sync(ctx, "tasks", remote); err != nil || sent[1].Cursor != 1_765_000_000_000 || len(sent[1].Rows) != 0 {
		t.Fatalf("the next sync from where the server said, with nothing to send: %+v (%v)", sent[1], err)
	}
}

// edit is a task as a phone sends it, as title, edited at at.
func edit(uuid, title, at string) map[string]any {
	return map[string]any{"uuid": uuid, "title": title, "done": false, "created_at": at, "updated_at": at}
}

func uuidsOf(rows []map[string]any) []string {
	found := []string{}
	for _, row := range rows {
		found = append(found, fmt.Sprint(row["uuid"]))
	}
	return found
}

func TestTwoEditsOfATaskAtOnceLeaveTheNewer(t *testing.T) {
	client := tests.New(t)
	ada := user(t, client, "ada@example.com")
	ctx := client.Context()
	server := tables.Table("tasks").OwnedBy("user_id", ada.ID).Columns("title", "done")

	// Two phones send the same task at once: first as a new task, then as edits of it...
	for minute := range 20 {
		var wg gosync.WaitGroup
		failed := make(chan error, 2)
		for _, sent := range []map[string]any{
			edit("t-1", "Newer", fmt.Sprintf("2025-12-08 09:%02d:30", minute)),
			edit("t-1", "Older", fmt.Sprintf("2025-12-08 09:%02d:00", minute)),
		} {
			wg.Go(func() {
				if _, err := server.Exchange(ctx, tables.Exchange{Rows: []map[string]any{sent}}); err != nil {
					failed <- err
				}
			})
		}
		wg.Wait()
		close(failed)
		for err := range failed {
			t.Fatal(err)
		}
		// ...and each time, the newer edit's the one kept, once.
		titles, err := db.Table("tasks").Where("uuid", "=", "t-1").Pluck[string](ctx, "title")
		if err != nil || !slices.Equal(titles, []string{"Newer"}) {
			t.Fatalf("round %d: the newer edit, once, not %v (%v)", minute, titles, err)
		}
	}
}

func TestTheServerAnswersAPageAtATime(t *testing.T) {
	client := tests.New(t)
	ada := user(t, client, "ada@example.com")
	ctx := client.Context()
	server := tables.Table("tasks").OwnedBy("user_id", ada.ID).Columns("title", "done").PageSize(2)

	// Five tasks, sent at once, so all taken at the same moment (their synced_at)...
	rows := []map[string]any{}
	for n := 1; n <= 5; n++ {
		rows = append(rows, edit(fmt.Sprintf("t-%d", n), fmt.Sprintf("Task %d", n), "2025-12-08 09:00:00"))
	}
	all, err := server.Exchange(ctx, tables.Exchange{Rows: rows})
	// ...come back all at once to a phone of an earlier version, which doesn't send after...
	if err != nil || len(all.Rows) != 5 || all.More || all.After != nil {
		t.Fatalf("every task at once, not %+v (%v)", all, err)
	}

	// ...and two at a time to this version's, which asks for each page until there are no more:
	// each task once, in order, though they share their synced_at.
	page := func(after string) tables.Exchange {
		t.Helper()
		answer, err := server.Exchange(ctx, tables.Exchange{After: &after})
		if err != nil {
			t.Fatal(err)
		}
		return answer
	}
	first := page("")
	if !slices.Equal(uuidsOf(first.Rows), []string{"t-1", "t-2"}) || !first.More || first.Cursor != 0 || first.After == nil {
		t.Fatalf("the first two, and more, not %+v", first)
	}

	// The phone loses the second page's answer, and asks again from where it was: the same page,
	// and a task changed meanwhile comes in its turn, not before.
	second := page(*first.After)
	time.Sleep(5 * time.Millisecond)
	if _, err := server.Exchange(ctx, tables.Exchange{Rows: []map[string]any{edit("t-0", "Task 0", "2025-12-08 10:00:00")}}); err != nil {
		t.Fatal(err)
	}
	again := page(*first.After)
	if !slices.Equal(uuidsOf(again.Rows), []string{"t-3", "t-4"}) || !slices.Equal(uuidsOf(again.Rows), uuidsOf(second.Rows)) || *again.After != *second.After {
		t.Fatalf("the same page again, not %+v and %+v", second, again)
	}
	last := page(*again.After)
	if !slices.Equal(uuidsOf(last.Rows), []string{"t-5", "t-0"}) || last.More || last.After != nil {
		t.Fatalf("the last two, and no more, not %+v", last)
	}
	// Once it has every page, it's up to where the first settled, a few seconds before it was asked.
	if last.Cursor <= 0 || last.Cursor > tables.Version() {
		t.Fatalf("a cursor of the server's, not %d", last.Cursor)
	}

	// Somewhere no page ended is refused.
	nowhere := "nowhere"
	if _, err := server.Exchange(ctx, tables.Exchange{After: &nowhere}); err == nil {
		t.Fatal("no page ends nowhere")
	}
}

func TestAnInterruptedSyncStartsAgainWhereItStopped(t *testing.T) {
	client := tests.New(t)
	ctx := client.Context()
	task := func(uuid string) map[string]any {
		at := "2025-12-08 09:00:00"
		return map[string]any{"uuid": uuid, "title": "Task " + uuid, "done": false, "created_at": at, "updated_at": at, "deleted_at": nil}
	}
	var asked []tables.Exchange
	httpclienttest.New(client).Respond("notebook.test/api/sync/tasks", httpclienttest.AnswerFunc(func(req *httpclienttest.Request) httpclienttest.Answer {
		var sent tables.Exchange
		_ = json.Unmarshal(req.Body, &sent)
		asked = append(asked, sent)
		switch len(asked) {
		case 1:
			// The first page...
			return httpclienttest.JSON(map[string]any{"cursor": 0, "after": "7:5:b", "more": true, "rows": []any{task("a"), task("b")}})
		case 2:
			// ...then the server's out of reach...
			return httpclienttest.JSON(map[string]any{}).WithStatus(503)
		case 3:
			// ...and, next time, the rest.
			return httpclienttest.JSON(map[string]any{"cursor": 7, "rows": []any{task("c")}})
		}
		return httpclienttest.JSON(map[string]any{"cursor": 7, "rows": []any{}})
	}))
	remote := laranative.Remote{URL: "https://notebook.test/api/sync/tasks", Bearer: "token"}
	titles := func() []string {
		found, _ := db.Table("tasks").OrderBy("uuid").Pluck[string](ctx, "title")
		return found
	}

	// The first page is kept, and then the sync fails...
	if _, err := tables.Sync(ctx, "tasks", remote); err == nil {
		t.Fatal("the sync failed part way through")
	}
	if got := titles(); !slices.Equal(got, []string{"Task a", "Task b"}) {
		t.Fatalf("the first page kept, not %v", got)
	}
	// ...and the next starts where it stopped, for the rest.
	if synced, err := tables.Sync(ctx, "tasks", remote); err != nil || synced.Received != 1 {
		t.Fatalf("the rest, not %+v (%v)", synced, err)
	}
	if got := titles(); !slices.Equal(got, []string{"Task a", "Task b", "Task c"}) {
		t.Fatalf("every page kept, not %v", got)
	}
	if _, err := tables.Sync(ctx, "tasks", remote); err != nil {
		t.Fatal(err)
	}
	from := func(n int) string { return fmt.Sprintf("%d %q", asked[n].Cursor, *asked[n].After) }
	for n, want := range []string{`0 ""`, `0 "7:5:b"`, `0 "7:5:b"`, `7 ""`} {
		if from(n) != want {
			t.Errorf("request %d from %s, not %s", n, from(n), want)
		}
	}
}
