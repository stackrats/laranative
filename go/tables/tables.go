// Package tables keeps tables in step with the app's server: the data several phones share, kept
// centrally in the server's MySQL or Postgres, and on each phone in its SQLite, where it's there
// offline too. It's the Go version of laranative::tables, and speaks the same exchange.
//
// A synced table has, on the phone and the server alike, uuid (a string, unique: a row's identity
// everywhere), updated_at (indexed: the newer edit of a row wins, and the phone finds what it
// changed with the index), and deleted_at (nullable: a row's deleted by setting it); and on the
// server, the column that says whose a row is (user_id), and synced_at (a big integer, indexed),
// which [Version] gives for rows the server changes itself.
//
// On the phone:
//
//	account, _, _ := account.Current(ctx)
//	tables.Sync(ctx, "tasks", account.Remote("/api/sync/tasks"))
//
// On the server, a route of the app's own, behind its check of who's asking:
//
//	func syncTasks(r *web.Request) *web.Response {
//		tasks := tables.Table("tasks").OwnedBy("user_id", models.CurrentUser(r.Context()).ID).Columns("title", "done")
//		answer, err := tasks.Sync(r)
//		if err != nil {
//			return web.Fail(err)
//		}
//		return web.JSON(answer)
//	}
//
// A table [Keep] keeps in step is the signed-in account's. Signing out, or in as someone else or
// to another server, forgets it: its watching stops, a sync in flight keeps nothing, and its rows
// and where it's up to go, so nothing of one account's reaches the next. First, what's waiting to
// go (edits made offline) has a last try at the server, as the account that made it; what still
// can't go is dropped with the rest. [IsWaiting] says, before signing out, whether there's any.
// [Forget] does the same for one table.
//
// The server takes a phone's row in one statement, only over an older edit of the same owner's
// row, so two phones' edits at once leave the newer. It answers a page of rows at a time (500,
// unless [ServerTable.PageSize] says otherwise), each starting where the last ended, and the phone
// asks again until it has them all; an interrupted sync starts again where it stopped.
package tables

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"maps"
	"reflect"
	"slices"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/db"
	"go.laravel.com/httpclient"
	"go.laravel.com/schema"
	"go.laravel.com/web"

	laranative "laranative.com/go"
	"laranative.com/go/account"
	"laranative.com/go/background"
	"laranative.com/go/internal/accounts"
	"laranative.com/go/network"
	"laranative.com/go/view"
)

// Changed is the native event that says rows of a synced table came from the server and were
// kept on the phone: its table. A screen that shows them reloads on it.
const Changed = `LaraNative\Tables\Changed`

// state is the phone's record of each table's sync.
const state = "laranative_tables"

// settle is how long ago a server's answer says it's up to, rather than now: a write that took the
// server a moment to commit comes with the next sync.
const settle = 5_000

// ahead is how far ahead of the server's clock a row's change may be, once moved to it: a little,
// for the time the request took.
const ahead = 60_000

// own are the columns every synced table has, which travel whatever the server allows.
var own = []string{"uuid", "updated_at", "deleted_at", "created_at"}

// times are the columns that are times.
var times = []string{"updated_at", "created_at", "deleted_at"}

// page is how many rows the server sends a phone at a time, unless [ServerTable.PageSize] says
// otherwise.
const page = 500

// Exchange is one step of a table's sync, each way: from the phone, where it's up to and the rows
// it changed; from the server, where the phone's up to now and the rows that changed since. Clock
// is the sender's time as it sent it, so each side reads the other's times on its own clock.
//
// After and More are the exchange's second version, for answers in pages. From the phone, After is
// where it's up to among the rows since Cursor, as the server's last page said, or empty, to start
// at Cursor: a phone that sends it gets its answer a page at a time. From the server, with More
// (there are more rows), After is where the next page starts; it's the server's to read. A phone
// of the first version sends neither, and gets every row at once, as before; a server of the first
// ignores After, and answers with every row, which the phone takes as the last page.
type Exchange struct {
	Cursor int64            `json:"cursor"`
	After  *string          `json:"after,omitzero"`
	Rows   []map[string]any `json:"rows"`
	Clock  int64            `json:"clock"`
	More   bool             `json:"more,omitzero"`
}

// position is where a page of a sync ends, as the server writes it into After: the last row's
// synced_at and uuid (no two rows have both the same, so none is skipped or sent twice), and the
// cursor the first page settled on, which the phone's up to once it has every page.
type position struct {
	settled, syncedAt int64
	uuid              string
}

