# Updates over the air

An app can take new web pages and views from your web server, without a new build from the stores. A fix to a Vue page reaches the phones that have the app the next time each one starts. This page covers what an update can change, setting it up, publishing one, and what happens when one doesn't work.

## What an update changes

| | An update can change it | It needs a build from the stores |
| --- | --- | --- |
| **The frontend**: Vue or React pages, their CSS and images | ✓ | |
| **`public/`**: everything in it | ✓ | |
| **`resources/views/`**: native screens written as [templates](templates.md), and the page Inertia starts from | ✓ | In Laravel Go, which builds them into the app |
| **`lang/`**: your [translations](languages.md) | ✓, for releases built with LaraNative 0.4 or later | In Laravel Go, which builds them into the app |
| **Your app's code**: routes, handlers, models, migrations, and screens written as builders | | ✓ |
| **Native features**: plugins, permissions, the icon, the app's settings | | ✓ |

An update's pages use the routes that are already on the phone. So each update is for one release, by its build number, and `laranative` checks your app's code is still what that release was built from before it publishes one.

## Turn them on

Choose a folder on your web server for them, and say where it is:

```sh
laranative updates on https://example.com/updates
```

This does three things:

- It makes the key that signs your updates, in `~/.laranative/keys/<app id>/updates.key`. **Back it up**, and keep it out of Git. Phones only take updates it signed, so losing it means a new build from the stores before you can publish again.
- It writes `native/updates.json`, with the address, the public half of the key, and the releases you build from now on. Keep it in Git.
- It turns on the runtime's `updates` feature, in `native/Cargo.toml`. An app without it has none of this code in it.

Then build a release and send it to the stores, as you always do. Phones look for updates once they have a release built with them on:

```sh
laranative version patch
laranative build android      # and laranative build ios
```

Each release build writes itself down in `native/updates.json`. Commit that with the release.

## Publish one

From the code you released, with your changes to the frontend, views or translations:

```sh
laranative updates publish
```

It builds the frontend, and writes the update to `native/updates`:

```text
native/updates/1002003.json          the newest update for build 1002003, signed
native/updates/files/<sha256>.js     each file, named by what's in it
```

Copy what's in that folder to your web server, over what's there. For example:

```sh
rsync -a --exclude .gitignore native/updates/ you@example.com:/var/www/example.com/updates/
```

| Option | What it does |
| --- | --- |
| `--build <number>` | Publishes for that release, rather than the newest one |
| `--to <folder>` | Writes the update to another folder |
| `--force` | Publishes even though your app's code isn't what the release was built from. Use it when you know the pages suit both |

`laranative updates` shows where they go, the key, and the releases you can publish for.

### When your code has moved on

Once you've changed a route or a model, `laranative updates publish` stops, as the phones don't have that code. To fix a page in the release people have, go back to that release's commit in Git, make the fix there, and publish from it. What's new waits for your next release.

## The web server

Updates are files, so any web server or bucket will do. It has to be HTTPS.

- **Let `<build>.json` be cached briefly**, or not at all: `Cache-Control: no-cache`. It's what says there's a new update.
- **Everything in `files/` can be cached for good.** A file's name changes with what's in it.
- **They're public**, as what's in the app is. Keep secrets out of `public/`, your views, and any `VITE_` variable.

A website that's the same Laravel app can serve them too: copy them to `public/updates` on the server, not in your project, where each release would carry them.

## On the phone

The app looks for an update five seconds after it starts, and each hour while it's open. It downloads the files it doesn't have, in the background, and **has the update the next time it starts**. Someone in the middle of something isn't interrupted.

Their data isn't touched: the database, uploads, sign-in and settings stay as they are.

`NATIVE_UPDATE` is the update the app's running, in short. It isn't set when the app's running the files it was built with. It's one of the app's settings, as those in `.env` are, so a config section reads it. Show it beside the version, for support:

```rust
use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Running {
    #[env("NATIVE_UPDATE")]
    pub update: Option<String>,
}

let update = laravel::config().section::<Running>().update.clone().unwrap_or_default();
```

A new build from the stores leaves every update behind, and starts with its own files.

## When an update doesn't work

A new update is on trial until the app shows something with it: a page that's drawn, or a native screen. If it doesn't, the phone goes back by itself, the next time the app starts, to what it had before:

- a page's script fails, and the page stays blank;
- a view or a screen's template can't be rendered, and Laravel answers with an error;
- the app closes twice before showing anything.

The phone doesn't try that update again. Publish a fixed one, and it takes that.

A page that's drawn, and is wrong some other way, counts as working. To take phones back to the files their release was built with:

```sh
laranative updates revert
```

Copy `native/updates` to the web server again afterwards, as you do to publish.

## Keeping them safe

- **Only your key can sign an update.** The app carries the public half, and checks the signature, then every file against its SHA-256, before it installs anything. Someone who breaks into the web server can't change what your app runs.
- **An update is for one app and one build**, and a phone never goes back to an older one, so an old update can't be passed off as new.
- **It only writes to the folders it replaces**, `public/`, `resources/views/` and `lang/`.

To publish from CI, keep the key as a secret there, and set `LARANATIVE_UPDATES_KEY` to the file you write it to.

## The stores' rules

Google Play and the App Store both let an app update what runs in its WebView, as long as the app stays the one they reviewed. Use updates for fixes and changes to pages you already have. Send new features, and anything a reviewer would want to see, as a new build. The rules are Google Play's [Device and Network Abuse](https://support.google.com/googleplay/android-developer/answer/9888379) policy, and section 2.5.2 of Apple's [App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/) with section 3.3.1(B) of its Developer Program License Agreement.

## Try it first

A debug build runs what's on your computer, so it takes no updates, unless you ask it to as you build it. On an Android emulator or phone, with the updates served from your computer:

```sh
laranative updates on http://127.0.0.1:8090
LARANATIVE_TRY_UPDATES=1 laranative run android

# Change a page, then publish it for the build that's running (`laranative version` says its number):
laranative updates publish --build 1002003 --force
python3 -m http.server 8090 --directory native/updates &
adb reverse tcp:8090 tcp:8090
```

`http://` works for the phone itself only, which `adb reverse` makes your computer. The iPhone simulator shares your Mac's network, so it needs no `adb`. Close and open the app twice: once for it to find the update, and once to have it. `laranative logs android` says what it found.

Turn updates on again with your real address before you build a release.

## In Laravel Go

The same commands work. A Laravel Go app builds its views and translations into its code, so an update carries `public/` alone: the frontend's pages change, and native screens don't.
