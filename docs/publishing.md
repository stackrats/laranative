# Publishing LaraNative

Publish each distribution by hand.

| What | Where | How |
| --- | --- | --- |
| The crates | crates.io | Publish the workspace, then `laranative-cli` |
| The `laranative` command | GitHub releases, for `cargo binstall` | Push `v<version>` to draft the release |
| LaraNative for Go | `laranative.com/go` | Deploy laranative.com and tag `go/v<version>` |
| LaraNative Dev | Google Play, the App Store | `laranative dev-app build --store`, and the Mac |

## Before a release

- **The repository is public.** `go get`, `cargo binstall`'s downloads and the crates' links all
  need it. Check it holds nothing private first: `git grep` for keys, tokens and addresses, as
  `scripts/check` doesn't.
- **One version.** Every crate has `[workspace.package] version`, and `[workspace.dependencies]`
  repeats it for the crates' own dependencies on each other. LaraNative Dev has its own in
  `apps/dev-app/native/tauri.conf.json`. The Go module's tag uses the workspace version.
- **Everything passes:** `scripts/check` (with `LARANATIVE_GO_DATABASE_URL` set to a disposable Postgres, for
  the Laravel Go example's tests), and CI on `main`, including the starter kit, macOS and Windows
  jobs.
- **Go starter:** generate an app with `laranative new my-app --go --starter --path .` from
  the checkout. In `my-app`, run `go test ./...` with `DATABASE_URL` set to a disposable Postgres.
- **The phones:** start CI by hand (`gh workflow run ci.yml --ref main`), which adds updates over the air
  and Gallery's walk-throughs on an iPhone simulator to what a push to `main` runs. Then check Gallery
  on an iPhone with a build signed by the team.
- **From a clean clone:** `git clone` the repository afresh and run `scripts/check` there, so
  nothing the checkout has but Git doesn't (an ignored test fixture, a generated file) hides a
  failure.

## Matching the CLI, phone and website

For CLI 0.4.2, the Go tag is `go/v0.4.2` and the companion is LaraNative Dev 0.1.5 or later.
Use the same tested commit for the CLI and Go tags. The commands below use the workspace
version from the checkout. Run them from the repository root in the same shell.

```sh
version=$(cargo run --locked -q -p laranative-cli -- --version | awk '{print $2}')
echo "$version"
```

1. Update the compatibility and upgrade instructions in `docs/guide`, including what to do if
   Google Play still offers the previous build. In the website checkout, run `scripts/docs` to
   copy the guide, then `pnpm run build` and `cargo test --locked` before deploying.
2. Verify a fresh Connect link opens the app directly and through the website fallback.
   Check the address, server key and optional starting route survive the handoff. Keep the
   link and QR code private.
3. Publish the matching Go module and supporting crates before making the CLI available.
   Verify a fresh download, then pair the new Android build over Wi-Fi and USB. Check that
   an old code or an incorrect server key fails before submitting the phone update.

## The crates

```sh
cargo publish --workspace --locked --dry-run
cargo login
cargo publish --workspace --locked --exclude laranative-cli
cargo publish --locked -p laranative-cli
```

Cargo works out the dependency order. Publish the CLI after the other crates so new apps can fetch
the runtime and plugins right away. If crates.io rate-limits the publish, wait until the time in the
response and add an `--exclude` for each crate already published at the release version.

Nine crates go up: `laranative`, `laranative-runtime`,
`tauri-plugin-laranative`, `laranative-build`, `laranative-dev-protocol`, `laranative-catalog`,
`laranative-dev-console` (the dev console, which the engine serves, its built pages included),
`laranative-engine` and `laranative-cli`; and LaraNative's own plugins, a crate each from
`plugins/` (`laranative-plugin-scanner` and the rest), each carrying its manifest, Android library
and Swift package, which `laranative plugin add` adds to apps at the bridge's version. The
examples and LaraNative Dev have `publish = false`.

Once they're up, `laranative install` writes the version (`laranative-runtime = "0.4"`) rather than
a path to a checkout, and `laranative new` works anywhere.

## The `laranative` command

```sh
git tag "v${version:?}" && git push origin "v$version"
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
   git tag "go/v${version:?}" && git push origin "go/v$version"
   ```
3. Check: `GOPROXY=direct go list -m "laranative.com/go@v$version"`. The Go module proxy and
   pkg.go.dev pick it up the first time it's fetched.

`laranative install` adds `require laranative.com/go v0.4.2` to a Laravel Go app's `go.mod`, the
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
5. Upload it to internal testing first. Before submitting for review, compare the bundle and
   [privacy policy](https://laranative.com/privacy) with the app's Data safety form in Play Console.
   - **Location.** Developers run `laranative dev` on their own computers. With permission, the
     phone sends coordinates to that computer. Google Play counts this as off-device collection
     even though Stackrats receives no copy. Declare both approximate and precise location as
     optional for app functionality while the geolocation plugin supports both.
   - **Other transfers.** Review the native calls, file uploads, device events and console logs
     that reach the development server. Include data collected by SDKs, such as
     [ML Kit's scanner diagnostics](https://developers.google.com/ml-kit/android-data-disclosure).
     Check [Google's rules for collection and sharing](https://support.google.com/googleplay/android-developer/answer/10787469)
     separately. A preview can retain results and uploads on the developer's computer.
   - **Transport.** Starting with LaraNative Dev 0.1.3 and CLI 0.2.0, the phone verifies the
     project key and connects to the developer's computer over TLS 1.3 on Wi-Fi and USB.
     Earlier builds can use plain HTTP and WebSockets. Check all active versions, third-party
     services and SDKs before making a blanket encryption claim in Play Console.

### Its links: laranative.com/connect

The console's Connect code uses `https://laranative.com/connect#url=…&token=…&key=…` with an
optional `entry`. If the browser opens the link, the website's **Open LaraNative Dev** button
must preserve all these fields in the app link. Keep them in the fragment of the web URL.

- **Android** App Links use the SHA-256 fingerprint of Play's **app signing key certificate**.
  In Play Console, open Test and release → App integrity and copy that fingerprint into
  laranative.com's `LARANATIVE_ANDROID_CERT_SHA256`. The separate upload key signs bundles
  before upload. Set `LARANATIVE_ANDROID_PACKAGE=com.laranative.dev`. Check the installed Play build with
  `adb shell pm get-app-links com.laranative.dev`.
- **iOS**: the App ID `com.laranative.dev` needs the **Associated Domains** capability (the app
  asks for `applinks:laranative.com`), and laranative.com needs `LARANATIVE_IOS_APP_ID` (the team
  ID, then `.com.laranative.dev`). `LARANATIVE_IOS_PATHS=/connect,/connect/*` keeps the rest of the
  site in the browser.

### The App Store (TestFlight)

On a Mac with Xcode:

1. An Apple Developer account, and an App ID `com.laranative.dev`.
2. In `apps/dev-app/native`, set the team, as `APPLE_DEVELOPMENT_TEAM` (or
   `bundle.iOS.developmentTeam` in `tauri.conf.json`). The Xcode project is in `gen/apple`.
3. `cargo tauri ios build --export-method app-store-connect`, and upload the `.ipa` with Transporter.
4. App Review reads the usage descriptions in `Info.ios.plist`, local network included: they say
   what each is for.
5. App Store Connect asks about **encryption** for each build. The app has Rust's TLS library in it
   (rustls, with AWS-LC), and uses it to talk to the developer's computer, so the honest answer is
   standard algorithms, in addition to Apple's own. Apple then wants a French encryption declaration
   if the app is sold in France, and nothing more
   ([Apple's table](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption)).
6. The app does nothing without a computer running `laranative dev`, so the **notes for App Review**
   need a way to try it: a project served somewhere the reviewer can reach, with its Connect code, or
   a video of the app at work on an iPhone. Screenshots for an iPad are needed too, as it runs on one.
