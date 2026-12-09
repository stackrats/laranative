// Package account is the Account tab: signing in to the app's server with an email and password
// (laranative.com/go/account), for a token the phone keeps in its Keychain or Keystore; then who's
// signed in, and signing out.
package account

import (
	"context"
	"log/slog"
	"strings"

	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"laranative.com/go/account"
	"laranative.com/go/notifications"
	"laranative.com/go/push"
	"laranative.com/go/tables"
	"laranative.com/go/view"

	"app/handlers/tasks"
	"app/services"
)

func Show(r *web.Request) *web.Response {
	server := services.From(r).Native.Server()
	signedIn, ok, _ := account.Current(r)
	if ok {
		server = signedIn.Server
	}
	return view.Template(r, "account", map[string]any{"Name": signedIn.Name, "Server": server})
}

type SignIn struct {
	Email    string `json:"email"`
	Password string `json:"password"`
}

func (f *SignIn) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Email, rule.Required, rule.Email, rule.Max(255)),
		rule.Field(&f.Password, rule.Required, rule.Max(1024)),
	)
}

func Store(r *web.Request) *web.Response {
	form, err := r.Validate[SignIn]()
	if err != nil {
		return web.Fail(err)
	}
	server := services.From(r).Native.Server()
	if server == "" {
		return web.Invalid("email", "The app has no server to sign in to: set NATIVE_SERVER_URL in .env.")
	}
	signedIn, err := account.SignIn(r, server, strings.TrimSpace(form.Email), form.Password)
	if err != nil {
		// The server's answer, such as "The email or password is wrong.", under the email...
		return web.Invalid("email", err.Error())
	}

	// The tasks keep in step with the server from now on, by themselves, starting now...
	if err := tables.Keep(r, "tasks", tasks.Sync); err != nil {
		return web.Fail(err)
	}
	tables.ChangedHere(r, "tasks")
	sharePushToken(r, signedIn)

	r.Session().Flash("status", "Signed in as "+signedIn.Name)
	return web.Redirect("/account")
}

// Destroy signs out: the token's forgotten, here and on the server, and so are this phone's tasks,
// so whoever signs in next sees none of them. Tasks waiting to go have a last try at the server
// first.
func Destroy(r *web.Request) *web.Response {
	if err := account.SignOut(r); err != nil {
		return web.Fail(err)
	}
	r.Session().Flash("status", "Signed out")
	return web.Redirect("/account")
}

// sharePushToken sends the phone's push token to the server, which sends to it with push.Send:
// with the push plugin (laranative plugin add push, and the app's Firebase project on Android).
// Without them, there's nothing to share.
func sharePushToken(ctx context.Context, signedIn account.Account) {
	ctx = context.WithoutCancel(ctx)
	go func() {
		if configured, err := notifications.CanPush(ctx); err != nil || !configured {
			return
		}
		if _, err := push.ShareToken(ctx, signedIn); err != nil {
			slog.WarnContext(ctx, "the phone's push token didn't reach the server", "error", err)
		}
	}()
}
