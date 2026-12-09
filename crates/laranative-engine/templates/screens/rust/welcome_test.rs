use laravel::testing::prelude::*;

#[laravel::test]
async fn the_welcome_screen_is_native(app: Application) {
    app.get("/")
        .await
        .assert_ok()
        .assert_header("content-type", laranative::view::CONTENT_TYPE)
        .assert_see("Your Laravel app, on your phone");
}
