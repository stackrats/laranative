// The phone's screens, its tabs: Tasks, kept in the phone's SQLite and waiting to sync, and
// Account, for signing in. (Here there's no phone, so no secure storage: nobody's signed in.)

package feature_test

import (
	"net/url"
	"testing"

	"go.laravel.com/httpclienttest"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"laranative.com/go/tables"
	"laranative.com/go/view"

	"app/models"
	"app/tests"
)

// withAServer is the app, with its server at https://server.test.
func withAServer(t *testing.T) *laraveltest.Client {
	return tests.New(t, laraveltest.Env(map[string]string{"NATIVE_SERVER_URL": "https://server.test/"}))
}

// screen is a screen of the app's: the tab bar, on every one.
func screen(title string) view.Screen {
	return view.NewScreen(title).TabBar(view.TabItem("list", "Tasks", "/"), view.TabItem("person", "Account", "/account"))
}

// tasksTab is the Tasks tab: a task's added in words, with the + button, and the screen shows the
// server's changes as they arrive.
func tasksTab(body ...view.Node) view.Screen {
	add := view.Submit("/tasks").Prompt(view.Prompt("New task", "title").Placeholder("What to do").Button("Add"))
	return screen("Tasks").ReloadOn(tables.Changed).Floating("add", "New task", add).Children(body...)
}

// signInCard asks to sign in, on the Tasks tab, until the phone has.
var signInCard = view.Card(
	view.Text("Sign in to keep your tasks on all your phones.").Muted(),
	view.Button("Sign in", view.Visit("/account").Tab()).Tonal(),
)

// signInForm is the Account tab's form, with what was typed, and what's wrong with it.
func signInForm(email, emailError, passwordError string) []view.Node {
	emailField := view.Field("email").Label("Email").Email()
	if email != "" {
		emailField = emailField.Value(email)
	}
	if emailError != "" {
		emailField = emailField.Error(emailError)
	}
	passwordField := view.Field("password").Label("Password").Password()
	if passwordError != "" {
		passwordField = passwordField.Error(passwordError)
	}
	return []view.Node{
		view.Text("Sign in to https://server.test to keep your tasks on all your phones.").Muted(),
		view.Section(emailField, passwordField),
		view.Button("Sign in", view.Submit("/account")).FullWidth(),
	}
}

func TestTheTasksTabStartsEmptyWithTheTabBar(t *testing.T) {
	client := tests.New(t)

	client.Get("/").AssertOK().
		AssertHeader("Content-Type", view.ContentType).
		AssertExactJSON(tasksTab(
			signInCard,
			view.Empty("Nothing to do").Icon("check").Message("Tap + to add one."),
		).JSON())
}

func TestTasksAreAddedDoneAndDeletedWaitingToSync(t *testing.T) {
	client := tests.New(t)
	ctx := client.Context()

	client.PostJSON("/tasks", map[string]string{"title": "  Buy milk "}).AssertRedirect("/")
	client.PostJSON("/tasks", map[string]string{"title": "Call Ada"}).AssertRedirect("/")
	client.PostJSON("/tasks", map[string]string{"title": ""}).AssertUnprocessable().AssertInvalid("title")
	if waiting, err := tables.IsWaiting(ctx, "tasks"); err != nil || !waiting {
		t.Fatalf("the new tasks waiting to sync, not %v (%v)", waiting, err)
	}

	milk, err := model.Query[models.Task]().WhereEq("title", "Buy milk").First(ctx)
	if err != nil {
		t.Fatal(err)
	}
	ada, err := model.Query[models.Task]().WhereEq("title", "Call Ada").First(ctx)
	if err != nil {
		t.Fatal(err)
	}
	client.PostJSON("/tasks/"+milk.UUID+"/done", nil).AssertRedirect("/")

	// Deleted, it's gone from the list, which says so...
	done := view.Item("Buy milk").Icon("check-circle").Detail("Done").On(view.Submit("/tasks/" + milk.UUID + "/done")).
		Swipe(view.MenuItem("Delete", view.Submit("/tasks/"+milk.UUID).Method("delete")).Icon("delete").Danger())
	client.DeleteJSON("/tasks/" + ada.UUID).AssertRedirect("/").
		AssertExactJSON(tasksTab(signInCard, view.Section(view.Keyed(milk.UUID, done))).Message("Deleted “Call Ada”").JSON())

	// ...and it's marked so, for the delete to reach the other phones.
	if ada, _, _ := models.TaskByUUID(ctx, ada.UUID); ada.DeletedAt == nil {
		t.Fatal("the deleted task marked deleted")
	}
	if milk, _, _ := models.TaskByUUID(ctx, milk.UUID); !milk.Done {
		t.Fatal("the task ticked done")
	}
}

func TestTheAccountTabAsksForAnEmailAndPassword(t *testing.T) {
	client := withAServer(t)

	client.Get("/account").AssertOK().AssertExactJSON(screen("Account").Children(signInForm("", "", "")...).JSON())

	// The phone sends JSON, and gets each field's error back, to show under it...
	client.PostJSON("/account", map[string]string{"email": "not an email", "password": ""}).
		AssertUnprocessable().
		AssertInvalid("email", "password")

	// ...and a form sent from a page comes back to the screen with them, and what was typed.
	client.From("/account").Post("/account", url.Values{"email": {"ada@example.com"}}).
		AssertRedirect("/account").
		AssertInvalid("password").
		AssertExactJSON(screen("Account").Children(signInForm("ada@example.com", "", "The password field is required.")...).JSON())
}

func TestTheServersNoIsShownUnderTheEmail(t *testing.T) {
	client := withAServer(t)
	httpclienttest.New(client).
		Respond("server.test/api/laranative/tokens", httpclienttest.JSON(map[string]any{"message": "The email or password is wrong."}).WithStatus(401)).
		PreventStrayRequests()

	client.PostJSON("/account", map[string]string{"email": "ada@example.com", "password": "guess"}).
		AssertUnprocessable().
		AssertInvalidMessage("email", "The email or password is wrong.")
}
