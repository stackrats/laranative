// Package account is phones signing in to the server, each for a token of its own
// (laranative.com/go/account), and the tasks they sync with it (laranative.com/go/tables).
package account

import (
	"encoding/json"
	"strconv"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/web"

	"laranative.com/go/account"
	"laranative.com/go/push"
	"laranative.com/go/tables"

	"app/models"
)

// SignIn is a phone signing in: a token for it, if the password's right.
func SignIn(r *web.Request) *web.Response {
	var form struct {
		Email    string `json:"email"`
		Password string `json:"password"`
		Device   string `json:"device"`
	}
	if err := json.NewDecoder(r.Body).Decode(&form); err != nil || form.Email == "" || form.Password == "" {
		return web.Abortf(422, "The email and password are required.")
	}
	users, err := db.Table("users").Where("email", "=", strings.TrimSpace(form.Email)).Get[models.User](r.Context())
	if err != nil {
		return web.Fail(err)
	}
	var id, hash, name string
	if len(users) > 0 {
		id, hash, name = strconv.FormatInt(users[0].ID, 10), users[0].Password, users[0].Name
	}
	token, ok, err := account.IssueToken(r.Context(), id, hash, form.Password, form.Device)
	if err != nil {
		return web.Fail(err)
	}
	if !ok {
		return web.Abortf(401, "The email or password is wrong.")
	}
	return web.JSON(map[string]string{"token": token, "name": name})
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
	users, err := db.Table("users").Where("id", "=", id).Get[models.User](r.Context())
	if err != nil || len(users) == 0 {
		return nil, err
	}
	return &users[0], nil
})

// PushToken is a phone's push token, for the notifications its user gets: push.ShareToken sends it.
func PushToken(r *web.Request) *web.Response {
	user := auth.User[models.User](r.Context())
	if err := push.KeepTokenFrom(r, strconv.FormatInt(user.ID, 10)); err != nil {
		return web.Fail(err)
	}
	return web.NoContent()
}

// SyncTasks is a phone's changed tasks, and those changed since it last synced: its user's alone,
// and only their titles and whether they're done.
func SyncTasks(r *web.Request) *web.Response {
	user := auth.User[models.User](r.Context())
	tasks := tables.Table("tasks").OwnedBy("user_id", user.ID).Columns("title", "done")
	answer, err := tasks.Sync(r)
	if err != nil {
		return web.Fail(err)
	}
	return web.JSON(answer)
}