// readPosition is a position, as [position.String] writes it: settled:synced_at:uuid.
func readPosition(text string) (position, bool) {
	parts := strings.SplitN(text, ":", 3)
	if len(parts) != 3 {
		return position{}, false
	}
	settled, err1 := strconv.ParseInt(parts[0], 10, 64)
	syncedAt, err2 := strconv.ParseInt(parts[1], 10, 64)
	if err1 != nil || err2 != nil {
		return position{}, false
	}
	return position{settled: settled, syncedAt: syncedAt, uuid: parts[2]}, true
}

func (p position) String() string { return fmt.Sprintf("%d:%d:%s", p.settled, p.syncedAt, p.uuid) }

// Synced is what a sync did: how many rows went, and how many came and were kept.
type Synced struct {
	Sent, Received int
}

// Version is the server's time now, in milliseconds since 1970: what a row the server changes
// itself sets its synced_at to, so the phones get it.
func Version() int64 { return time.Now().UnixMilli() }

func checked(table string) error {
	if table == "" || strings.IndexFunc(table, func(r rune) bool {
		return !(r == '_' || r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= '0' && r <= '9')
	}) >= 0 {
		return fmt.Errorf("`%s` isn't a table's name", table)
	}
	return nil
}

// instant is when value, a row's time, was: in milliseconds since 1970, from a time, text as
// databases keep it (in UTC, without an offset, or with one), or a number of seconds or
// milliseconds.
func instant(value any) (int64, bool) {
	switch value := value.(type) {
	case time.Time:
		return value.UnixMilli(), true
	case int64:
		if value < 100_000_000_000 {
			return value * 1000, true
		}
		return value, true
	case float64:
		return instant(int64(value))
	case json.Number:
		whole, err := value.Int64()
		if err != nil {
			return 0, false
		}
		return instant(whole)
	case []byte:
		return instant(string(value))
	case string:
		text := strings.TrimSpace(value)
		for _, layout := range []string{time.RFC3339Nano, "2006-01-02 15:04:05.999999999Z07:00", "2006-01-02 15:04:05.999999999 -0700 MST"} {
			if at, err := time.Parse(layout, text); err == nil {
				return at.UnixMilli(), true
			}
		}
		for _, layout := range []string{"2006-01-02 15:04:05.999999999", "2006-01-02T15:04:05.999999999"} {
			if at, err := time.ParseInLocation(layout, text, time.UTC); err == nil {
				return at.UnixMilli(), true
			}
		}
	}
	return 0, false
}

// written is a time as every database takes it: 2025-12-08 12:00:00.25, in UTC.
func written(milliseconds int64) string {
	text := time.UnixMilli(milliseconds).UTC().Format("2006-01-02 15:04:05.000")
	return strings.TrimSuffix(strings.TrimRight(text, "0"), ".")
}

// shifted is row with its times moved by by milliseconds: from the other side's clock to this
// side's.
func shifted(row map[string]any, by int64) map[string]any {
	for _, column := range times {
		if at, ok := instant(row[column]); ok {
			row[column] = written(at + by)
		}
	}
	return row
}

// skew is how far ahead the other side's clock is of this one's.
func skew(clock int64) int64 {
	if clock > 0 {
		return clock - Version()
	}
	return 0
}

// cell is a column's value as JSON reads it.
func cell(value any) any {
	switch value := value.(type) {
	case []byte:
		return string(value)
	case time.Time:
		return written(value.UnixMilli())
	default:
		return value
	}
}

// columns is table's columns' names and types, lower case.
func columns(ctx context.Context, table string) (map[string]string, []string, error) {
	infos, err := schema.Columns(ctx, table)
	if err != nil {
		return nil, nil, err
	}
	types := map[string]string{}
	names := make([]string, 0, len(infos))
	for _, info := range infos {
		types[info.Name] = strings.ToLower(info.Type)
		names = append(names, info.Name)
	}
	return types, names, nil
}

var anyType = reflect.TypeOf((*any)(nil)).Elem()

// rows is what query reads, as each column's value, whatever names has: Laravel Go scans into
// structs, so the struct is made for them.
func rows(ctx context.Context, query *db.Query, names []string) ([]map[string]any, error) {
	fields := make([]reflect.StructField, len(names))
	for i, name := range names {
		fields[i] = reflect.StructField{Name: fmt.Sprintf("C%d", i), Type: anyType, Tag: reflect.StructTag(fmt.Sprintf(`db:"%s"`, name))}
	}
	list := reflect.New(reflect.SliceOf(reflect.StructOf(fields)))
	if err := query.Select(names...).GetInto(ctx, list.Interface()); err != nil {
		return nil, err
	}
	found := make([]map[string]any, 0, list.Elem().Len())
	for i := range list.Elem().Len() {
		item := list.Elem().Index(i)
		row := map[string]any{}
		for j, name := range names {
			row[name] = cell(item.Field(j).Interface())
		}
		found = append(found, row)
	}
	return found, nil
}

