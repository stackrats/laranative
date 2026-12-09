use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // On a phone: results waiting to reach the leaderboard...
    tx.schema()
        .create("result_outbox", |table| {
            table.id();
            table.big_integer("run_id").unique();
            table.string("origin");
            table.text("result");
        })
        .await?;
    // ...and on the server, the leaderboard: each team's result, once.
    tx.schema()
        .create("results", |table| {
            table.id();
            table.string("quest_code");
            table.string("submission_key").unique();
            table.string("team");
            table.integer("found");
            table.integer("points");
            table.integer("seconds");
            table.timestamps();
            table.index("quest_code");
        })
        .await
}
