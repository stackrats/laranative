// Two people signing in on the same phone in turn, on a phone of the test's own: nothing of the
// first's reaches the second, not on the phone, nor on the server as theirs. (A phone's bridge is
// the test binary's from then on, so it has a package of its own.)

package phone_test

import (
	"context"
	"encoding/json"
	"errors"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/httpclienttest"
	"go.laravel.com/laraveltest"

	laranative "laranative.com/go"
	"laranative.com/go/account"
	"laranative.com/go/tables"

	"app/tests"
)

// phone is a phone, as far as signing in needs one: its secure storage, and the calls it heard.
type phone struct {
	mu            sync.Mutex
	secureStorage map[string]string
	heard         []string
}

func (p *phone) Call(_ context.Context, function string, parameters json.RawMessage) (json.RawMessage, error) {
	var asked struct {
		Key   string `json:"key"`
		Value string `json:"value"`
	}
	_ = json.Unmarshal(parameters, &asked)
	p.mu.Lock()
	defer p.mu.Unlock()
	p.heard = append(p.heard, function)
	switch function {
	case "SecureStorage.Set":
		p.secureStorage[asked.Key] = asked.Value
		return json.RawMessage(`{}`), nil
	case "SecureStorage.Get":
		value, ok := p.secureStorage[asked.Key]
		if !ok {
			return json.RawMessage(`{"value": null}`), nil
		}
		return json.Marshal(map[string]string{"value": value})
	case "SecureStorage.Delete":
		delete(p.secureStorage, asked.Key)
		return json.RawMessage(`{}`), nil
	case "View.Event":
		return json.RawMessage(`{}`), nil
	}
	// No push, no device info, no background work: this phone has nothing else.
	return nil, &laranative.Error{Function: function, Code: "UNAVAILABLE", Message: "not on this phone"}
}

func (p *phone) wasAsked(function string) bool {
	p.mu.Lock()
	defer p.mu.Unlock()
	return slices.Contains(p.heard, function)
}

// server is the app's server, faked: a token for each person, the tasks each has there, and the
// titles each token sent. It can be out of reach.
type server struct {
	mu   sync.Mutex
	away bool
	sent map[string][]string
}

func (s *server) reachable(reachable bool) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.away = !reachable
}

func (s *server) titlesFrom(token string) []string {
	s.mu.Lock()
	defer s.mu.Unlock()
	return append([]string{}, s.sent[token]...)
}

func (s *server) answer(client *laraveltest.Client) {
	httpclienttest.New(client).
		Respond("server.test/api/laranative/tokens", httpclienttest.AnswerFunc(func(req *httpclienttest.Request) httpclienttest.Answer {
			s.mu.Lock()
			defer s.mu.Unlock()
			if s.away {
				return httpclienttest.JSON(map[string]any{}).WithStatus(503)
			}
			// Signing out; or in, as Ada or Grace...
			if req.Method == "DELETE" {
				return httpclienttest.JSON(map[string]any{})
			}
			who := "Grace"
			if strings.Contains(string(req.Body), "ada@example.com") {
				who = "Ada"
			}
			return httpclienttest.JSON(map[string]any{"token": strings.ToLower(who) + "-token", "name": who})
		})).
		Respond("server.test/api/sync/tasks", httpclienttest.AnswerFunc(func(req *httpclienttest.Request) httpclienttest.Answer {
			s.mu.Lock()
			defer s.mu.Unlock()
			if s.away {
				return httpclienttest.JSON(map[string]any{}).WithStatus(503)
			}
			token := strings.TrimPrefix(req.Header.Get("Authorization"), "Bearer ")
			var sent tables.Exchange
			_ = json.Unmarshal(req.Body, &sent)
			for _, row := range sent.Rows {
				title, _ := row["title"].(string)
				s.sent[token] = append(s.sent[token], title)
			}
			uuid, title := "from-graces-server", "Grace's task, from the server"
			if token == "ada-token" {
				uuid, title = "from-adas-server", "Ada's task, from the server"
			}
			at := "2025-12-08 09:00:00"
			return httpclienttest.JSON(map[string]any{"cursor": 1, "rows": []any{
				map[string]any{"uuid": uuid, "title": title, "done": false, "created_at": at, "updated_at": at, "deleted_at": nil},
			}})
		}))
}

