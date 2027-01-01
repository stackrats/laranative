use laravel::model::model;
use laravel::time::Timestamp;

/// The books there are to add, by title and author.
pub const SHELF: &[(&str, &str)] = &[
    ("The Hobbit", "J. R. R. Tolkien"),
    ("Middlemarch", "George Eliot"),
    ("Emma", "Jane Austen"),
    ("Frankenstein", "Mary Shelley"),
    ("Dune", "Frank Herbert"),
    ("Beloved", "Toni Morrison"),
    ("Kindred", "Octavia E. Butler"),
    ("The Bone People", "Keri Hulme"),
    ("Things Fall Apart", "Chinua Achebe"),
    ("The Left Hand of Darkness", "Ursula K. Le Guin"),
];

#[model]
pub struct Book {
    pub id: u64,
    pub title: String,
    pub author: String,
    pub read_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Book {
    /// The books still to read, the newest on the list first.
    pub async fn unread() -> laravel::Result<Vec<Self>> {
        Self::query().filter(Self::read_at.is_null()).order_by(Self::id.desc()).get().await
    }

    /// The books that have been read, the last one finished first.
    pub async fn read() -> laravel::Result<Vec<Self>> {
        Self::query().filter(Self::read_at.is_not_null()).latest(Self::read_at).order_by(Self::id.desc()).get().await
    }
}
