use laravel::db::AnyTransaction;

/// The session: what a screen flashes for the next, such as why a link didn't connect. LaraNative
/// Dev has no users, so no users table, as the skeleton's has.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("sessions", |table| {
            table.string("id").primary();
            table.big_integer("user_id").nullable().index();
            table.string("ip_address").length(45).nullable();
            table.text("user_agent").nullable();
            table.long_text("payload");
            table.timestamp("last_activity").index();
        })
        .await
}