// values is row, to write, each value as its column takes it: times as times, in UTC, which
// Postgres needs; and booleans as booleans, or numbers, as the column is.
func values(row map[string]any, types map[string]string) db.Values {
	out := db.Values{}
	for column, value := range row {
		kind := types[column]
		switch {
		case slices.Contains(times, column) || strings.HasPrefix(kind, "timestamp") || strings.HasPrefix(kind, "datetime"):
			if value == nil {
				out[column] = nil
			} else if at, ok := instant(value); ok {
				out[column] = time.UnixMilli(at).UTC()
			} else {
				out[column] = value
			}
		case kind == "boolean" || kind == "bool":
			out[column] = truthy(value)
		case strings.Contains(kind, "int"):
			if yes, ok := value.(bool); ok {
				out[column] = map[bool]int{false: 0, true: 1}[yes]
			} else {
				out[column] = value
			}
		default:
			out[column] = value
		}
	}
	return out
}

// writeNewer writes row, known as uuid, over the row with its uuid where that's an older edit than
// at (its updated_at; or as old, with ties) and owner's (when ownerColumn isn't empty), in one
// statement, so two writes at once can't leave the older behind; or as a new row, where there's
// none with its uuid. It reports whether it was written: someone else's row, or a newer edit, stays
// as it is. (Laravel Go writes every time in SQLite the same way, in UTC, so they compare as text.)
func writeNewer(ctx context.Context, table, uuid, ownerColumn string, owner any, at time.Time, ties bool, row db.Values) (bool, error) {
	operator := "<"
	if ties {
		operator = "<="
	}
	for range 2 {
		older := db.Table(table).Where("uuid", "=", uuid).WhereGroup(func(q *db.Query) *db.Query {
			return q.WhereNull("updated_at").OrWhere("updated_at", operator, at)
		})
		if ownerColumn != "" {
			older = older.Where(ownerColumn, "=", owner)
		}
		written, err := older.Update(ctx, row)
		if err != nil || written > 0 {
			return written > 0, err
		}
		// Nothing older of the owner's: the uuid's someone else's row, or a newer edit's...
		if taken, err := db.Table(table).Where("uuid", "=", uuid).Exists(ctx); err != nil || taken {
			return false, err
		}
		// ...or new, unless another write made it just now, when the update decides once more.
		if inserted, err := insertNew(ctx, table, row); err != nil || inserted {
			return inserted, err
		}
	}
	return false, nil
}

// insertNew inserts row, unless another write has just made a row with its uuid: on Postgres,
// where a failed insert ends the transaction it's in, that's skipped rather than failed.
func insertNew(ctx context.Context, table string, row db.Values) (bool, error) {
	if db.From(ctx).Dialect() == db.Postgres {
		inserted, err := db.Table(table).InsertOrIgnore(ctx, row)
		return inserted > 0, err
	}
	err := db.Table(table).Insert(ctx, row)
	if db.IsUniqueViolation(err) {
		return false, nil
	}
	return err == nil, err
}

func truthy(value any) any {
	switch value := value.(type) {
	case bool:
		return value
	case float64:
		return value != 0
	case int64:
		return value != 0
	case json.Number:
		return value.String() != "0"
	case string:
		return value == "1" || value == "true"
	default:
		return value
	}
}

// ---------------------------------------------------------------------------------------------
// On the phone
// ---------------------------------------------------------------------------------------------

func init() {
	accounts.Register(accounts.Keeper{LastTry: lastTry, ForgetAll: forgetAll, ForgetOthers: forgetOthers})
}

