use laravel::db::AnyTransaction;

/// The dev servers the phone has opened an app from, newest first on the home screen, to open
/// again with a tap.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("servers", |table| {
            table.id();
            // Where the dev server is, as `http://192.168.1.20:8000`: one row each...
            table.string("url").unique();
            // ...the link that opened it, with its token, which opens it again...
            table.text("link");
            // ...and when it last did.
            table.timestamp("opened_at");
            table.timestamps();
        })
        .await
}
