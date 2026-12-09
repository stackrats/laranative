use laravel::model::{create, model, update};
use laravel::time::Timestamp;

/// A dev server the phone has opened an app from: the home screen lists them, to open again.
#[model(table = "servers")]
pub struct Server {
    pub id: i64,
    /// Where the dev server is, as `http://192.168.1.20:8000`.
    pub url: String,
    /// The link that opened it, with the dev server's token. It stays on the phone: the screens
    /// never show it.
    #[serde(skip_serializing)]
    pub link: String,
    pub opened_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Server {
    /// The servers to offer, newest first.
    pub async fn recent() -> laravel::Result<Vec<Self>> {
        Self::query().latest(Self::opened_at).limit(5).get().await
    }

    /// Where the dev server is, without its scheme: `192.168.1.20:8000`.
    pub fn address(&self) -> &str {
        self.url.split_once("://").map_or(self.url.as_str(), |(_, address)| address).trim_end_matches('/')
    }

    /// Keep the app `link` opened from the dev server at `url`: one row for each dev server, with
    /// its newest link, opened just now.
    pub async fn opened(url: &str, link: &str) -> laravel::Result<()> {
        let opened_at = laravel::now().timestamp();
        match Self::query().filter(Self::url.eq(url)).first().await? {
            Some(mut server) => update!(server { link: link.to_owned(), opened_at }).await,
            None => {
                create!(Self { url: url.to_owned(), link: link.to_owned(), opened_at }).await?;
                Ok(())
            }
        }
    }
}