// Migrate makes the phone's record of its syncs (each table's cursor, when it last sent its
// changes, the route it's kept in step with, and whose account it's kept for), from one of the
// app's migrations. One made by an earlier version gets the columns it lacks.
//
// A synced table's own migration indexes its updated_at too, which the phone finds its changes
// with: table.Timestamps(); table.Index("updated_at").
func Migrate(ctx context.Context) error {
	exists, err := schema.HasTable(ctx, state)
	if err != nil {
		return err
	}
	if !exists {
		return schema.Create(ctx, state, func(table *schema.Blueprint) {
			table.String("name").Unique()
			table.BigInteger("cursor").Default(0)
			table.BigInteger("pushed").Default(0)
			table.String("path").Nullable()
			table.String("after").Nullable()
			table.String("account").Nullable()
		})
	}
	// Made by an earlier version: where a sync's up to among its pages, and whose a table is...
	for _, column := range []string{"after", "account"} {
		has, err := schema.HasColumn(ctx, state, column)
		if err != nil {
			return err
		}
		if !has {
			if err := schema.Alter(ctx, state, func(table *schema.Blueprint) { table.String(column).Nullable() }); err != nil {
				return err
			}
		}
	}
	return nil
}

type progress struct {
	Cursor  int64   `db:"cursor"`
	Pushed  int64   `db:"pushed"`
	Path    *string `db:"path"`
	After   *string `db:"after"`
	Account *string `db:"account"`
}

func where(ctx context.Context, table string) (progress, error) {
	if err := Migrate(ctx); err != nil {
		return progress{}, err
	}
	found, err := db.Table(state).Where("name", "=", table).Get[progress](ctx)
	if err != nil || len(found) == 0 {
		return progress{}, err
	}
	return found[0], nil
}

// earliest is midnight, in UTC, two days before at: no later than any time at at or after, in any
// time zone, so the index on updated_at finds them.
func earliest(at int64) time.Time {
	day := time.UnixMilli(at).UTC().Add(-48 * time.Hour)
	return time.Date(day.Year(), day.Month(), day.Day(), 0, 0, 0, 0, time.UTC)
}

// changedSince is table's rows changed on the phone since since, without their IDs: those the
// index on updated_at finds from a little before, and of those, the ones changed since.
func changedSince(ctx context.Context, table string, since int64) ([]map[string]any, error) {
	_, names, err := columns(ctx, table)
	if err != nil {
		return nil, err
	}
	recent := db.Table(table)
	if since > 0 {
		recent = recent.Where("updated_at", ">=", earliest(since))
	}
	all, err := rows(ctx, recent, names)
	if err != nil {
		return nil, err
	}
	changed := []map[string]any{}
	for _, row := range all {
		if at, ok := instant(row["updated_at"]); ok && at > since {
			delete(row, "id")
			changed = append(changed, row)
		}
	}
	return changed, nil
}

// IsWaiting reports whether table has changes the server hasn't had yet, such as made offline.
func IsWaiting(ctx context.Context, table string) (bool, error) {
	if err := checked(table); err != nil {
		return false, err
	}
	at, err := where(ctx, table)
	if err != nil {
		return false, err
	}
	changed, err := changedSince(ctx, table, at.Pushed)
	return len(changed) > 0, err
}

var (
	// forgottenMu guards forgotten: how many times each table's been forgotten, so a sync that
	// started before keeps nothing.
	forgottenMu sync.Mutex
	forgotten   = map[string]uint64{}

	// writes is the phone's writes of what syncs bring, and forgetting tables, one at a time: a
	// table's forgotten before a sync's page is kept, or after, never part way through.
	writes sync.Mutex

	// syncing is one sync of each table at a time, so each starts where the last left off.
	syncingMu sync.Mutex
	syncing   = map[string]*sync.Mutex{}
)

// generation is how many times table's been forgotten.
func generation(table string) uint64 {
	forgottenMu.Lock()
	defer forgottenMu.Unlock()
	return forgotten[table]
}

// generations is how many times each table's been forgotten.
func generations() map[string]uint64 {
	forgottenMu.Lock()
	defer forgottenMu.Unlock()
	return maps.Clone(forgotten)
}

// Sync sends table's changes since the last sync to the server, and keeps what changed there
// since, unless the phone's row is newer. The server answers a page at a time, and each page is
// asked for until there are no more. [Changed] says when rows came.
//
// It fails when the server can't be reached or refuses, or the database can't be read or written:
// what's waiting stays, for the next try, which starts where this one stopped. And when the table's
// forgotten as it syncs ([Forget]), such as as its account signs out: what came isn't kept.
func Sync(ctx context.Context, table string, remote laranative.Remote) (Synced, error) {
	if err := checked(table); err != nil {
		return Synced{}, err
	}
	return syncSince(ctx, table, remote, generation(table))
}

