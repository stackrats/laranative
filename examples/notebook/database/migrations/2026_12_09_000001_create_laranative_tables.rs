use laravel::db::AnyTransaction;

/// LaraNative's own tables: devices' tokens, for phones signed in to the server, and their push
/// tokens; the shared notes' edits; and, on the phone, where each synced table's up to. Made here,
/// rather than as they're first needed, as MySQL needs.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    laranative::account::migrate(tx).await?;
    #[cfg(feature = "server")]
    laranative::push::server::migrate(tx).await?;
    laranative::sync::migrate(tx).await?;
    laranative::tables::migrate(tx).await
}
