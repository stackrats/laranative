# LaraNative for Go

LaraNative for Go, at `laranative.com/go`, brings native screens and the phone's features to Laravel Go, with the same names and the same screens as the Rust crate. This page covers what's the same, what differs, and the packages.

## Creating a Go app

```sh
laranative new my-app --go --identifier com.example.myapp
```

It makes the app with Laravel's own CLI (`laravel new --go`), which needs Go 1.27 or later, then installs LaraNative into it. Its first route, `/`, is a native screen, in `handlers/welcome/welcome.go`. Its `.env` leaves the database out, so while you work on it, `laranative dev` keeps its data in SQLite in `storage/app`, as the phone does. Set `DATABASE_URL` for another.

`laranative` finds Laravel's CLI where `LARAVEL_CLI` says, at `~/.laravel/bin/laravel`, or on the `PATH`; and Go where `GO` says, on the `PATH`, or the newest in `~/sdk`.

For an existing Laravel Go app, `laranative install --identifier com.example.myapp` in its folder adds the same.

## What's the same

- **Laravel runs inside the phone app**, with its own SQLite, migrations on every launch, and queued jobs in its process.
- **Native screens**, built with `laranative.com/go/view`, make the same JSON as Rust's, so Compose and SwiftUI draw them unchanged.
- **A tap is a request** to the app's routes, and the redirect decides what shows.
- **The phone's features**, with the same functions and event names, and the same modules from `laranative plugin add`.
- **Accounts and synced tables**, speaking the same exchange as Rust's.
- **The tools**: `laranative dev`, LaraNative Dev, the dev console, `run android`, `run ios` and `build android`.

## What differs