// syncSince is [Sync], keeping nothing if table's been forgotten since generation.
func syncSince(ctx context.Context, table string, remote laranative.Remote, since uint64) (Synced, error) {
	if err := checked(table); err != nil {
		return Synced{}, err
	}
	syncingMu.Lock()
	lock, ok := syncing[table]
	if !ok {
		lock = &sync.Mutex{}
		syncing[table] = lock
	}
	syncingMu.Unlock()
	lock.Lock()
	defer lock.Unlock()

	at, err := where(ctx, table)
	if err != nil {
		return Synced{}, err
	}
	started := Version()
	changed, err := changedSince(ctx, table, at.Pushed)
	if err != nil {
		return Synced{}, err
	}
	sent := len(changed)
	after := ""
	if at.After != nil {
		after = *at.After
	}
	received := 0
	for first := true; ; first = false {
		// The phone's changes go with the first page...
		request := Exchange{Cursor: at.Cursor, After: &after, Rows: changed, Clock: Version()}
		changed = []map[string]any{}
		client := httpclient.JSON(request).Timeout(20 * time.Second)
		if remote.Bearer != "" {
			client = client.Token(remote.Bearer)
		}
		res, err := client.Post(ctx, remote.URL)
		if err != nil {
			return Synced{}, err
		}
		if !res.Successful() {
			return Synced{}, fmt.Errorf("the sync server answered HTTP %d", res.Status)
		}
		answer, err := res.JSON[Exchange]()
		if err != nil {
			return Synced{}, err
		}
		next := ""
		if answer.More && answer.After != nil && *answer.After != after {
			next = *answer.After
		}
		if answer.More && next == "" {
			return Synced{}, errors.New("the sync server said there's more, but not from where")
		}

		// ...and what comes is kept, unless the table's been forgotten since the sync started (its
		// account signed out, say): then it's no longer this account's to keep.
		got, err := keepPage(ctx, table, since, started, first, answer, next)
		received += got
		if err != nil {
			return Synced{}, err
		}
		if next == "" {
			break
		}
		after = next
	}

	if received > 0 {
		if err := view.Notify(ctx, Changed, map[string]string{"table": table}); err != nil {
			return Synced{}, err
		}
	}
	return Synced{Sent: sent, Received: received}, nil
}

// keepPage keeps a page of table's sync, the answer, unless table's been forgotten since since,
// with where the sync's up to: next, part way through, or the answer's cursor; and, after the
// first page, that the phone's changes since started went.
func keepPage(ctx context.Context, table string, since uint64, started int64, first bool, answer Exchange, next string) (int, error) {
	writes.Lock()
	defer writes.Unlock()
	if generation(table) != since {
		return 0, fmt.Errorf("`%s` was forgotten as it synced, so what came isn't kept", table)
	}
	received, err := keepRows(ctx, table, answer.Rows, skew(answer.Clock))
	if err != nil {
		return received, err
	}
	update := db.Values{}
	if first {
		update["pushed"] = started
	}
	if next != "" {
		// Part way through: an interrupted sync starts again from here...
		update["after"] = next
	} else {
		update["cursor"], update["after"] = answer.Cursor, nil
	}
	return received, db.Table(state).UpdateOrInsert(ctx, db.Values{"name": table}, update)
}

// keepRows keeps rows, which came from the server, whose clock is serverAhead of the phone's:
// each unless the phone changed it since (its edit goes next time). It's how many were kept.
func keepRows(ctx context.Context, table string, rows []map[string]any, serverAhead int64) (int, error) {
	count := 0
	for _, row := range rows {
		// On this phone's clock...
		row = shifted(row, -serverAhead)
		uuid, _ := row["uuid"].(string)
		if uuid == "" {
			continue
		}
		delete(row, "id")
		written := false
		if at, ok := instant(row["updated_at"]); ok {
			// ...over an older edit, or the same, in one statement, so an edit saved meanwhile stays.
			var err error
			if written, err = writeNewer(ctx, table, uuid, "", nil, time.UnixMilli(at).UTC(), true, values(row, nil)); err != nil {
				return count, err
			}
		} else {
			// A row without a time is kept only as a new one.
			taken, err := db.Table(table).Where("uuid", "=", uuid).Exists(ctx)
			if err != nil {
				return count, err
			}
			if !taken {
				if err := db.Table(table).Insert(ctx, values(row, nil)); err != nil {
					return count, err
				}
				written = true
			}
		}
		if written {
			count++
		}
	}
	return count, nil
}

