use laravel::model::model;
use laravel::time::Timestamp;

/// A task, kept on the user's phones and the app's server, in step through `laranative::tables`:
/// known everywhere by its `uuid`, and deleted by setting `deleted_at`.
#[model]
pub struct Task {
    pub id: i64,
    pub uuid: String,
    pub title: String,
    pub done: bool,
    /// Whose it is, on the server.
    pub user_id: Option<i64>,
    /// When the server took it, on the server.
    pub synced_at: Option<i64>,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Task {
    /// The tasks there are, not deleted: those to do first, then the newest. Only the phone's own:
    /// on the server, where every task is someone's (`user_id`), the screens show none of them.
    pub async fn listed() -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(Self::user_id.is_null())
            .filter(Self::deleted_at.is_null())
            .order_by(Self::done)
            .latest(Self::created_at)
            .get()
            .await
    }

    /// The phone's own task known as `uuid`, if there is one.
    pub async fn by_uuid(uuid: &str) -> laravel::Result<Option<Self>> {
        Self::query().filter(Self::user_id.is_null()).filter(Self::uuid.eq(uuid)).first().await
    }
}