func TestNothingOfOnePersonsReachesTheNext(t *testing.T) {
	p := &phone{secureStorage: map[string]string{}}
	laranative.Install(p)
	client := tests.New(t)
	ctx := client.Context()
	s := &server{sent: map[string][]string{}}
	s.answer(client)

	signIn := func(email string) {
		t.Helper()
		if _, err := account.SignIn(ctx, "https://server.test", email, "password"); err != nil {
			t.Fatal(err)
		}
		if err := tables.Keep(ctx, "tasks", "/api/sync/tasks"); err != nil {
			t.Fatal(err)
		}
	}
	syncKept := func() {
		t.Helper()
		if err := tables.SyncKept(ctx); err != nil {
			t.Fatal(err)
		}
	}
	add := func(title string) {
		t.Helper()
		now := time.Now()
		if err := db.Table("tasks").Insert(ctx, db.Values{"uuid": title, "title": title, "done": false, "created_at": now, "updated_at": now}); err != nil {
			t.Fatal(err)
		}
	}
	titles := func() []string {
		t.Helper()
		found, err := db.Table("tasks").OrderBy("title").Pluck[string](ctx, "title")
		if err != nil {
			t.Fatal(err)
		}
		return found
	}
	waiting := func() bool {
		t.Helper()
		waiting, err := tables.IsWaiting(ctx, "tasks")
		if err != nil {
			t.Fatal(err)
		}
		return waiting
	}
	noneStartingWith := func(titles []string, prefix string) bool {
		return !slices.ContainsFunc(titles, func(title string) bool { return strings.HasPrefix(title, prefix) })
	}

	// Ada signs in, and her tasks arrive...
	signIn("ada@example.com")
	syncKept()
	if got := titles(); !slices.Equal(got, []string{"Ada's task, from the server"}) {
		t.Fatalf("Ada's tasks, not %v", got)
	}

	// ...then, offline, she adds one, which waits to go.
	s.reachable(false)
	add("Ada's offline task")
	if !waiting() {
		t.Fatal("Ada's task waiting to go")
	}

	// Still offline, she signs out: the last try can't reach the server, so her task's dropped with
	// the rest of hers, and the phone stops receiving her pushes.
	if err := account.SignOut(ctx); err != nil {
		t.Fatal(err)
	}
	if got := titles(); len(got) != 0 || waiting() {
		t.Fatalf("nothing of Ada's on the phone, not %v", got)
	}
	if !p.wasAsked("Notifications.UnregisterForPush") {
		t.Fatal("the phone's push token forgotten")
	}

	// Grace signs in, online: she has her own tasks, and none of Ada's went as hers.
	s.reachable(true)
	signIn("grace@example.com")
	syncKept()
	if got := titles(); !slices.Equal(got, []string{"Grace's task, from the server"}) {
		t.Fatalf("Grace's tasks, not %v", got)
	}
	if !noneStartingWith(s.titlesFrom("grace-token"), "Ada") || slices.Contains(s.titlesFrom("ada-token"), "Ada's offline task") {
		t.Fatalf("none of Ada's sent, not %v and %v", s.titlesFrom("grace-token"), s.titlesFrom("ada-token"))
	}

	// Offline again, Grace adds a task; then, back online, Ada signs in over her, without Grace
	// signing out first. Grace's task goes first, as hers...
	s.reachable(false)
	add("Grace's new task")
	s.reachable(true)
	signIn("ada@example.com")
	if !slices.Contains(s.titlesFrom("grace-token"), "Grace's new task") {
		t.Fatalf("Grace's task sent as hers, not %v", s.titlesFrom("grace-token"))
	}

	// ...and then nothing of Grace's stays: Ada has her own tasks alone.
	syncKept()
	if got := titles(); !slices.Equal(got, []string{"Ada's task, from the server"}) {
		t.Fatalf("Ada's tasks alone, not %v", got)
	}
	if !noneStartingWith(s.titlesFrom("ada-token"), "Grace") {
		t.Fatalf("none of Grace's sent as Ada's, not %v", s.titlesFrom("ada-token"))
	}
}

func TestAnAccountWithTwoFactorsSignsInWithItsCode(t *testing.T) {
	// (The first phone installed stays, with whoever another test left signed in.)
	laranative.Install(&phone{secureStorage: map[string]string{}})
	client := tests.New(t)
	ctx := client.Context()
	// A server as Laravel's guide to signing mobile apps in has it...
	httpclienttest.New(client).Respond("server.test/api/laranative/tokens", httpclienttest.AnswerFunc(func(req *httpclienttest.Request) httpclienttest.Answer {
		if req.Method == "DELETE" {
			return httpclienttest.JSON(map[string]any{})
		}
		var form map[string]string
		if err := json.Unmarshal(req.Body, &form); err != nil || form["password"] != "password" || form["device"] != "A phone" {
			t.Errorf("the phone sent %s", req.Body)
		}
		switch code, given := form["code"]; {
		case !given:
			return httpclienttest.JSON(map[string]any{"two_factor": true})
		case code == "123456":
			return httpclienttest.JSON(map[string]any{"token": "adas-token", "name": "Ada"})
		default:
			return httpclienttest.JSON(map[string]any{"message": "The provided two-factor authentication code was invalid."}).WithStatus(422)
		}
	}))
	const server, email, password = "https://server.test", "ada@example.com", "password"
	if err := account.SignOut(ctx); err != nil {
		t.Fatal(err)
	}

	if _, err := account.SignIn(ctx, server, email, password); !errors.Is(err, account.ErrCodeNeeded) {
		t.Fatalf("a code asked for, not %v", err)
	}
	if _, err := account.SignInWithCode(ctx, server, email, password, "000000"); err == nil || !strings.Contains(err.Error(), "code was invalid") {
		t.Fatalf("the server's word on a wrong code, not %v", err)
	}
	if _, signedIn, _ := account.Current(ctx); signedIn {
		t.Fatal("signed in without the code")
	}
	signedIn, err := account.SignInWithCode(ctx, server, email, password, " 123456 ")
	if err != nil || signedIn.Name != "Ada" || signedIn.Token != "adas-token" {
		t.Fatalf("signed in as %v, with %v", signedIn, err)
	}
}