// Keep keeps table in step with the signed-in account's server, at its route path (such as
// /api/sync/tasks): it syncs whenever [ChangedHere] is called for it, as the phone comes back online,
// and, with the background plugin, in the background once it's online. Call it after signing in:
// the table is that account's from then on, and signing out forgets it ([Forget]).
func Keep(ctx context.Context, table, path string) error {
	if err := checked(table); err != nil {
		return err
	}
	if err := Migrate(ctx); err != nil {
		return err
	}
	keep := db.Values{"path": path}
	if signedIn, ok, err := account.Current(ctx); err == nil && ok {
		keep["account"] = accounts.Identity(signedIn.Server, signedIn.Email)
	}
	return db.Table(state).UpdateOrInsert(ctx, db.Values{"name": table}, keep)
}

// kept is a table [Keep] keeps in step: its name, its route, and whose account it's kept for (none,
// if it was kept before anyone signed in).
type kept struct {
	Name    string  `db:"name"`
	Path    string  `db:"path"`
	Account *string `db:"account"`
}

// isFor reports whether it may sync as identity: it's theirs, or no one's yet.
func (k kept) isFor(identity string) bool {
	return k.Account == nil || *k.Account == "" || *k.Account == identity
}

func keptTables(ctx context.Context) ([]kept, error) {
	if err := Migrate(ctx); err != nil {
		return nil, err
	}
	return db.Table(state).WhereNotNull("path").Get[kept](ctx)
}

// SyncKept syncs every table [Keep] keeps in step, as the signed-in account (none, signed out),
// each only if it's that account's. One that can't reach the server, with changes waiting, asks
// for time once the phone's online.
func SyncKept(ctx context.Context) error {
	// Each table's generation, before whose it is is read...
	before := generations()
	tables, err := keptTables(ctx)
	if err != nil || len(tables) == 0 {
		return err
	}
	signedIn, ok, err := account.Current(ctx)
	if err != nil || !ok {
		return err
	}
	identity := accounts.Identity(signedIn.Server, signedIn.Email)
	for _, table := range tables {
		if !table.isFor(identity) {
			continue
		}
		if _, err := syncSince(ctx, table.Name, signedIn.Remote(table.Path), before[table.Name]); err != nil {
			if waiting, _ := IsWaiting(ctx, table.Name); waiting {
				_ = background.WhenOnline(ctx)
			}
		}
	}
	return nil
}

// ChangedHere says table changed on the phone, as a row was saved: it syncs now, if the phone's
// online, and otherwise once it is. For a table [Keep] keeps in step.
func ChangedHere(ctx context.Context, table string) {
	since := generation(table)
	go func() {
		ctx := context.WithoutCancel(ctx)
		at, err := where(ctx, table)
		if err != nil || at.Path == nil {
			return
		}
		signedIn, ok, err := account.Current(ctx)
		if err != nil || !ok {
			return
		}
		if !(kept{Account: at.Account}).isFor(accounts.Identity(signedIn.Server, signedIn.Email)) {
			return
		}
		if _, err := syncSince(ctx, table, signedIn.Remote(*at.Path), since); err != nil {
			if waiting, _ := IsWaiting(ctx, table); waiting {
				_ = background.WhenOnline(ctx)
			}
		}
	}()
}

// Listener syncs the tables [Keep] keeps in step as the phone comes back online, and when the
// phone gives the app time in the background: add it to the app's listeners.
func Listener() laravel.Listener {
	return laravel.Listen(func(ctx context.Context, event laranative.NativeEvent) error {
		if network.CameOnline(event) || background.IsRun(event) {
			return SyncKept(ctx)
		}
		return nil
	})
}

// Forget forgets table, as signing out does for each table kept or watched: its watching stops, a
// sync in flight keeps nothing of what it brings, and its rows go, with where it's up to with the
// server and what was waiting to go. It's no longer kept in step: [Keep] it again to.
func Forget(ctx context.Context, table string) error {
	if err := checked(table); err != nil {
		return err
	}
	watchedMu.Lock()
	delete(watched, table)
	watchedMu.Unlock()
	if err := Migrate(ctx); err != nil {
		return err
	}
	writes.Lock()
	defer writes.Unlock()
	// Where it's up to goes first: rows left by a failure are fetched again, rather than missed...
	if _, err := db.Table(state).Where("name", "=", table).Delete(ctx); err != nil {
		return err
	}
	if _, err := db.Table(table).Delete(ctx); err != nil {
		return err
	}
	// ...and a sync that started before this keeps nothing. (Counted once forgotten, so a sync that
	// starts after finds the table no longer kept.)
	forgottenMu.Lock()
	forgotten[table]++
	forgottenMu.Unlock()
	return nil
}

// forgetEach forgets each of tables, every one tried.
func forgetEach(ctx context.Context, tables []string) error {
	var failed []error
	for _, table := range tables {
		failed = append(failed, Forget(ctx, table))
	}
	return errors.Join(failed...)
}

