use laravel::db::{self, Transaction};

/// The reading list, with a few books on it already, so there's something to swipe.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("books", |table| {
            table.id();
            table.string("title").unique();
            table.string("author");
            table.timestamp("read_at").nullable();
            table.timestamps();
        })
        .await?;

    let books = [
        ("Dune", "Frank Herbert", true),
        ("Emma", "Jane Austen", false),
        ("Middlemarch", "George Eliot", false),
        ("The Hobbit", "J. R. R. Tolkien", false),
    ];
    for (title, author, read) in books {
        let read_at = read.then(laravel::now);
        db::query!(
            tx,
            "INSERT INTO books (title, author, read_at, created_at, updated_at)
             VALUES ({title}, {author}, {read_at}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
        )
        .insert()
        .await?;
    }
    Ok(())
}
