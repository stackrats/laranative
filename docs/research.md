# Research notes (3 December 2026)

Laravel Rust 0.1.x beta was released on 1 December 2026. These notes record what we checked
before building LaraNative (then called native-rust), so the decisions can be revisited.

## Laravel Rust: what matters for mobile

Sources: `laravel/rust` (app skeleton), `laravel/rust-framework` (framework, commit `a748eb4`, 2 Dec 2026),
both MIT, and the docs at https://laravel.com/rust/docs (0.x).

| Question | Answer | Where |
| --- | --- | --- |
| Can the app run without binding a port? | Yes. `Application::into_router()` returns the whole app, with the kernel, global middleware and routes, as an `axum::Router`. Call `boot()` first, then dispatch with `tower::ServiceExt::oneshot`. | `src/foundation/mod.rs`, `src/foundation/kernel.rs` |
| Connection info | The server serves with `into_make_service_with_connect_info::<SocketAddr>()`, so the bridge inserts a `ConnectInfo<SocketAddr>` extension itself. | `src/foundation/console.rs` |
| Where are files read from at runtime? | `APP_BASE_PATH`: `public/` (built assets and the Vite manifest), `resources/views/` (MiniJinja templates, including the Inertia root view), `storage/`. Migrations are compiled into the binary. | docs `deployment.md`, `views.md` |
| Configuration without a `.env` | `ApplicationBuilder::replace_env(Env::from_iter(..))` reads only the variables given. Nothing is read from the working directory. | `src/foundation/mod.rs` |
| Running migrations in-process | `laravel::testing::MakesConsoleRequests::command("migrate --force")` runs any console command in-process and returns its exit code and output. The `Migrator` type is crate-private. | `src/testing/console.rs` |
| Database | `database-sqlite` feature, `DATABASE_URL=sqlite://<path>?mode=rwc`. Session, cache and queue all have database drivers. | docs `database.md` |
| CSRF | `PreventRequestForgery` accepts `Sec-Fetch-Site: same-origin`, then falls back to the `_token` field, `X-CSRF-TOKEN`, or `X-XSRF-TOKEN`. | `crates/http/src/session/forgery.rs` |
| Trusted hosts | `TrustHosts` trusts the `APP_URL` host and its subdomains, and is skipped in `local` and `testing`. | `crates/http/src/http/middleware/hosts.rs` |
| Native code in the dependency tree | `ring` (rustls), bundled SQLite (`libsqlite3-sys`), optionally `mimalloc`. All build with the NDK's clang. No `aws-lc`, no `cmake`, no OpenSSL. | framework `Cargo.toml` |
| Background work | `serve` starts ticks (`task::ticks::start`), which `into_router` does not. Queue workers are a separate `queue:work` process, so the phone uses `QUEUE_CONNECTION=sync` for now. | `src/foundation/console.rs` |
| Toolchain | Rust 1.99 or later. | docs `installation.md` |
