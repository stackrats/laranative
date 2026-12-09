use laravel::db::seeder;

/// A quest for a new server: a walk round the block, to try organiser mode, print its codes, and
/// play it with the app.
#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    crate::sample::demo().await?;
    Ok(())
}
