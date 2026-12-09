// Signing in on the phone, as the Account tab does, on a phone of the test's own: the phone keeps
// its token in secure storage, and its tasks go to the server (here, faked) behind it. Signing out
// forgets them, so nothing of one person's reaches whoever signs in next. (A phone's bridge is the
// test binary's from then on, so it has a package of its own.)

package phone_test

import (
	"context"
	"encoding/json"
	"slices"
	"strings"
	"sync"
	"testing"

	"go.laravel.com/httpclienttest"
	"go.laravel.com/laraveltest"

	laranative "laranative.com/go"
	"laranative.com/go/tables"
	"laranative.com/go/view"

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
	// No push, no device info: this phone has nothing else.
	return nil, &laranative.Error{Function: function, Code: "UNAVAILABLE", Message: "not on this phone"}
}

func (p *phone) wasAsked(function string) bool {
	p.mu.Lock()
	defer p.mu.Unlock()
	return slices.Contains(p.heard, function)
}

// server is the server, faked: a token for each person, and the titles each token sent. It can be
// out of reach.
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

func (s *server) answer(client *laraveltest.Client) *httpclienttest.Fake {
	return httpclienttest.New(client).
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
			return httpclienttest.JSON(map[string]any{"cursor": 1, "rows": []any{}})
		})).
		PreventStrayRequests()
}

// tabs is the tab bar every screen has.
func tabs(screen view.Screen) view.Screen {
	return screen.TabBar(view.TabItem("list", "Tasks", "/"), view.TabItem("person", "Account", "/account"))
}

func TestSignedInThePhonesTasksGoToTheServer(t *testing.T) {
	p := &phone{secureStorage: map[string]string{}}
	laranative.Install(p)
	client := tests.New(t, laraveltest.Env(map[string]string{"NATIVE_SERVER_URL": "https://server.test"}))
	ctx := client.Context()
	s := &server{sent: map[string][]string{}}
	fake := s.answer(client)
	waiting := func() bool {
		t.Helper()
		waiting, err := tables.IsWaiting(ctx, "tasks")
		if err != nil {
			t.Fatal(err)
		}
		return waiting
	}

	// A task added before signing in waits on the phone...
	client.PostJSON("/tasks", map[string]string{"title": "Buy milk"}).AssertRedirect("/")
	if waiting, err := tables.IsWaiting(ctx, "tasks"); err != nil || !waiting {
		t.Fatalf("the task waiting to sync, not %v (%v)", waiting, err)
	}

	// ...until it signs in, which keeps the token on the phone,
	client.PostJSON("/account", map[string]string{"email": "ada@example.com", "password": "password"}).
		AssertRedirect("/account").
		AssertExactJSON(tabs(view.NewScreen("Account")).Message("Signed in as Ada").Children(
			view.Section(view.Item("Ada").Icon("person").Subtitle("https://server.test")),
			view.Text("Your tasks are kept in step with the server, on every phone you sign in on.").Muted(),
			view.Button("Sign out", view.Submit("/account").Method("delete")).Outlined().FullWidth(),
		).JSON())

	// ...and from then on, the tasks keep in step with the server, as the token's user's.
	if err := tables.SyncKept(ctx); err != nil {
		t.Fatal(err)
	}
	if waiting, err := tables.IsWaiting(ctx, "tasks"); err != nil || waiting {
		t.Fatalf("nothing waiting once it's synced, not %v (%v)", waiting, err)
	}
	fake.AssertSent(func(req *httpclienttest.Request) bool {
		return req.URL == "https://server.test/api/sync/tasks" &&
			req.Header.Get("Authorization") == "Bearer ada-token" &&
			strings.Contains(string(req.Body), `"title":"Buy milk"`)
	})
	client.Get("/").AssertOK().
		AssertSee("On every phone signed in as Ada.").
		AssertSee("Buy milk").
		AssertDontSee("Sign in")

	// Offline, another task waits to go...
	s.reachable(false)
	client.PostJSON("/tasks", map[string]string{"title": "Call the plumber"}).AssertRedirect("/")
	if !waiting() {
		t.Fatal("the new task waiting to go")
	}

	// ...and signing out, still offline, forgets the token, and the phone's tasks: the last try at
	// sending the new one can't reach the server, so it's dropped with the rest. The Account tab
	// asks again, the Tasks tab has nothing, and the phone stops receiving pushes.
	client.DeleteJSON("/account").
		AssertRedirect("/account").
		AssertSee("Signed out").
		AssertSee(`"name":"email"`).
		AssertSee(`"name":"password"`)
	client.Get("/").AssertOK().
		AssertSee("Nothing to do").
		AssertDontSee("Buy milk").
		AssertDontSee("Call the plumber")
	if waiting() || !p.wasAsked("Notifications.UnregisterForPush") {
		t.Fatal("nothing waiting, and no more pushes")
	}

	// Grace signs in on the same phone, online: none of Ada's tasks go as hers.
	s.reachable(true)
	client.PostJSON("/account", map[string]string{"email": "grace@example.com", "password": "password"}).AssertRedirect("/account")
	if err := tables.SyncKept(ctx); err != nil {
		t.Fatal(err)
	}
	graces := s.titlesFrom("grace-token")
	if slices.Contains(graces, "Buy milk") || slices.Contains(graces, "Call the plumber") || slices.Contains(s.titlesFrom("ada-token"), "Call the plumber") {
		t.Fatalf("none of Ada's tasks as Grace's, not %v", graces)
	}
}
