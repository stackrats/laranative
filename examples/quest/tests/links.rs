//! Quest's website lets the phone apps open its links, once its .env names them.

use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn a_website_without_the_apps_claims_none(app: Application) {
    app.get("/.well-known/assetlinks.json").await.assert_not_found();
    app.get("/.well-known/apple-app-site-association")
        .await
        .assert_not_found();
}

fn deployed() -> Application {
    app::testing::configure()
        .with_env("LARANATIVE_ANDROID_PACKAGE", "com.laranative.quest")
        .with_env("LARANATIVE_ANDROID_CERT_SHA256", "aa:bb:cc")
        .with_env("LARANATIVE_IOS_APP_ID", "ABCDE12345.com.laranative.quest")
        .create()
}

#[laravel::test(app = deployed)]
async fn a_deployed_website_names_its_apps(app: Application) {
    app.get("/.well-known/assetlinks.json")
        .await
        .assert_ok()
        .assert_header("content-type", "application/json")
        .assert_json(json!([{
            "relation": ["delegate_permission/common.handle_all_urls"],
            "target": {
                "namespace": "android_app",
                "package_name": "com.laranative.quest",
                "sha256_cert_fingerprints": ["AA:BB:CC"],
            },
        }]));
    app.get("/.well-known/apple-app-site-association")
        .await
        .assert_ok()
        .assert_header("content-type", "application/json")
        .assert_json(json!({ "applinks": { "details": [{
            "appIDs": ["ABCDE12345.com.laranative.quest"],
            "components": [{ "/": "/*" }],
        }] } }));
}
