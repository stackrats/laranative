# Security

## Reporting a problem

Please report security problems privately, not in an issue: on GitHub, open the repository's
**Security** tab and choose **Report a vulnerability**. Only the maintainers see it.

Say what you found, how to reproduce it, and what it lets someone do. We'll answer within a week,
keep you posted while we fix it, and credit you in the release notes if you'd like.

## Supported versions

LaraNative is at 0.x. Fixes go into the latest release only.

## What's in scope

- The crates, the Go module and the `laranative` command.
- The native bridge's Kotlin and Swift, and LaraNative's own plugins in `plugins/`.
- LaraNative Dev, the app for previewing on your phone.
- Server-side helpers that run in your app's backend: `laranative::account`, `laranative::tables`
  and their Go equivalents.

## Worth knowing

- **Installing a plugin trusts it.** A plugin's build script (`build.rs`) runs on your computer as
  the app builds, with your account's access, and its Kotlin and Swift run inside your app, with
  everything the app may do: its permissions, its storage, its secure storage, its signed-in user.
  `laranative plugin add` checks that a plugin's manifest holds together and that it claims no
  function, event or part of native screens that's LaraNative's or another plugin's, but it
  doesn't vet what the plugin's code does. Add a plugin as you'd add any dependency: from people
  you trust, at a version you've looked at, and from crates.io rather than a Git branch that can
  change under you. Problems in someone else's plugin are theirs to fix; LaraNative's own, in
  `plugins/`, are in scope.

- **`laranative dev` is for development.** Its dev server listens on your computer's address on
  the local network, so your phone can reach it, and on `localhost`. It shows your app, and Vite's
  frontend modules, only to this computer at `http://localhost:<port>` and to phones that have its
  token, which the console's QR code carries. Anyone else on the network gets a refusal, LaraNative
  Dev's APK, the files in your app's `public` folder (anyone can have those from your server too),
  and whether the app is building, without the compiler's output. Anyone who scans
  that code can open your app as your phone's signed-in user, so don't share it, and don't run
  the dev server on a network you don't trust.
- **Vite only listens on this computer.** `laranative dev` starts it on `127.0.0.1` and passes its
  modules and hot reload on, behind the same token, so the network can't read your project's files
  through it. A Vite you started yourself with `--host` serves every file in the project to the
  network: `laranative dev` won't use one.
- **The token lives outside your project**, in
  `~/.laranative/dev/<project name>-<hash of its path>/`, with the connect code and the phone's
  cookies, readable by you only. Delete that folder for a new token. Older versions kept these in
  the project's `storage/laranative`: `laranative dev` moves them out the first time it runs.
- **The dev console's pages are its own.** Each time `laranative dev` starts, it unpacks them into
  a new folder in the system's temporary directory, with a random name and readable by you only,
  and removes it when it stops. Another account on the computer can't put scripts there for the
  console to run.
- **LaraNative Dev asks before it connects.** A link or QR code for a dev server you haven't
  connected to before shows the server's address and asks; one that isn't on your local network
  gets a stronger warning. It remembers the servers you said yes to, by address and token, so
  reconnecting asks nothing. Each dev server's secure storage is its own, so one app's account
  tokens can't be read by another dev server. Each call keeps the connection it came on: when that
  connection ends, its calls still running stop, and their answers go nowhere, not to a dev server
  connected since. It only sends the laptop files that its native code made (photos, recordings,
  picked files), and keeps files the dev server sends in its cache. Files go either way up to
  512 MB each, a few at a time, and within two minutes; a file that doesn't make it is removed. An
  address the laptop gives the phone for one of the app's files works once, for ten minutes.
- **Phones sign in with device tokens.** The server keeps only each token's SHA-256, and the phone
  keeps the token in its Keychain or Keystore. Serve your API over HTTPS.
- **Sync is scoped to the signed-in user.** `tables` only reads and writes the columns your server
  lists, and only the rows that belong to the user. Choose those columns with care.
