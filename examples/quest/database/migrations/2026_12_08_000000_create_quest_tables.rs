use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("quests", |table| {
            table.id();
            // What players type, or scan, to join: `PARK42`...
            table.string("code").unique();
            table.string("title");
            table.text("intro");
            table.integer("minutes").nullable();
            // The server a phone downloaded it from, where its results go; none for one made here.
            table.string("origin").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("checkpoints", |table| {
            table.id();
            table.big_integer("quest_id");
            table.integer("position");
            table.string("title");
            table.text("clue");
            // scan, photo, answer or voice.
            table.string("kind");
            // The answer, or what the checkpoint's QR code says: kept only where the quest was
            // made. Phones get its hash, to check what players give without knowing it.
            table.string("answer").nullable();
            table.string("answer_hash").nullable();
            table.double("latitude").nullable();
            table.double("longitude").nullable();
            table.integer("points").default(10);
            table.index("quest_id");
        })
        .await?;
    tx.schema()
        .create("runs", |table| {
            table.id();
            table.big_integer("quest_id");
            table.string("team");
            table.timestamp("started_at");
            table.timestamp("finished_at").nullable();
            // Set once the team's result is confirmed, and queued for the leaderboard...
            table.string("submission_key").nullable();
            // ...and its place there, once the leaderboard has it.
            table.integer("rank").nullable();
            table.index("quest_id");
        })
        .await?;
    tx.schema()
        .create("finds", |table| {
            table.id();
            table.big_integer("run_id");
            table.big_integer("checkpoint_id");
            // What the team scanned or typed, which the leaderboard checks again for itself.
            table.string("answer").nullable();
            table.string("photo").nullable();
            table.string("voice").nullable();
            table.double("latitude").nullable();
            table.double("longitude").nullable();
            table.timestamps();
            table.unique(["run_id", "checkpoint_id"]);
        })
        .await
}