// forgetAll forgets every table kept in step or watched: the account signed out.
func forgetAll(ctx context.Context) error {
	tables, err := keptTables(ctx)
	if err != nil {
		return err
	}
	names := []string{}
	for _, table := range tables {
		names = append(names, table.Name)
	}
	watchedMu.Lock()
	for table := range watched {
		names = append(names, table)
	}
	watchedMu.Unlock()
	slices.Sort(names)
	return forgetEach(ctx, slices.Compact(names))
}

// forgetOthers forgets the tables kept for anyone but identity, who's signing in with no one else
// signed in (whose account's gone from the phone, say).
func forgetOthers(ctx context.Context, identity string) error {
	tables, err := keptTables(ctx)
	if err != nil {
		return err
	}
	names := []string{}
	for _, table := range tables {
		if table.Account != nil && *table.Account != "" && *table.Account != identity {
			names = append(names, table.Name)
		}
	}
	return forgetEach(ctx, names)
}

// lastTry has the tables kept for identity, signing out, with changes waiting, try a last sync, so
// edits made offline reach the server if the phone's online. What can't go is forgotten with the
// rest.
func lastTry(ctx context.Context, identity string, remote func(path string) laranative.Remote) {
	tables, err := keptTables(ctx)
	if err != nil {
		return
	}
	for _, table := range tables {
		if waiting, _ := IsWaiting(ctx, table.Name); table.isFor(identity) && waiting {
			_, _ = Sync(ctx, table.Name, remote(table.Path))
		}
	}
}

var (
	watchedMu sync.Mutex
	watched   = map[string]watch{}
	// runs numbers the watching loops started.
	runs atomic.Uint64
)

// watch is a table [Watch] keeps in step: until when, where it syncs, and which of the loops it's
// run by.
type watch struct {
	until  time.Time
	remote laranative.Remote
	run    uint64
}

// Watch keeps table in step with the server for duration from now, syncing it every few seconds, so
// others' changes arrive while it's on screen. Each call keeps it going for duration from then.
// Signing out, and [Forget], stop it.
func Watch(ctx context.Context, table string, remote laranative.Remote, duration time.Duration) {
	until := time.Now().Add(duration)
	watchedMu.Lock()
	if current, running := watched[table]; running {
		watched[table] = watch{until: until, remote: remote, run: current.run}
		watchedMu.Unlock()
		return
	}
	run := runs.Add(1)
	watched[table] = watch{until: until, remote: remote, run: run}
	watchedMu.Unlock()
	go func() {
		ctx := context.WithoutCancel(ctx)
		for {
			// Still this loop's to watch, and where it syncs, with its generation, read together, so
			// a table forgotten from now on keeps nothing...
			watchedMu.Lock()
			current, ok := watched[table]
			if !ok || current.run != run {
				watchedMu.Unlock()
				return
			}
			if time.Now().After(current.until) {
				delete(watched, table)
				watchedMu.Unlock()
				return
			}
			since := generation(table)
			watchedMu.Unlock()
			if _, err := syncSince(ctx, table, current.remote, since); err != nil {
				if waiting, _ := IsWaiting(ctx, table); waiting {
					_ = background.WhenOnline(ctx)
				}
			}
			time.Sleep(15 * time.Second)
		}
	}()
}

// ---------------------------------------------------------------------------------------------
// On the server
// ---------------------------------------------------------------------------------------------

// ServerTable is a synced table, on the server, which [Table] makes: whose rows a phone gets, which
// columns it may write, and how many rows it gets at a time.
type ServerTable struct {
	name    string
	owner   string
	ownerID any
	allowed []string
	page    int
}

// Table is the server's synced table name.
func Table(name string) ServerTable { return ServerTable{name: name, page: page} }

// OwnedBy limits it to the rows whose column is owner (the signed-in user's ID, say), which the
// rows the phone sends become.
func (t ServerTable) OwnedBy(column string, owner any) ServerTable {
	t.owner, t.ownerID = column, owner
	return t
}

// Columns are the columns phones may write, and get, beside uuid, updated_at, deleted_at and
// created_at: anything else a phone sends is left out.
func (t ServerTable) Columns(columns ...string) ServerTable {
	t.allowed = append([]string{}, columns...)
	return t
}

// PageSize is how many rows a phone gets at a time (500, unless this says otherwise; at least 1).
// A phone asks for the next page until it has them all; an earlier version's phone, which can't,
// gets them all at once.
func (t ServerTable) PageSize(rows int) ServerTable {
	t.page = max(rows, 1)
	return t
}

