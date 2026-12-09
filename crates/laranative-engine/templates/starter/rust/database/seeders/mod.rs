use laravel::db::seeder;
use laravel::model::create;

use crate::models::User;

/// While developing: `cargo run -- migrate:fresh --seed`, then sign in on the phone as
/// test@example.com, with the password `password`.
#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    create!(User::factory() {
        name: "Test User",
        email: "test@example.com",
        password: "password",
    })
    .await?;

    Ok(())
}
