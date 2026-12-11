# Contributing to LaraNative

Thank you for helping. Bug reports, fixes, docs and new native features are all welcome. For
anything bigger than a fix, open an issue first, so we can agree on the shape before you build it.

## What you need

- **Rust**, the version in `rust-toolchain.toml` (rustup installs it for you).
- **Android Studio**, for its Android SDK and Java. `laranative doctor` checks the rest.
- **Node.js**, for the examples' web pages and the dev console.
- **Go 1.27**, for LaraNative for Go (`go/`) and the `hello-go` example.
- **A Mac with Xcode**, for iOS. Without one, CI builds the bridge's and every plugin's Swift on
  pushes to `main` and manual runs.

`docs/development.md` explains how the repository is laid out and how the pieces fit together.

## Before you open a pull request

```sh
scripts/check --fix
```

It formats everything, then runs Clippy, every Rust and Go test, the conformance suite, both
example frontends, and the Kotlin of the bridge and every plugin. It has to pass, and CI runs it
again along with the Android builds (including every plugin's Kotlin) on every pull request; the
starter kit, macOS/iOS (including every plugin's Swift), and Windows builds run on pushes to `main`
and manual runs.

A few rules keep the project working the same everywhere:

- **Rust and Go stay equal.** A screen component, native function or API added to one is added to
  the other, in the same pull request if you can.
- **Android and iOS stay equal.** A native feature has Kotlin and Swift, or says in the catalog
  (`crates/laranative-catalog`) which phone it's missing on.
- **The screen JSON is a contract.** Builders and templates, in Rust and Go, all produce it, and
  the files in `conformance/` hold them to it. When you change it on purpose, update them with
  `LARANATIVE_BLESS=1 cargo test -p laranative --test conformance`, and commit the result.
- **Plugins stay optional, and drop in and out.** Anything that needs an SDK, a permission or a key
  is a plugin, in `plugins/<name>`, built as anyone else's is ("Writing a plugin" in
  `docs/development.md`): a crate, `laranative-plugin-<name>`, with its manifest
  (`laranative-plugin.toml`), an Android library and a Swift package, which register its functions
  through `NativePlugin` into the one registry. The bridge names no plugin: an app adds one with
  `laranative plugin add`, and an app without it carries none of its code. Its entry in
  `crates/laranative-catalog` says what its manifest says, which the catalog's tests check.
- **Every call goes through the registry, and each name has one owner.** A function every app has
  is registered in the bridge's Kotlin (`Plugins.kt`) and Swift (`Functions.swift`) under the same
  name, as the catalog lists it, and answers when it's done, even when it waits for a system
  screen: no command of the bridge's own runs a public function. A plugin's functions, events and
  components are in its manifest, and can't be LaraNative's or another plugin's: the installer
  refuses them, and the registries keep the first owner, the same way on both phones.
- **Docs come with the change.** The guide in `docs/guide`, which laranative.com/docs shows, covers
  each feature: what to write, and what the phone does with it. `docs/development.md` covers how
  LaraNative works inside.

## Commits

Write commit messages as a plain sentence about what's there now, as the log does:
`Sheets keep their own stack, on Android and iOS`. One change per pull request makes it easier to
review.

## Security

Please don't open an issue for a security problem. `SECURITY.md` says how to report it privately.

## Licence

LaraNative is MIT licensed. By contributing, you agree your work is released under the same
licence.
