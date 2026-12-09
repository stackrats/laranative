![LaraNative](docs/images/laranative.svg)

Native mobile apps with Laravel Rust, or Laravel Go. Your routes answer with native screens, which
the phone draws with Jetpack Compose on Android and SwiftUI on iOS, and Laravel runs inside the app,
with its own SQLite database.

```rust
use laranative::view::{Screen, item, section, submit, visit};

pub async fn quests() -> Screen {
    Screen::new("Quests")
        .action("qr", "Scan to join", submit("/join/scan"))
        .child(section([
            item("Starter Quest").subtitle("4 checkpoints · 15 minutes").on(visit("/quests/1")),
        ]))
}
```

A tap is a request to your routes, and the redirect that follows decides what shows next. There's
no server in between: a tap never leaves the phone. A screen can also be a template in
`resources/views`, with loops and conditions, as a page's view is.

**[Read the docs](https://laranative.com/docs)** to build an app.

## Get started

You need Rust and Android Studio. `laranative doctor` checks the rest and says how to fix what's
missing.

```sh
cargo install laranative-cli    # the laranative command
laranative doctor
laranative new my-app           # --starter for tabs, sign-in and a synced table; --go for Laravel Go
cd my-app
laranative dev
```

The dev console opens in your browser. Open LaraNative Dev on your phone and scan **Connect**: your
app opens on the phone, and reloads as you save. `laranative run android` (or `run ios`, on a Mac)
installs it as an app of its own.

LaraNative 0.1 isn't published yet. Until it is, install the command from a checkout of this
repository, and build LaraNative Dev from it, which `laranative dev` then offers your phone under
**Get the app**:

```sh
cargo install --path apps/cli
laranative dev-app build
```

[Installation](https://laranative.com/docs/installation) and
[your first app](https://laranative.com/docs/first-app) go step by step.

## What's in it

- **Native screens**: lists, grids, forms with every kind of field, a tab bar, sheets, search,
  swipe actions and menus, prompts, Undo, Markdown, maps and video.
  [Native screens](https://laranative.com/docs/native-screens)
- **The phone's features**, called from your Laravel code. Dialogs, the device, sharing, files,
  the clipboard, contacts, the calendar, secure storage and more are built into every app. The
  camera and microphone are built in too: `laranative plugin add camera` adds the permissions they
  ask for. The rest are plugins an app adds with one command, so it carries only what it uses: the
  scanner, biometrics, location, notifications, push, maps, video, photos, ratings and in-app
  purchases. [Native features](https://laranative.com/docs/native-features)
- **Your own plugins**, built the same way as LaraNative's: Kotlin, Swift, and a Rust or Go API.
  [Writing a plugin](https://laranative.com/docs/plugins)
- **Your server's data**: the phone signs in to your Laravel app, deployed with MySQL or Postgres,
  and keeps tables in step with it, offline first. [Accounts](https://laranative.com/docs/accounts)
- **Web pages, when you want them**: `laranative new my-app --vue` (or `--react`) adds Inertia
  pages, which show in a WebView beside your screens.
- **Laravel Go**: the same screens, features and data, from Go.
  [LaraNative for Go](https://laranative.com/docs/go)

## Sample apps

- [Quest](examples/quest/README.md): a checkpoint quest for teams, with the camera, scanner,
  biometrics, a ticking clock and an offline outbox. Start here, and copy what you need.
- [Notebook](examples/notebook): tasks and shared notes, synced between phones through your
  server, that keep working offline.
- [Gallery](examples/gallery): every part a native screen can have.
- [Notes](examples/notes/README.md): the smallest app with web pages.
- [Hello Go](examples/hello-go/README.md): a Laravel Go app.

## Working on LaraNative

[How LaraNative works](docs/development.md), [contributing](CONTRIBUTING.md), and
[reporting a security problem](SECURITY.md).

LaraNative is in beta and independent of Laravel. “Laravel” is a trademark of Laravel Holdings Inc.