- **Templates are Go templates**, `html/template`'s, rather than MiniJinja: `{{range}}`, `{{if}}` and `{{template}}`, with Laravel Go's helpers. [Templates](#templates)
- **No shared documents.** `sync` is Laravel Rust's alone for now.
- **No screen assertions** in Go's tests yet: they check a screen's response with Laravel Go's own client. [Testing](testing.md#in-laravel-go)
- **Client-side push registration is in `laranative.com/go/notifications`** (`RegisterForPush`, `CanPush`, `UnregisterForPush`, `PushOf`), while **server-side push** (`ShareToken`, `KeepTokenFrom`, `ForgetTokensFrom`, `Send`, `Migrate`, `Channel`) is in `laranative.com/go/push`.
- **Kept tables need a listener**: add `tables.Listener()` to the app's listeners. [Syncing tables](tables.md#in-laravel-go)
- **No `laranative:*` commands** in the app's console: use the `laranative` command.

## A screen

```go title="handlers/welcome/welcome.go"
package welcome

import (
	"go.laravel.com/web"
	"laranative.com/go/view"
)

func Show(r *web.Request) *web.Response {
	return view.NewScreen("Places").
		Action("add", "Drop a waypoint", view.Submit("/waypoints")).
		Refreshable().
		Child(view.Text("Where you've been.").Muted()).
		Child(view.Section(
			view.Item("The waterfall").Subtitle("1.2 km north").On(view.Visit("/waypoints/1")),
			view.Item("The lookout").Subtitle("3 km east").On(view.Visit("/waypoints/2")),
		).Title("Nearby")).
		Response()
}
```

```go title="routes/web.go"
route.Get("/", welcome.Show)
```

The builders are Rust's, in Go's style: `view.Item("…").Subtitle("…")`, `view.Button("Save", view.Submit("/settings")).FullWidth()`, `view.Keyed(key, node)`, `view.Visit(url).Sheet()`. `Response()` answers the route with the screen. [Components](components.md) has every part: Rust's `full_width` is Go's `FullWidth`, `rich_text` is `RichText`, and so on, with `Screen::new` as `view.NewScreen` and a field's `url` as `URL`.

## Templates

A screen can be a template in `resources/views`, as in Rust, written in Go's template language. The markup is the same: the same elements and attributes make the same screen.

```html title="resources/views/places/index.html"
<screen title="Places" refreshable>
    <search name="q" placeholder="Find a place" value="{{.Query}}"/>
    {{if .Places}}
    <section title="Nearby">
        {{range .Places}}
        <item key="place-{{.ID}}" icon="place" subtitle="{{.Distance}}">{{.Name}}</item>
        {{end}}
    </section>
    {{else}}
    <empty icon="search" message="Nothing nearby is called “{{.Query}}”.">No places</empty>
    {{end}}
</screen>
```

```go title="handlers/places/places.go"
func Index(r *web.Request) *web.Response {
	return view.Template(r, "places.index", map[string]any{"Query": query, "Places": found})
}
```

Laravel Go's helpers work in them, such as `old` and `error` for a form sent back, and a layout with `{{template}}` and `{{block}}`. `html/template` checks attributes it reads as links (`src`, `url`, `background` and `icon`): a `data:` or `file:` value there needs passing as `template.URL`. `view.FromMarkup` reads markup you've made yourself.

## The phone's features

```go
import (
	laranative "laranative.com/go"
	"laranative.com/go/dialog"
)

func Store(r *web.Request) *web.Response {
	// ...save the note...
	if laranative.IsAvailable() {
		_ = dialog.Toast(r.Context(), "Note saved")
	}
	return web.RedirectRoute("notes.index")
}
```

Each call takes a `context.Context`, and returns `laranative.ErrUnavailable` outside a native app, or a `*laranative.Error`, with its `Function`, `Code` and `Message`, when the phone's function fails.

## Events

A listener takes a `laranative.NativeEvent`, and is added to the app's listeners:

```go title="listeners/listeners.go"
var All = []laravel.Listener{
	laravel.Listen(func(ctx context.Context, event laranative.NativeEvent) error {
		if event.Is(dialog.ButtonPressed) {
			index, _ := event.Integer("index")
			// ...
		}
		return nil
	}),
	tables.Listener(),
}
```

[Events](events.md#the-events) has every event's name, with Go's constants.

## The packages

| Package | What's in it |
| --- | --- |
| `laranative.com/go` | `Toast`, `Call`, `IsAvailable`, `NativeEvent`, `ErrUnavailable`, `Error`, `Remote` |
| `laranative.com/go/view` | Native screens: `NewScreen`, and every part's builder |
| `laranative.com/go/account` | `SignIn`, `Current`, `SignOut`, and on the server `IssueToken`, `TokenUser`, `RevokeToken`, `RevokeAll`, `Migrate` |
| `laranative.com/go/tables` | `Keep`, `ChangedHere`, `Watch`, `Sync`, `IsWaiting`, `Listener`, `Migrate`, and on the server `Table(..).OwnedBy(..).Columns(..).Sync(r)` |
| `laranative.com/go/dialog` | `Toast`, `NewAlert(..).Button(..).ID(..).Show(ctx)` |
| `laranative.com/go/device` | `GetInfo`, `GetBattery`, `Vibrate`, `Flashlight` |
| `laranative.com/go/camera` | `TakePhoto`, `RecordVideo`, `Pick`, `MediaOf(event)` |
| `laranative.com/go/microphone` | `Start`, `Stop`, `Pause`, `Resume`, `Status`, `Level` |
| `laranative.com/go/audio` | `Play`, `Stop` |
| `laranative.com/go/share` | `URL`, `File` |
| `laranative.com/go/file` | `NewPicker().Types(..).Multiple().Pick(ctx)`, `Open`, `Move`, `Copy` |
| `laranative.com/go/clipboard` | `Write`, `Read` |
| `laranative.com/go/contacts` | `PhoneNumber`, `Email` |
| `laranative.com/go/calendar` | `NewEvent(title).Starts(..).Location(..).Add(ctx)` |
| `laranative.com/go/browser` | `Open`, `OpenInApp`, `OpenAuth` |
| `laranative.com/go/network` | `GetStatus`, `CameOnline(event)` |
| `laranative.com/go/securestorage` | `Set`, `Get`, `Delete` |
| `laranative.com/go/system` | `OpenAppSettings`, `KeepAwake`, `LockOrientation`, `PrivacyScreen`, `ResumedOf(event)` |
| `laranative.com/go/background` | `WhenOnline`, `IsRun(event)` |
| `laranative.com/go/scanner` | `Scan`, `Cancel` |
| `laranative.com/go/biometrics` | `GetStatus`, `NewPrompt(reason).Title(..).Authenticate(ctx)` |
| `laranative.com/go/geolocation` | `CurrentPosition`, `Locate`, `RecentPosition`, `GetPermissions`, `RequestPermissions`, `Distance`, `Bearing`, `NewWatch().Distance(..).Start(ctx)`, `StopWatching`, `MovedOf(event)` |
| `laranative.com/go/haptics` | `Impact`, `Feedback`, `Selection`, `Vibrate` |
| `laranative.com/go/notifications` | `NewNotification(id, title).Body(..).After(..).Show(ctx)`, `.Daily(..)` and `.Weekly(..)`, `Cancel`, `Pending`, `SetBadge`, `TapOf(event)`, and client-side push registration: `RegisterForPush`, `CanPush`, `UnregisterForPush`, `PushOf(event)` |
| `laranative.com/go/push` | Server-side push (FCM and APNs): `ShareToken`, `KeepTokenFrom`, `ForgetTokensFrom`, `ForgetUser`, `NewMessage`, `Send`, `Migrate`, `Channel` |
| `laranative.com/go/photos` | `Save` |
| `laranative.com/go/review` | `Request` |
| `laranative.com/go/purchases` | `Products`, `Buy`, `Owned`, `Finish` |
| `laranative.com/go/links` | The website's files for [links that open the app](links.md): `links.Package()` |
| `laranative.com/go/phone` | The phone build: `phone.Use(bootstrap.Options)` |

## The phone build

A Laravel Go app's phone app is the same Rust shell as a Laravel Rust app's, in `native/`. The Go app is built as a library that it loads, in the same process, with no port: `phone/main.go` is its `main` package.

```go title="phone/main.go"
package main

import (
	"laranative.com/go/phone"

	"app/bootstrap"
)

func init() { phone.Use(bootstrap.Options) }

func main() {}
```

`laranative run android`, `run ios` and `build android` build it with the rest: for Android with the NDK's compiler, and for iOS as a static library linked into the app.

Under `laranative dev`, a change to the app's Go is rebuilt by Go alone, in a few seconds, while the app keeps serving.

Hello Go, in LaraNative's `examples/`, is a Laravel Go app from `laravel new --go`, with a native call, and the server's side of accounts and a synced table, with tests.
