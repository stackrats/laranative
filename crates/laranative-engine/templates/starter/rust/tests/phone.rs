//! Signing in on the phone, as the Account tab does, on a phone of the test's own: the phone keeps
//! its token in secure storage, and its tasks go to the server (here, faked) behind it. Signing
//! out forgets them, so nothing of one person's reaches whoever signs in next.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use laranative::tables;
use laranative::testing::AssertScreen;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// A phone, as far as signing in needs one: its secure storage, and the calls it heard.
#[derive(Clone, Default)]
struct Phone {
    secure_storage: Arc<Mutex<HashMap<String, String>>>,
    heard: Arc<Mutex<Vec<String>>>,
}

impl laranative::Bridge for Phone {
    fn call(&self, function: &str, parameters: Value) -> laranative::Call {
        self.heard.lock().unwrap().push(function.to_owned());
        let key = parameters["key"].as_str().unwrap_or_default().to_owned();
        let mut storage = self.secure_storage.lock().unwrap();
        let answer = match function {
            "SecureStorage.Set" => {
                storage.insert(key, parameters["value"].as_str().unwrap_or_default().to_owned());
                Ok(json!({}))
            }
            "SecureStorage.Get" => Ok(json!({ "value": storage.get(&key) })),
            "SecureStorage.Delete" => {
                storage.remove(&key);
                Ok(json!({}))
            }
            "View.Event" => Ok(json!({})),
            // No push, no device info: this phone has nothing else.
            _ => Err(laranative::Error::Native {
                function: function.to_owned(),
                code: "UNAVAILABLE".to_owned(),
                message: "not on this phone".to_owned(),
            }),
        };
        Box::pin(async move { answer })
    }
}

/// The server, faked: a token for each person, and the tasks each token sent. It can be out of
/// reach.
#[derive(Clone, Default)]
struct Server {
    away: Arc<Mutex<bool>>,
    sent: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Server {
    fn reachable(&self, reachable: bool) {
        *self.away.lock().unwrap() = !reachable;
    }

    /// The titles `token` sent.
    fn titles_from(&self, token: &str) -> Vec<String> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(from, _)| from == token)
            .flat_map(|(_, rows)| rows.as_array().cloned().unwrap_or_default())
            .filter_map(|row| row["title"].as_str().map(str::to_owned))
            .collect()
    }

    fn answers(&self) -> client::HttpFake {
        let (tokens, tasks) = (self.clone(), self.clone());
        client::fake()
            .with(
                "server.test/api/laranative/tokens",
                move |request: &client::Request| -> client::FakeHandler {
                    if *tokens.away.lock().unwrap() {
                        return client::failed_connection();
                    }
                    // Signing out; or in, as Ada or Grace...
                    if request.method() == "DELETE" {
                        return json!({}).into();
                    }
                    let body: Value = serde_json::from_slice(request.body()).unwrap();
                    let who = if body["email"] == "ada@example.com" { "Ada" } else { "Grace" };
                    json!({ "token": format!("{}-token", who.to_lowercase()), "name": who }).into()
                },
            )
            .with(
                "server.test/api/sync/tasks",
                move |request: &client::Request| -> client::FakeHandler {
                    if *tasks.away.lock().unwrap() {
                        return client::failed_connection();
                    }
                    let token = request
                        .header("authorization")
                        .unwrap_or_default()
                        .trim_start_matches("Bearer ")
                        .to_owned();
                    let body: Value = serde_json::from_slice(request.body()).unwrap();
                    tasks.sent.lock().unwrap().push((token, body["rows"].clone()));
                    json!({ "cursor": 1, "rows": [] }).into()
                },
            )
            .prevent_stray_requests()
    }
}

/// The app, with its server at `https://server.test`.
fn with_a_server() -> Application {
    app::testing::configure()
        .with_env("NATIVE_SERVER_URL", "https://server.test")
        .create()
}

/// Sign in as `email`, as the Account tab does.
async fn sign_in(app: &Application, email: &str) -> laravel::testing::TestResponse {
    let signed_in = app
        .post("/account")
        .json(json!({ "email": email, "password": "password" }))
        .await;
    signed_in.assert_redirect_to("/account");
    signed_in
}

#[laravel::test(app = with_a_server)]
async fn signed_in_the_phones_tasks_go_to_the_server(app: Application) -> laravel::Result<()> {
    let phone = Phone::default();
    laranative::install(phone.clone());
    let server = Server::default();
    let http = server.answers();

    // A task added before signing in waits on the phone...
    app.post("/tasks")
        .json(json!({ "title": "Buy milk" }))
        .await
        .assert_redirect_to("/");
    assert!(tables::is_waiting("tasks").await?);

    // ...until it signs in, which keeps the token on the phone,
    let signed_in = sign_in(&app, "ada@example.com").await;
    app.get("/account")
        .with_cookies_from(&signed_in)
        .await
        .assert_screen(|screen| {
            screen
                .message("Signed in as Ada")
                .sees("Ada")
                .sees("https://server.test")
                .taps("Sign out", "/account");
        });

    // ...and from then on, the tasks keep in step with the server, as the token's user's.
    tables::sync_kept().await?;
    assert!(!tables::is_waiting("tasks").await?);
    assert!(server.titles_from("ada-token").contains(&"Buy milk".to_owned()));
    http.assert_sent(|request| {
        request.url() == "https://server.test/api/sync/tasks" && request.has_header("authorization", "Bearer ada-token")
    });
    app.get("/").await.assert_screen(|screen| {
        screen
            .sees("On every phone signed in as Ada.")
            .sees("Buy milk")
            .doesnt_see("Sign in");
    });

    // Offline, another task waits to go...
    server.reachable(false);
    app.post("/tasks")
        .json(json!({ "title": "Call the plumber" }))
        .await
        .assert_redirect_to("/");
    assert!(tables::is_waiting("tasks").await?);

    // ...and signing out, still offline, forgets the token, and the phone's tasks: the last try
    // at sending the new one can't reach the server, so it's dropped with the rest. The Account tab
    // asks again, the Tasks tab has nothing, and the phone stops receiving pushes.
    app.delete("/account")
        .json(json!({}))
        .await
        .assert_redirect_to("/account");
    app.get("/account").await.assert_screen(|screen| {
        screen.count("field", 2).taps("Sign in", "/account");
    });
    app.get("/").await.assert_screen(|screen| {
        screen
            .sees("Nothing to do")
            .doesnt_see("Buy milk")
            .doesnt_see("Call the plumber");
    });
    assert!(!tables::is_waiting("tasks").await?);
    assert!(phone.heard.lock().unwrap().iter().any(|call| call == "Notifications.UnregisterForPush"));

    // Grace signs in on the same phone, online: none of Ada's tasks go as hers.
    server.reachable(true);
    sign_in(&app, "grace@example.com").await;
    tables::sync_kept().await?;
    let graces = server.titles_from("grace-token");
    assert!(!graces.iter().any(|title| title == "Buy milk" || title == "Call the plumber"), "{graces:?}");
    assert!(!server.titles_from("ada-token").contains(&"Call the plumber".to_owned()));
    Ok(())
}
