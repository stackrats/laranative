# Publishing LaraNative

Nothing is published yet. This is what publishing takes, in order, for when it's time. Each step
is public and can't be undone (a crate can be yanked, not deleted), so each is done by hand.

| What | Where | How |
| --- | --- | --- |
| The crates | crates.io | `cargo publish --workspace` |
| The `laranative` command | GitHub releases, for `cargo binstall` | A `v0.1.0` tag; the Release workflow drafts it |
| LaraNative for Go | `laranative.com/go` | A `go/v0.1.0` tag, and laranative.com deployed |
| LaraNative Dev | Google Play, the App Store | `laranative dev-app build --store`, and the Mac |

## Before the first release

- **The repository is public.** `go get`, `cargo binstall`'s downloads and the crates' links all
  need it. Check it holds nothing private first: `git grep` for keys, tokens and addresses, as
  `scripts/check` doesn't.
- **One version.** Every crate has `[workspace.package] version`, and `[workspace.dependencies]`
  repeats it for the crates' own dependencies on each other. LaraNative Dev has its own in
  `apps/dev-app/native/tauri.conf.json`. The Go module's tag is the same number.
- **Everything passes:** `scripts/check` (with `LARANATIVE_GO_DATABASE_URL` set to a disposable Postgres, for
  the Laravel Go example's tests), and CI on `main`, including the starter kit, macOS and Windows
  jobs.
- **Go starter:** generate an app with `laranative new my-app --go --starter --path .` from
  the checkout. In `my-app`, run `go test ./...` with `DATABASE_URL` set to a disposable Postgres.
- **iOS:** open Gallery with its battery-saver plugin on the simulator with
  `laranative run ios --native-only` from `examples/gallery`. Then check it on an iPhone with a
  build signed by the team.
- **From a clean clone:** `git clone` the repository afresh and run `scripts/check` there, so
  nothing the checkout has but Git doesn't (an ignored test fixture, a generated file) hides a
  failure.

## The crates

```sh
cargo publish --workspace --dry-run     # packages each crate as crates.io would see it, and builds it from that
cargo login                             # a token from crates.io, for the account that owns `laranative`
cargo publish --workspace               # in dependency order
```

Cargo works out the order. Nine crates go up: `laranative`, `laranative-runtime`,
`tauri-plugin-laranative`, `laranative-build`, `laranative-dev-protocol`, `laranative-catalog`,
`laranative-dev-console` (the dev console, which the engine serves, its built pages included),
`laranative-engine` and `laranative-cli`; and LaraNative's own plugins, a crate each from
`plugins/` (`laranative-plugin-scanner` and the rest), each carrying its manifest, Android library
and Swift package, which `laranative plugin add` adds to apps at the bridge's version. The
examples and LaraNative Dev aren't published (`publish = false`). The dry run passed on 7 December 2026.

Once they're up, `laranative install` writes the version (`laranative-runtime = "0.1"`) rather than
a path to a checkout, and `laranative new` works anywhere.

## The `laranative` command

```sh
git tag v0.1.0 && git push origin v0.1.0
```

The Release workflow (`.github/workflows/release.yml`) checks the tag is the crates' version,
builds `laranative` for Linux (x86_64, arm64), macOS (Apple silicon, Intel) and Windows, and
drafts a GitHub release with them and their SHA-256 sums. Read it over, then publish it. After
that:

```sh
cargo binstall laranative-cli     # downloads the build for this computer
cargo install laranative-cli      # or compiles it
```

Running the workflow by hand (Actions → Release → Run workflow) builds them without a release, as
a rehearsal.

## LaraNative for Go

Go finds `laranative.com/go` by asking `https://laranative.com/go?go-get=1`, which answers where
the code is: this repository's `go/` folder.

1. Deploy laranative.com ([`stackrats/laranative.com`](https://github.com/stackrats/laranative.com),
   on Laravel Forge: its README says how). It answers `/go`, and every path below it (`/go/phone`,
   `/go/suite`...), with or without `?go-get=1`, with the module's `go-import`.
2. Tag the module. Its tags are prefixed with its folder:

   ```sh
   git tag go/v0.1.0 && git push origin go/v0.1.0
   ```
3. Check: `GOPROXY=direct go list -m laranative.com/go@v0.1.0`. The Go module proxy and
   pkg.go.dev pick it up the first time it's fetched.

`laranative install` adds `require laranative.com/go v0.1.0` to a Laravel Go app's `go.mod`, the
crates' version, so the tag has to exist before the crates are used for Go apps.

## LaraNative Dev

### Google Play

1. A Play Console account, and an app with the package `com.laranative.dev`.
2. An upload key. `laranative dev-app signing` creates one in `~/.laranative/keys/com.laranative.dev`.
   To use a key kept elsewhere, set `LARANATIVE_UPLOAD_KEY` to its `keystore.properties`
   (`storeFile`, `keyAlias`, `password`). Back the key up: losing it means asking Google to reset
   it.
3. A higher version for each upload: `version` in `apps/dev-app/native/tauri.conf.json`, which Android's
   `versionCode` comes from.
4. Build it:

   ```sh
   laranative dev-app build --store
   ```

   The app bundle is in `apps/dev-app/native/gen/android/app/build/outputs/bundle/`. Without
   `--store`, `dev-app build` still makes the debug-signed APK `laranative dev` offers phones.
5. Upload it to internal testing first. The Play Console asks about:
   - **Data safety and permissions.** LaraNative Dev asks for what any app it runs might use:
     camera, microphone, location, notifications, biometrics, exact alarms (local notifications at
     a time), and nearby devices (Android's local network permission, to reach the dev server). It
     sends nothing anywhere but the dev server the developer scans, on their own network.
   - **A privacy policy URL**: `https://laranative.com/privacy`.
   - **What it's for.** It's a developer tool: it runs the app a developer serves from their own
     computer with `laranative dev`, over plain HTTP on their network (cleartext traffic is
     allowed for that).

### Its links: laranative.com/connect

The dev console's QR code is `https://laranative.com/connect#url=…&token=…`. A phone's camera
opens LaraNative Dev with it once laranative.com says the app may (until then, laranative.com's
page opens, with a button that opens the app):

- **Android**: once the app is on Play, copy the **app signing key**'s SHA-256 (Play Console →
  Test and release → App integrity) into laranative.com's `LARANATIVE_ANDROID_CERT_SHA256`, with
  `LARANATIVE_ANDROID_PACKAGE=com.laranative.dev`. Android checks it when the app is installed:
  `adb shell pm get-app-links com.laranative.dev` says whether it did.
- **iOS**: the App ID `com.laranative.dev` needs the **Associated Domains** capability (the app
  asks for `applinks:laranative.com`), and laranative.com needs `LARANATIVE_IOS_APP_ID` (the team
  ID, then `.com.laranative.dev`). `LARANATIVE_IOS_PATHS=/connect,/connect/*` keeps the rest of the
  site in the browser.

### The App Store (TestFlight)

On a Mac with Xcode, or through BuildBridge:

1. An Apple Developer account, and an App ID `com.laranative.dev`.
2. In `apps/dev-app/native`: `cargo tauri ios init`, then set the team and signing in Xcode (or
   `bundle.iOS.developmentTeam` in `tauri.conf.json`).
3. `cargo tauri ios build --export-method app-store-connect`, and upload the `.ipa` with Transporter.
4. App Review reads the usage descriptions in `Info.ios.plist`, local network included: they say
   what each is for.
