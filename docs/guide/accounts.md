# Accounts

The phone keeps its own data, and your server, the same Laravel app deployed with MySQL or Postgres, is where data is shared. This page covers signing a phone in to your server, for a token of its own, and the server's side of it.

## How it works

1. The phone signs in to your server's route with an email and a password.
2. The server checks them, and issues a token for that phone.
3. The phone keeps the token in its Keychain or Keystore, and sends it with its requests to the server's API, as `Authorization: Bearer`.
4. The server's guard finds whose token it is.

The phone never connects to the server's database. The server keeps only each token's SHA-256, with the device's name and when it was last used, in a table called `laranative_tokens`.

## On the server

### Signing in

`laranative::account::sign_in` posts to `/api/laranative/tokens`, with `email`, `password` and `device`, the phone's name. Answer it in the app's API routes:

```rust title="src/http/handlers/account.rs"
use laravel::prelude::*;
use serde_json::json;

use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct SignIn {
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required, max_length(1024))]
    password: String,
    #[validate(max_length(120))]
    device: Option<String>,
}

pub async fn sign_in(Valid(form): Valid<SignIn>) -> laravel::Result<Response> {
    let user = User::query().filter(User::email.eq(form.email.trim())).first().await?;
    let device = form.device.unwrap_or_default();
    match laranative::account::issue_token(user.as_ref(), &form.password, &device).await? {
        Some(token) => Ok(Json(json!({ "token": token, "name": user.map(|user| user.name) })).into_response()),
        None => Err(laravel::abort_with(401, "The email or password is wrong.")),
    }
}

pub async fn sign_out(request: Request) -> laravel::Result<Response> {
    laranative::account::revoke_token(&request).await?;
    Ok(Json(json!({})).into_response())
}
```

`issue_token` checks the password, and returns a new token: 40 random letters and digits. It's `None` when the password's wrong, or there's no such user, and a wrong email takes as long to refuse as a wrong password, so it doesn't say which emails are users'. The `name` in the answer is who the phone says is signed in.

### The guard

A guard finds who a token is for, on the routes behind it:

```rust title="src/http/handlers/account.rs"
use laravel::auth::RequestGuard;

#[laravel::container::singleton]
pub struct DeviceTokens;

impl RequestGuard for DeviceTokens {
    type User = User;

    async fn user(&self, request: &Request) -> laravel::Result<Option<User>> {
        let Some(id) = laranative::account::token_user(request).await? else {
            return Ok(None);
        };
        match id.parse::<u64>() {
            Ok(id) => User::find(id).await,
            Err(_) => Ok(None),
        }
    }
}
```

### The routes

```rust title="src/routes/api.rs"
use laravel::auth::Authenticate;
use laravel::http::middleware::Throttle;

pub fn routes(route: &mut Router) {
    route.post("/laranative/tokens", account::sign_in).middleware(Throttle::per_minute(10));
    route.delete("/laranative/tokens", account::sign_out);
    route.middleware(Authenticate::via::<account::DeviceTokens>()).group(|route| {
        route.post("/sync/tasks", account::sync_tasks);
    });
}
```

The API's routes are under `/api`, so these are `/api/laranative/tokens` and `/api/sync/tasks`.

### The table

The tokens' table is made the first time it's needed, which suits SQLite and Postgres. MySQL can't make a table in the middle of a request's transaction, so make it with a migration:

```rust title="database/migrations/2026_12_09_000001_create_laranative_tables.rs"
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    laranative::account::migrate(tx).await?; // devices' tokens, on the server
    laranative::tables::migrate(tx).await    // where each synced table's up to, on the phone
}
```

### Signing a user out everywhere

`laranative::account::revoke_all(user.id)` forgets every token of a user's, signing out all their phones, as after their password changes. With [push](notifications.md#sending-from-your-server), revoking a token also forgets the push token that phone shared under it, so a phone that's signed out gets no more of that user's notifications.

## On the phone

```rust
let account = laranative::account::sign_in("https://notebook.example.com", &email, &password).await?;
```

`sign_in` asks the server for a token, and keeps it, with the server's address and the name it said, in the phone's Keychain or Keystore. When the server says no, the error is the server's message, such as "The email or password is wrong."

A server on the internet is asked over HTTPS: `sign_in` refuses an `http://` address unless it's this computer, the local network, an emulator's host (`10.0.2.2`) or a `.test` or `.local` name, as while developing.

| Function | What it does |
| --- | --- |
| `account::sign_in(server, email, password)` | Signs in, and keeps the account |
| `account::current()` | The account the phone's signed in to, if it is |
| `account::sign_out()` | Signs out: see below |
| `account.remote("/api/sync/tasks")` | The server's route, asked with this phone's token: for [syncing tables](tables.md) |
| `account.url("/api/me")` | The server's address for a path |
| `account.token()` | The token, for a request of your own, as `Authorization: Bearer` |

### Signing out, and signing in as someone else

A phone's synced tables belong to the account that keeps them. Signing out:

1. tries one last sync of each [kept table](tables.md#on-the-phone) with edits waiting;
2. asks the server to forget the phone's token, and the push token it shared with it;
3. stops push on the phone;
4. forgets the account, and every kept table's rows and sync state.

Signing in as someone else, or to another server, does the same to the account before. So nothing of one person's reaches the next, on a phone two people share. Edits that still can't go, offline, are dropped with the rest: `tables::is_waiting` says whether there are any, if you'd rather warn first.

Signing out forgets the token on the phone even when the server can't be reached: it's no use to anyone without the phone.

A sign-in screen is a form like any other. Notebook's opens in a sheet from its Tasks screen:

```rust title="src/http/handlers/tasks.rs"
pub async fn sign_in(session: Session, Valid(form): Valid<SignIn>) -> laravel::Result<Redirect> {
    match account::sign_in(&form.server, &form.email, &form.password).await {
        Ok(account) => {
            // The tasks keep in step with the server from now on, by themselves...
            tables::keep("tasks", "/api/sync/tasks").await?;
            tables::changed("tasks");
            session.flash("status", format!("Signed in as {}", account.name));
            Ok(Redirect::to("/tasks"))
        }
        Err(error) => {
            session.flash("status", error.to_string());
            Ok(Redirect::to("/account"))
        }
    }
}
```

Outside a native app there's no secure storage, so `sign_in`, `current` and `sign_out` fail there.

## In Laravel Go

`laranative.com/go/account` has the same: `SignIn`, `Current`, `SignOut`, `IssueToken`, `TokenUser`, `RevokeToken`, `RevokeAll` and `Migrate`. A guard is Laravel Go's `auth.Via`:

```go title="handlers/account/account.go"
var DeviceTokens = auth.Via(func(r *web.Request) (*models.User, error) {
	id, ok, err := account.TokenUser(r)
	if err != nil || !ok {
		return nil, err
	}
	users, err := db.Table("users").Where("id", "=", id).Get[models.User](r.Context())
	if err != nil || len(users) == 0 {
		return nil, err
	}
	return &users[0], nil
})
```

Signing out, on the server, forgets the phone's push token with its device token: Go's `account` can't reach `push` for you, so the route calls both.

```go title="handlers/account/account.go"
func SignOut(r *web.Request) *web.Response {
	if err := account.RevokeToken(r); err != nil {
		return web.Fail(err)
	}
	if err := push.ForgetTokensFrom(r); err != nil {
		return web.Fail(err)
	}
	return web.JSON(map[string]any{})
}
```

Hello Go, in LaraNative's `examples/`, has the routes and their tests.
