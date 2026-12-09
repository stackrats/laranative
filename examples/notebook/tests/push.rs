//! The notebook's server sending push notifications to a user's phones: the phones' tokens, kept as
//! each signs in and shares its token, and the messages Firebase and APNs get, here faked.

use app::models::User;
use laranative::push::server::{Device, Message, Platform, Sender, devices};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const SERVICE_ACCOUNT: &str =
    include_str!("../../../crates/laranative/tests/fixtures/push/firebase-test-service-account.json");
const APNS_KEY: &str = include_str!("../../../crates/laranative/tests/fixtures/push/apns-test-key.p8");

/// A user, signed in on a phone: its token.
async fn signed_in(app: &Application, email: &str) -> laravel::Result<(User, String)> {
    let user = create!(User::factory() { email: email, password: "password" }).await?;
    let answer = app
        .post("/api/laranative/tokens")
        .json(json!({ "email": email, "password": "password", "device": "Pixel 9" }))
        .await;
    answer.assert_ok();
    let answer: Value = serde_json::from_str(&answer.text()).unwrap();
    Ok((user, answer["token"].as_str().unwrap().to_owned()))
}

#[laravel::test]
async fn a_signed_in_phone_shares_its_push_token(app: Application) -> laravel::Result<()> {
    let (ada, token) = signed_in(&app, "ada@example.com").await?;
    let (grace, grace_token) = signed_in(&app, "grace@example.com").await?;

    // Only a signed-in phone, with a token and a platform...
    app.post("/api/laranative/push-tokens")
        .json(json!({ "token": "fcm-1", "platform": "android" }))
        .await
        .assert_status(401);
    let share = |token: &str, body: Value| {
        app.post("/api/laranative/push-tokens")
            .header("authorization", format!("Bearer {token}"))
            .json(body)
    };
    share(&token, json!({ "token": "fcm-1", "platform": "windows" }))
        .await
        .assert_status(422);
    share(&token, json!({ "platform": "android" })).await.assert_status(422);
    share(&token, json!({ "token": "fcm-1", "platform": "android" }))
        .await
        .assert_status(204);
    share(&token, json!({ "token": "apns-1", "platform": "ios" }))
        .await
        .assert_status(204);
    assert_eq!(
        devices(ada.id).await?,
        [
            Device {
                platform: Platform::Android,
                token: "fcm-1".into()
            },
            Device {
                platform: Platform::Ios,
                token: "apns-1".into()
            },
        ]
    );

    // A phone that signs in as someone else since notifies them instead...
    share(&grace_token, json!({ "token": "fcm-1", "platform": "android" }))
        .await
        .assert_status(204);
    assert_eq!(
        devices(ada.id).await?,
        [Device {
            platform: Platform::Ios,
            token: "apns-1".into()
        }]
    );
    assert_eq!(
        devices(grace.id).await?,
        [Device {
            platform: Platform::Android,
            token: "fcm-1".into()
        }]
    );
    Ok(())
}

#[laravel::test]
async fn the_server_sends_to_each_phone_through_its_service(app: Application) -> laravel::Result<()> {
    let (ada, token) = signed_in(&app, "ada@example.com").await?;
    for (push_token, platform) in [
        ("fcm-1", "android"),
        ("fcm-gone", "android"),
        ("apns-1", "ios"),
        ("apns-gone", "ios"),
    ] {
        app.post("/api/laranative/push-tokens")
            .header("authorization", format!("Bearer {token}"))
            .json(json!({ "token": push_token, "platform": platform }))
            .await
            .assert_status(204);
    }

    let http =
        client::fake()
            .with(
                "oauth2.googleapis.com/token",
                json!({ "access_token": "google-access", "expires_in": 3600 }),
            )
            .with(
                "fcm.googleapis.com/v1/projects/laranative-test/messages:send",
                client::sequence()
                    .push(json!({ "name": "projects/laranative-test/messages/1" }))
                    .push(client::response().status(404).json(
                        json!({ "error": { "status": "NOT_FOUND", "details": [{ "errorCode": "UNREGISTERED" }] } }),
                    )),
            )
            .with("api.push.apple.com/3/device/apns-1", json!({}))
            .with(
                "api.push.apple.com/3/device/apns-gone",
                client::response().status(410).json(json!({ "reason": "Unregistered" })),
            )
            .prevent_stray_requests();

    let sender =
        Sender::new()
            .firebase(SERVICE_ACCOUNT)?
            .apns(APNS_KEY, "KEY123", "TEAM456", "com.example.notebook")?;
    let message = Message::new("Tasks changed", "Buy milk").data("task", "t-1").badge(1);
    let sent = sender.to_user(ada.id, &message).await?;
    assert_eq!((sent.delivered, sent.failed, sent.forgotten), (2, 2, 2));

    // Google gave an access token for the service account's signed assertion...
    http.assert_sent(|request| {
        request.url() == "https://oauth2.googleapis.com/token"
            && request.data()["grant_type"] == "urn:ietf:params:oauth:grant-type:jwt-bearer"
            && request.data()["assertion"]
                .as_str()
                .is_some_and(|jwt| jwt.split('.').count() == 3)
    });
    // ...Firebase got its message, with that token...
    http.assert_sent(|request| {
        request.url().contains("fcm.googleapis.com")
            && request.has_header("authorization", "Bearer google-access")
            && request.data()["message"]["token"] == "fcm-1"
            && request.data()["message"]["data"]["task"] == "t-1"
    });
    // ...and APNs its own, for the app, signed with the APNs key...
    http.assert_sent(|request| {
        request.url().ends_with("/3/device/apns-1")
            && request.has_header("apns-topic", "com.example.notebook")
            && request
                .header("authorization")
                .is_some_and(|value| value.starts_with("bearer ey"))
            && request.data()["aps"]["alert"]["title"] == "Tasks changed"
            && request.data()["task"] == "t-1"
    });
    // ...and the tokens they said are gone are forgotten.
    assert_eq!(
        devices(ada.id).await?,
        [
            Device {
                platform: Platform::Android,
                token: "fcm-1".into()
            },
            Device {
                platform: Platform::Ios,
                token: "apns-1".into()
            },
        ]
    );
    Ok(())
}

