use laravel::http::{Next, middleware};
use laravel::prelude::*;

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}

/// The notebook's API: only for those with its key, as `Authorization: Bearer`. With no key set
/// (`NOTEBOOK_KEY`), it's shut.
#[middleware]
pub async fn notebook_key(request: Request, next: Next) -> Response {
    use subtle::ConstantTimeEq;

    let config = laravel::config();
    let key = config
        .section::<crate::config::services::Notebook>()
        .key
        .clone()
        .unwrap_or_default();
    let given = request.bearer_token().unwrap_or_default();
    if key.is_empty() || !bool::from(key.as_bytes().ct_eq(given.as_bytes())) {
        return laravel::abort(401).into_response();
    }
    next.run(request).await
}
