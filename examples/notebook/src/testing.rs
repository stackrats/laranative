use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    let builder = crate::configure().for_testing(env!("CARGO_MANIFEST_DIR"));
    // The server's tests against a real MySQL or Postgres, as `LARANATIVE_TEST_DATABASE` names
    // it (`mysql://root:secret@127.0.0.1:33071/laranative`); SQLite, otherwise.
    let builder = match std::env::var("LARANATIVE_TEST_DATABASE") {
        Ok(url) if !url.is_empty() => {
            let connection = if url.starts_with("mysql") { "mysql" } else { "postgres" };
            builder.with_envs([("DB_CONNECTION", connection.to_owned()), ("DATABASE_URL", url)])
        }
        _ => builder.with_envs([("DB_CONNECTION", "sqlite"), ("DATABASE_URL", "sqlite::memory:")]),
    };
    builder
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}