/// `email`'s phone named `device` signing in: its token.
async fn token_for(app: &Application, email: &str, device: &str) -> String {
    let answer = app
        .post("/api/laranative/tokens")
        .json(json!({ "email": email, "password": "password", "device": device }))
        .await;
    answer.assert_ok();
    let answer: Value = serde_json::from_str(&answer.text()).unwrap();
    answer["token"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn a_phone_that_signs_out_is_sent_nothing_more(app: Application) -> laravel::Result<()> {
    let (ada, phone) = signed_in(&app, "ada@example.com").await?;
    let tablet = token_for(&app, "ada@example.com", "iPad").await;

    // A table of push tokens an earlier version made, without the sign-in each came with, and a
    // token kept in it then... (MySQL can't make a table in a test's transaction: there, it's
    // made by the migrations.)
    let mysql = laravel::db::default_connection()?.driver() == laravel::db::Driver::MySql;
    if !mysql {
        laravel::db::transaction(async |tx| {
            tx.schema().drop("laranative_push_tokens").await?;
            tx.schema()
                .create("laranative_push_tokens", |table| {
                    table.id();
                    table.string("user");
                    table.string("platform");
                    table.string("token").unique();
                    table.big_integer("updated");
                    table.index("user");
                })
                .await
        })
        .await?;
        laravel::db::table("laranative_push_tokens")
            .insert(
                laravel::db::Values::new()
                    .set("user", ada.id.to_string())
                    .set("platform", "android")
                    .set("token", "fcm-before")
                    .set("updated", 1_i64),
            )
            .await?;
    }

    // ...gains it as her phone and tablet share theirs, each signed in.
    for (token, push_token) in [(&phone, "fcm-phone"), (&tablet, "apns-tablet")] {
        let platform = if push_token.starts_with("fcm") {
            "android"
        } else {
            "ios"
        };
        app.post("/api/laranative/push-tokens")
            .header("authorization", format!("Bearer {token}"))
            .json(json!({ "token": push_token, "platform": platform }))
            .await
            .assert_status(204);
    }
    let tokens = || async {
        Ok::<_, laravel::Error>(
            devices(ada.id)
                .await?
                .into_iter()
                .map(|device| device.token)
                .collect::<Vec<_>>(),
        )
    };
    let before: Vec<&str> = if mysql { vec![] } else { vec!["fcm-before"] };
    assert_eq!(
        tokens().await?,
        [before.clone(), vec!["fcm-phone", "apns-tablet"]].concat()
    );

    // The phone signs out: its sign-in goes, and the push token it shared with it, so it's sent
    // nothing more of Ada's...
    app.delete("/api/laranative/tokens")
        .header("authorization", format!("Bearer {phone}"))
        .await
        .assert_ok();
    assert_eq!(tokens().await?, [before.clone(), vec!["apns-tablet"]].concat());

    // ...and signing all her phones out forgets every one, the earlier version's too.
    laranative::account::revoke_all(ada.id).await?;
    assert_eq!(tokens().await?, Vec::<String>::new());
    Ok(())
}
