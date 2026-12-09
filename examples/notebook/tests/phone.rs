//! Two people signing in on the same phone in turn, on a phone of the test's own: nothing of the
//! first's reaches the second, not on the phone, nor on the server as theirs. (A phone's bridge is
//! the test binary's from then on, so it has a file of its own.)

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use laranative::tables;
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
            // No push, no device info, no background work: this phone has nothing else.
            _ => Err(laranative::Error::Native {
                function: function.to_owned(),
                code: "UNAVAILABLE".to_owned(),
                message: "not on this phone".to_owned(),
            }),
        };
        Box::pin(async move { answer })
    }
}

/// The notebook's server, faked: a token for each person, the tasks each has there, and what
/// each token sent. It can be out of reach.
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
            .with("notebook.test/api/laranative/tokens", move |request: &client::Request| -> client::FakeHandler {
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
            })
            .with("notebook.test/api/sync/tasks", move |request: &client::Request| -> client::FakeHandler {
                if *tasks.away.lock().unwrap() {
                    return client::failed_connection();
                }
                let token = request.header("authorization").unwrap_or_default().trim_start_matches("Bearer ").to_owned();
                let body: Value = serde_json::from_slice(request.body()).unwrap();
                tasks.sent.lock().unwrap().push((token.clone(), body["rows"].clone()));
                let (uuid, title) = match token.as_str() {
                    "ada-token" => ("from-adas-server", "Ada's task, from the server"),
                    _ => ("from-graces-server", "Grace's task, from the server"),
                };
                let at = "2025-12-08 09:00:00";
                json!({
                    "cursor": 1,
                    "rows": [{ "uuid": uuid, "title": title, "done": false, "created_at": at, "updated_at": at, "deleted_at": null }],
                })
                .into()
            })
    }
}

/// Sign in as `email`, as the Account sheet does.
async fn sign_in(app: &Application, email: &str) {
    app.post("/account")
        .json(json!({ "server": "https://notebook.test", "email": email, "password": "password" }))
        .await
        .assert_redirect_to("/tasks");
}

/// The phone's tasks, deleted or not.
async fn titles() -> laravel::Result<Vec<String>> {
    let mut titles: Vec<String> = laravel::db::table("tasks").pluck("title").await?;
    titles.sort();
    Ok(titles)
}

#[laravel::test]
async fn nothing_of_one_persons_reaches_the_next(app: Application) -> laravel::Result<()> {
    let phone = Phone::default();
    laranative::install(phone.clone());
    let server = Server::default();
    let _http = server.answers();

    // Ada signs in, and her tasks arrive...
    sign_in(&app, "ada@example.com").await;
    tables::sync_kept().await?;
    assert_eq!(titles().await?, ["Ada's task, from the server"]);

    // ...then, offline, she adds one, which waits to go.
    server.reachable(false);
    app.post("/tasks")
        .json(json!({ "title": "Ada's offline task" }))
        .await
        .assert_redirect_to("/tasks");
    assert!(tables::is_waiting("tasks").await?);

    // Still offline, she signs out: the last try can't reach the server, so her task's dropped
    // with the rest of hers, and the phone stops receiving her pushes.
    app.post("/account/out")
        .json(json!({}))
        .await
        .assert_redirect_to("/tasks");
    assert_eq!(titles().await?, Vec::<String>::new());
    assert!(!tables::is_waiting("tasks").await?);
    assert!(
        phone
            .heard
            .lock()
            .unwrap()
            .iter()
            .any(|call| call == "Notifications.UnregisterForPush")
    );

    // Grace signs in, online: she has her own tasks, and none of Ada's went as hers.
    server.reachable(true);
    sign_in(&app, "grace@example.com").await;
    tables::sync_kept().await?;
    assert_eq!(titles().await?, ["Grace's task, from the server"]);
    assert!(
        server
            .titles_from("grace-token")
            .iter()
            .all(|title| !title.starts_with("Ada"))
    );
    assert!(
        !server
            .titles_from("ada-token")
            .contains(&"Ada's offline task".to_owned())
    );

    // Offline again, Grace adds a task; then, back online, Ada signs in over her, without Grace
    // signing out first. Grace's task goes first, as hers...
    server.reachable(false);
    app.post("/tasks")
        .json(json!({ "title": "Grace's new task" }))
        .await
        .assert_redirect_to("/tasks");
    server.reachable(true);
    sign_in(&app, "ada@example.com").await;
    assert!(
        server
            .titles_from("grace-token")
            .contains(&"Grace's new task".to_owned())
    );

    // ...and then nothing of Grace's stays: Ada has her own tasks alone.
    tables::sync_kept().await?;
    assert_eq!(titles().await?, ["Ada's task, from the server"]);
    assert!(
        server
            .titles_from("ada-token")
            .iter()
            .all(|title| !title.starts_with("Grace"))
    );
    Ok(())
}
