// Package tasks is the Tasks tab: the phone's tasks, kept in its own SQLite, offline too, and once
// it's signed in to the app's server, in step with it (laranative.com/go/tables), on every phone
// of the user's.
package tasks

import (
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/str"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"laranative.com/go/account"
	"laranative.com/go/tables"
	"laranative.com/go/view"

	"app/models"
)

// Sync is the server's route the tasks sync with (routes/api.go).
const Sync = "/api/sync/tasks"

func Index(r *web.Request) *web.Response {
	// The account the phone's signed in to: none, or none to be had outside the app (in a browser,
	// say, with no secure storage)...
	signedIn, ok, _ := account.Current(r)
	// ...and while the tasks are open, others' changes arrive, and the phone's go.
	if ok {
		tables.Watch(r, "tasks", signedIn.Remote(Sync), 2*time.Minute)
	}
	listed, err := models.ListedTasks(r)
	if err != nil {
		return web.Fail(err)
	}
	return view.Template(r, "tasks", map[string]any{"Tasks": listed, "SignedInAs": signedIn.Name})
}

type NewTask struct {
	Title string `json:"title"`
}

func (f *NewTask) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Title, rule.Required, rule.Max(200)))
}

func Store(r *web.Request) *web.Response {
	form, err := r.Validate[NewTask]()
	if err != nil {
		return web.Fail(err)
	}
	task := models.Task{UUID: str.UUID(), Title: strings.TrimSpace(form.Title)}
	if err := model.Create(r, &task); err != nil {
		return web.Fail(err)
	}
	// It syncs now, if the phone's signed in and online, and otherwise once it is.
	tables.ChangedHere(r, "tasks")
	return web.Redirect("/")
}

// Done ticks a task done, or to do again.
func Done(r *web.Request) *web.Response {
	task, found, err := models.TaskByUUID(r, r.PathValue("uuid"))
	if err != nil {
		return web.Fail(err)
	}
	if found {
		if err := model.Update(r, &task, db.Values{"done": !task.Done}); err != nil {
			return web.Fail(err)
		}
		tables.ChangedHere(r, "tasks")
	}
	return web.Redirect("/")
}

// Destroy deletes a task, here and, once it syncs, on the other phones: it's marked deleted,
// rather than gone, so the delete can reach them.
func Destroy(r *web.Request) *web.Response {
	task, found, err := models.TaskByUUID(r, r.PathValue("uuid"))
	if err != nil {
		return web.Fail(err)
	}
	if found {
		if err := model.Update(r, &task, db.Values{"deleted_at": date.Now(r)}); err != nil {
			return web.Fail(err)
		}
		tables.ChangedHere(r, "tasks")
		r.Session().Flash("status", "Deleted “"+task.Title+"”")
	}
	return web.Redirect("/")
}
