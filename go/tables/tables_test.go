// The exchange on SQLite, as the phone keeps its tables (hello-go's tests run the same against
// Postgres and MySQL): two edits of a row at once, answers in pages, an interrupted sync, and a
// table forgotten as it syncs.

package tables_test

import (
	"context"
	"encoding/json"
	"fmt"
	"slices"
	"sync"
	"testing"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/db"
	"go.laravel.com/db/sqlite"
	"go.laravel.com/httpclienttest"
	"go.laravel.com/laraveltest"
	"go.laravel.com/schema"

	laranative "laranative.com/go"
	"laranative.com/go/tables"
)

// newClient is an app with a synced tasks table, on SQLite.
func newClient(t *testing.T) *laraveltest.Client {
	t.Helper()
	tasks := func(ctx context.Context) error {
		return schema.Create(ctx, "tasks", func(table *schema.Blueprint) {
			table.ID()
			table.String("uuid").Unique()
			table.String("title")
			table.Boolean("done")
			table.BigInteger("user_id").Nullable().Index()
			table.BigInteger("synced_at").Nullable().Index()
			table.Timestamp("deleted_at").Nullable()
			table.Timestamps()
			table.Index("updated_at")
		})
	}
	return laraveltest.New(t, laravel.Options{
		Drivers: []db.Driver{sqlite.Driver},
		Migrations: []db.Migration{
			{Name: "2026_12_09_000000_create_tasks_table", Run: tasks},
			{Name: "2026_12_09_000001_create_laranative_tables", Run: tables.Migrate},
		},
	}, laraveltest.Env(map[string]string{"DATABASE_URL": "sqlite::memory:"}), laraveltest.RefreshDatabase)
}

// edit is a task as a phone sends it, as title, edited at at.
func edit(uuid, title, at string) map[string]any {
	return map[string]any{"uuid": uuid, "title": title, "done": false, "created_at": at, "updated_at": at}
}

func uuids(rows []map[string]any) []string {
	found := []string{}
	for _, row := range rows {
		found = append(found, fmt.Sprint(row["uuid"]))
	}
	return found
}

func titles(t *testing.T, ctx context.Context) []string {
	t.Helper()
	found, err := db.Table("tasks").OrderBy("uuid").Pluck[string](ctx, "title")
	if err != nil {
		t.Fatal(err)
	}
	return found
}

func TestTwoEditsOfARowAtOnceLeaveTheNewer(t *testing.T) {
	client := newClient(t)
	ctx := client.Context()
	server := tables.Table("tasks").OwnedBy("user_id", 7).Columns("title", "done")

	// Two phones send the same task at once: first as a new task, then as edits of it...
	for minute := range 20 {
		var wg sync.WaitGroup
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
		if got := titles(t, ctx); !slices.Equal(got, []string{"Newer"}) {
			t.Fatalf("round %d: the newer edit, once, not %v", minute, got)
		}
	}
}

func TestTheServerAnswersAPageAtATime(t *testing.T) {
	client := newClient(t)
	ctx := client.Context()
	server := tables.Table("tasks").OwnedBy("user_id", 7).Columns("title", "done").PageSize(2)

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
	if !slices.Equal(uuids(first.Rows), []string{"t-1", "t-2"}) || !first.More || first.Cursor != 0 || first.After == nil {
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
	if !slices.Equal(uuids(again.Rows), []string{"t-3", "t-4"}) || !slices.Equal(uuids(again.Rows), uuids(second.Rows)) || *again.After != *second.After {
		t.Fatalf("the same page again, not %+v and %+v", second, again)
	}
	last := page(*again.After)
	if !slices.Equal(uuids(last.Rows), []string{"t-5", "t-0"}) || last.More || last.After != nil {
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

// task is a task as the server sends it.
func task(uuid string) map[string]any {
	at := "2025-12-08 09:00:00"
	return map[string]any{"uuid": uuid, "title": "Task " + uuid, "done": false, "created_at": at, "updated_at": at, "deleted_at": nil}
}

func TestAnInterruptedSyncStartsAgainWhereItStopped(t *testing.T) {
	client := newClient(t)
	ctx := client.Context()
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

	// The first page is kept, and then the sync fails...
	if _, err := tables.Sync(ctx, "tasks", remote); err == nil {
		t.Fatal("the sync failed part way through")
	}
	if got := titles(t, ctx); !slices.Equal(got, []string{"Task a", "Task b"}) {
		t.Fatalf("the first page kept, not %v", got)
	}
	// ...and the next starts where it stopped, for the rest.
	if synced, err := tables.Sync(ctx, "tasks", remote); err != nil || synced.Received != 1 {
		t.Fatalf("the rest, not %+v (%v)", synced, err)
	}
	if got := titles(t, ctx); !slices.Equal(got, []string{"Task a", "Task b", "Task c"}) {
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

func TestATableForgottenAsItSyncsKeepsNothing(t *testing.T) {
	client := newClient(t)
	ctx := client.Context()
	if err := db.Table("tasks").Insert(ctx, db.Values{"uuid": "mine", "title": "Mine", "done": false, "updated_at": time.Now()}); err != nil {
		t.Fatal(err)
	}

	// A sync's on its way to the server...
	asked, answer := make(chan struct{}), make(chan struct{})
	httpclienttest.New(client).Respond("notebook.test/api/sync/tasks", httpclienttest.AnswerFunc(func(*httpclienttest.Request) httpclienttest.Answer {
		close(asked)
		<-answer
		return httpclienttest.JSON(map[string]any{"cursor": 7, "rows": []any{task("theirs")}})
	}))
	failed := make(chan error, 1)
	go func() {
		_, err := tables.Sync(ctx, "tasks", laranative.Remote{URL: "https://notebook.test/api/sync/tasks"})
		failed <- err
	}()
	<-asked

	// ...as the table's forgotten (its account signed out, say): its rows go, and what the sync
	// brings isn't kept.
	if err := tables.Forget(ctx, "tasks"); err != nil {
		t.Fatal(err)
	}
	close(answer)
	if err := <-failed; err == nil {
		t.Fatal("the sync says what it brought wasn't kept")
	}
	if got := titles(t, ctx); len(got) != 0 {
		t.Fatalf("nothing kept, not %v", got)
	}
	if waiting, err := tables.IsWaiting(ctx, "tasks"); err != nil || waiting {
		t.Fatalf("nothing waiting, not %v (%v)", waiting, err)
	}
}
