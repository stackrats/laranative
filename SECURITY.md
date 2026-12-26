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

- **Only pair with a server you started.** During a preview the project runs on your computer.
  It receives taps, logs and results from the phone, including files and location when allowed.
  Check the address before approving a connection. Treat the entire Connect link and its QR code
  as credentials. Anyone with the code can open the preview.
- **Wi-Fi and USB previews use TLS 1.3.** Starting with CLI 0.2.0 and LaraNative Dev 0.1.3,
  the phone verifies the project's public key from the pairing link before sending the token.
  The app refuses old codes and a server that can't prove it holds the matching private key.
  The localhost console and the phone's local relay use HTTP on their respective devices.
  If you offer an APK, the separate **Get the app** download uses HTTP on your network.
  Use Google Play or a build you trust. Keep sensitive files out of your app's `public` folder.
- **Vite only listens on this computer.** `laranative dev` starts it on `127.0.0.1` and passes its
  modules and hot reload on, behind the same token, so the network can't read your project's files
  through it. A Vite you started yourself with `--host` serves every file in the project to the
  network: `laranative dev` won't use one.
- **The project identity is private.** The CLI normally stores the token and private key together
  in `~/.laranative/dev/<project name>-<hash of its path>/preview-tls.key`. The same directory
  contains the QR code and cookies. Keep it out of shared folders and source control. To revoke
  leaked codes, stop the server, remove that project's `preview-tls.key`, restart and pair again.
- **The dev console's pages are its own.** Each time `laranative dev` starts, it unpacks them into
  a new folder in the system's temporary directory, with a random name and readable by you only,
  and removes it when it stops. Another account on the computer can't put scripts there for the
  console to run.
- **LaraNative Dev asks before it connects.** A link or QR code for a dev server you haven't
  connected to before shows the server's address and asks; one that isn't on your local network
  gets a stronger warning. Approval covers the server's origin, token and public key. Changing
  any of them requires fresh approval. Each dev server's secure storage is its own, so one app's account
  tokens can't be read by another dev server. Each call keeps the connection it came on: when that
  connection ends, its calls still running stop, and their answers go nowhere, not to a dev server
  connected since. It only sends the laptop files that its native code made (photos, recordings,
  picked files), and keeps files the dev server sends in its cache. Files go either way up to
  512 MB each, a few at a time, and within two minutes; a file that doesn't make it is removed. An
  address the laptop gives the phone for one of the app's files works once, for ten minutes.
- **Updates over the air are signed.** An app that has them on (`laranative updates`) takes web files
  and views only from the address it was built with, over HTTPS, signed with your Ed25519 key, for
  its own app ID and build, and newer than the last. It checks each file's SHA-256 before it installs
  any, and writes to `public/` and `resources/views/` alone. The key is in
  `~/.laranative/keys/<app id>/updates.key`, readable by you only: whoever has it, and can write to
  your web server, can change your app's pages, so keep it as you keep your upload key.
- **Phones sign in with device tokens.** The server keeps only each token's SHA-256, and the phone
  keeps the token in its Keychain or Keystore. Serve your API over HTTPS.
- **Sync is scoped to the signed-in user.** `tables` only reads and writes the columns your server
  lists, and only the rows that belong to the user. Choose those columns with care.
