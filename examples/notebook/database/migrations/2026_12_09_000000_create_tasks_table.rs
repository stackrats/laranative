use laravel::db::AnyTransaction;

/// Each user's tasks, kept on their phones and synced through the server (`laranative::tables`):
/// rows are known everywhere by their `uuid`, and deleted by setting `deleted_at`. The server's
/// rows say whose they are (`user_id`), and when it took them (`synced_at`), which phones ask
/// for what's changed since; the phone finds what it changed by `updated_at`.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tasks", |table| {
            table.id();
            table.string("uuid").unique();
            table.string("title");
            table.boolean("done");
            table.big_integer("user_id").nullable().index();
            table.big_integer("synced_at").nullable().index();
            table.timestamp("deleted_at").nullable();
            table.timestamps();
            table.index("updated_at");
        })
        .await
}
