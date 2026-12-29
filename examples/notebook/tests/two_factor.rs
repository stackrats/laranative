//! Signing in to an account with two-factor authentication on: a password alone isn't enough, for
//! the server or on the phone, which asks for the code too. (A phone's bridge is the test
//! binary's, so it has a file of its own.)

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use laranative::account::{self, CodeNeeded};
use laravel::auth::{Authenticatable, TwoFactorCredentials, TwoFactorRequired};
use laravel::hash::PasswordHash;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// A phone with secure storage, and nothing else.
#[derive(Clone, Default)]
struct Phone(Arc<Mutex<HashMap<String, String>>>);

impl laranative::Bridge for Phone {
    fn call(&self, function: &str, parameters: Value) -> laranative::Call {
        let key = parameters["key"].as_str().unwrap_or_default().to_owned();
        let mut storage = self.0.lock().unwrap();
        let answer = match function {
            "SecureStorage.Set" => {
                storage.insert(key, parameters["value"].as_str().unwrap_or_default().to_owned());
                Ok(json!({}))
            }
            "SecureStorage.Get" => Ok(json!({ "value": storage.get(&key) })),
            _ => Err(laranative::Error::Native {
                function: function.to_owned(),
                code: "UNAVAILABLE".to_owned(),
                message: "not on this phone".to_owned(),
            }),
        };
        Box::pin(async move { answer })
    }
}

#[laravel::test]
async fn the_phone_is_told_a_code_is_needed_and_signs_in_with_it(_app: Application) -> laravel::Result<()> {
    laranative::install(Phone::default());
    // A server as Laravel's guide to signing mobile apps in has it...
    let _http = client::fake().with(
        "notebook.test/api/laranative/tokens",
        |request: &client::Request| -> client::FakeHandler {
            let form: Value = serde_json::from_slice(request.body()).unwrap();
            assert_eq!(
                (&form["email"], &form["password"]),
                (&json!("ada@example.com"), &json!("password"))
            );
            match form.get("code").map(|code| code.as_str().unwrap()) {
                None => json!({ "two_factor": true }).into(),
                Some("123456") => json!({ "token": "adas-token", "name": "Ada" }).into(),
                Some(_) => client::response()
                    .status(422)
                    .json(json!({ "message": "The provided two-factor authentication code was invalid." }))
                    .into(),
            }
        },
    );
    let (server, email, password) = ("https://notebook.test", "ada@example.com", "password");

    let asked = account::sign_in(server, email, password).await.unwrap_err();
    assert!(asked.is::<CodeNeeded>(), "{asked}");
    assert!(asked.to_string().contains("a code too"), "{asked}");
    let wrong = account::sign_in_with_code(server, email, password, "000000")
        .await
        .unwrap_err();
    assert!(
        !wrong.is::<CodeNeeded>() && wrong.to_string().contains("code was invalid"),
        "{wrong}"
    );
    assert_eq!(account::current().await?, None);

    let account = account::sign_in_with_code(server, email, password, " 123456 ").await?;
    assert_eq!((account.name.as_str(), account.token()), ("Ada", "adas-token"));
    assert_eq!(account::current().await?, Some(account));
    Ok(())
}

/// A user, as an app with two-factor authentication has them.
#[derive(Clone)]
struct Ada {
    password: PasswordHash,
    two_factor: Option<TwoFactorCredentials>,
}

impl Authenticatable for Ada {
    type Id = u64;

    fn auth_id(&self) -> u64 {
        1
    }

    fn auth_password(&self) -> Option<&PasswordHash> {
        Some(&self.password)
    }

    fn remember_token(&self) -> Option<&str> {
        None
    }

    fn two_factor(&self) -> Option<&TwoFactorCredentials> {
        self.two_factor.as_ref()
    }
}

#[laravel::test]
async fn a_password_alone_issues_no_token_when_a_code_is_needed(_app: Application) -> laravel::Result<()> {
    let mut ada = Ada {
        password: laravel::hash::make("password").await?,
        two_factor: Some(TwoFactorCredentials::generate()?),
    };
    let kept = async || laravel::db::table("laranative_tokens").count().await;

    // A wrong password says no more than it ever did...
    assert_eq!(account::issue_token(Some(&ada), "guess", "Pixel 9").await?, None);
    // ...and the right one that there's a code to come: Laravel answers `{"two_factor": true}`.
    let asked = account::issue_token(Some(&ada), "password", "Pixel 9")
        .await
        .unwrap_err();
    assert!(asked.is::<TwoFactorRequired>(), "{asked}");
    assert_eq!(kept().await?, 0);

    // The server gives a token once it's checked the code itself...
    let token = account::create_token(&ada, "Pixel 9").await?;
    assert_eq!((token.len(), kept().await?), (40, 1));
    // ...and a password's enough without two-factor authentication.
    ada.two_factor = None;
    assert!(account::issue_token(Some(&ada), "password", "Pixel 9").await?.is_some());
    Ok(())
}