func (t ServerTable) allows(row map[string]any) map[string]any {
	out := map[string]any{}
	for column, value := range row {
		if slices.Contains(own, column) || slices.Contains(t.allowed, column) {
			out[column] = value
		}
	}
	return out
}

// Sync answers the phone's request, an [Exchange].
func (t ServerTable) Sync(r *web.Request) (Exchange, error) {
	var request Exchange
	decoder := json.NewDecoder(r.Body)
	decoder.UseNumber()
	if err := decoder.Decode(&request); err != nil {
		return Exchange{}, web.Errorf(422, "That isn't a sync: %v", err)
	}
	return t.Exchange(r.Context(), request)
}

// Exchange takes a phone's changes, where they're newer than the server's and the phone's to make,
// and answers with what changed since it last synced: a page of it, for a phone that sends After.
// It fails with a 422 when After isn't where a page ended.
func (t ServerTable) Exchange(ctx context.Context, request Exchange) (Exchange, error) {
	if err := checked(t.name); err != nil {
		return Exchange{}, err
	}
	now := Version()
	phoneAhead := skew(request.Clock)
	types, names, err := columns(ctx, t.name)
	if err != nil {
		return Exchange{}, err
	}
	for _, row := range request.Rows {
		row = shifted(row, -phoneAhead)
		uuid, _ := row["uuid"].(string)
		changed, ok := instant(row["updated_at"])
		if uuid == "" || !ok {
			continue
		}
		// Nothing changed later than now: a row from the future would win against everyone's
		// edits from then on...
		if changed > now+ahead {
			changed = now
			row["updated_at"] = written(now)
		}
		kept := t.allows(row)
		if t.owner != "" {
			kept[t.owner] = t.ownerID
		}
		kept["synced_at"] = now
		// Only over this owner's row, where it's an older edit, in one statement, so two phones'
		// edits at once leave the newer; or as a new row. Someone else's row stays as it is.
		if _, err := writeNewer(ctx, t.name, uuid, t.owner, t.ownerID, time.UnixMilli(changed).UTC(), false, values(kept, types)); err != nil {
			return Exchange{}, err
		}
	}

	// What changed since the phone's cursor, or since the page it last had: in the order of
	// synced_at and then uuid, which no two rows share both of...
	from := position{settled: max(request.Cursor, now-settle), syncedAt: request.Cursor}
	if request.After != nil && *request.After != "" {
		var ok bool
		if from, ok = readPosition(*request.After); !ok {
			return Exchange{}, web.Errorf(422, "That isn't a sync: after isn't where a page ended.")
		}
	}
	query := db.Table(t.name).Where("synced_at", ">=", from.syncedAt)
	if from.uuid != "" {
		query = query.WhereGroup(func(q *db.Query) *db.Query {
			return q.Where("synced_at", ">", from.syncedAt).OrWhere("uuid", ">", from.uuid)
		})
	}
	if t.owner != "" {
		query = query.Where(t.owner, "=", t.ownerID)
	}
	query = query.OrderBy("synced_at").OrderBy("uuid")
	// A phone that sends After gets a page; one of an earlier version, every row.
	paged := request.After != nil
	if paged {
		query = query.Limit(t.page + 1)
	}
	found, err := rows(ctx, query, names)
	if err != nil {
		return Exchange{}, err
	}
	more := paged && len(found) > t.page
	if more {
		found = found[:t.page]
	}
	// A row a write takes the server a moment to commit, as this is answered, comes next time: the
	// cursor's a few seconds back from now, once the phone has every page.
	answer := Exchange{Cursor: max(request.Cursor, from.settled), Rows: []map[string]any{}, Clock: Version(), More: more}
	if more {
		last := found[len(found)-1]
		syncedAt, _ := toInt(last["synced_at"])
		uuid, _ := last["uuid"].(string)
		after := position{settled: from.settled, syncedAt: syncedAt, uuid: uuid}.String()
		answer.Cursor, answer.After = request.Cursor, &after
	}
	for _, row := range found {
		answer.Rows = append(answer.Rows, t.allows(row))
	}
	return answer, nil
}

// toInt is value, a whole number as a database driver reads it.
func toInt(value any) (int64, bool) {
	switch value := value.(type) {
	case int64:
		return value, true
	case int32:
		return int64(value), true
	case int:
		return int64(value), true
	case float64:
		return int64(value), true
	case string:
		whole, err := strconv.ParseInt(value, 10, 64)
		return whole, err == nil
	}
	return 0, false
}
