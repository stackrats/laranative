// Package api is the server's side, for phones: signing in, each for a token of its own
// (laranative.com/go/account), and the tasks they sync (laranative.com/go/tables), behind it.
package api

import (
	"strconv"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"laranative.com/go/account"
	"laranative.com/go/push"
	"laranative.com/go/tables"

	"app/models"
)

// Credentials are what a phone signs in with: an email and password, and the phone's name.
type Credentials struct {
	Email    string `json:"email"`
	Password string `json:"password"`
	Device   string `json:"device"`
}

func (f *Credentials) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Email, rule.Required, rule.Email, rule.Max(255)),
		rule.Field(&f.Password, rule.Required, rule.Max(1024)),
		rule.Field(&f.Device, rule.Max(120)),
	)
}

// SignIn is a phone signing in: a token for it, if the password's right.
func SignIn(r *web.Request) *web.Response {
	form, err := r.Validate[Credentials]()
	if err != nil {
		return web.Fail(err)
	}
	user, err := model.Query[models.User]().WhereEq("email", strings.TrimSpace(form.Email)).First(r)
	if err != nil && !db.IsNotFound(err) {
		return web.Fail(err)
	}
	// No such user is an empty ID, which IssueToken refuses, taking as long as a wrong password.
	id := ""
	if err == nil {
		id = strconv.FormatInt(user.ID, 10)
	}
	token, ok, err := account.IssueToken(r, id, user.Password, form.Password, form.Device)
	if err != nil {
		return web.Fail(err)
	}
	if !ok {
		return web.Abortf(401, "The email or password is wrong.")
	}
	return web.JSON(map[string]string{"token": token, "name": user.Name})
}

// SignOut is a phone signing out: its token's forgotten, and the push tokens it shared signed in
// with it, so it's sent nothing more of its user's.
func SignOut(r *web.Request) *web.Response {
	if err := account.RevokeToken(r); err != nil {
		return web.Fail(err)
	}
	if err := push.ForgetTokensFrom(r); err != nil {
		return web.Fail(err)
	}
	return web.JSON(map[string]any{})
}

// DeviceTokens is who a phone's token is for, on the routes behind it.
var DeviceTokens = auth.Via(func(r *web.Request) (*models.User, error) {
	id, ok, err := account.TokenUser(r)
	if err != nil || !ok {
		return nil, err
	}
	user, err := model.Find[models.User](r, id)
	if db.IsNotFound(err) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	return &user, nil
})

// SyncTasks is a phone's changed tasks, and those changed since it last synced: its user's alone,
// and only their titles and whether they're done.
func SyncTasks(r *web.Request) *web.Response {
	user := models.CurrentUser(r)
	tasks := tables.Table("tasks").OwnedBy("user_id", user.ID).Columns("title", "done")
	answer, err := tasks.Sync(r)
	if err != nil {
		return web.Fail(err)
	}
	return web.JSON(answer)
}

// PushToken is a phone's push token, for the notifications its user gets: push.ShareToken sends
// it, and push.Send sends to it.
func PushToken(r *web.Request) *web.Response {
	user := models.CurrentUser(r)
	if err := push.KeepTokenFrom(r, strconv.FormatInt(user.ID, 10)); err != nil {
		return web.Fail(err)
	}
	return web.NoContent()
}
