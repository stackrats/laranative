//! Laravel Rust, the first [`Framework`]: an `ApplicationBuilder` starts in this process, and its
//! router answers requests with no server and no open port.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::extract::ConnectInfo;
use bytes::Bytes;
use http::{Request, Response};
use http_body_util::BodyExt;
use laravel::Application;
use laravel::config::Env;
use laravel::foundation::{ApplicationBuilder, LogGuard};
use laravel::testing::MakesConsoleRequests;
use serde_json::Value;
use tower::ServiceExt;

use crate::Error;
use crate::backend::{Backend, BodyStream, BoxFuture, Framework, ListenerError, LocalBoxFuture, Mode, Setup};

/// A Laravel Rust application, booted, with its router.
pub(crate) struct LaravelRust {
    pub(crate) application: Application,
    router: axum::Router,
    /// The application's own logging, in dev mode, for as long as it runs (flushed as it goes).
    _logging: Mutex<Option<LogGuard>>,
}

impl Framework for ApplicationBuilder {
    fn start(self, setup: Setup) -> LocalBoxFuture<'static, Result<Arc<dyn Backend>, Error>> {
        Box::pin(async move {
            let Setup { base_path, origin, mode, env } = setup;
            let (builder, dev) = match mode {
                Mode::Phone => (self.replace_env(environment(&base_path, &origin, app_key(&base_path)?, env)), false),
                #[cfg(feature = "dev")]
                Mode::Dev { logs } => {
                    // The project's own `.env`, at the address phones load it from, with the frontend
                    // that's built here, as the phone app carries its own, and not a CDN's...
                    let builder =
                        self.with_env("ASSET_URL", "").with_envs(env).with_env("APP_URL", origin).with_logging(
                            move |layers, _| {
                                layers.layer(logs);
                            },
                        );
                    (builder, true)
                }
            };

            let application = builder.try_create().map_err(|error| Error::Startup(error.to_string()))?;
            migrate(&application).await?;
            application.boot().await.map_err(|error| Error::Boot(format!("{error:#}")))?;
            work_the_queue(&application).await;
            run_the_schedule(&application);
            start_ticks(&application).await;

            // On the phone the app's shell sets up logging (logcat, the unified log); on this
            // computer the application's own configuration does...
            let logging = if dev { application.init_logging().ok() } else { None };
            let router = application.clone().into_router();
            Ok(Arc::new(LaravelRust { application, router, _logging: Mutex::new(logging) }) as Arc<dyn Backend>)
        })
    }
}

impl Backend for LaravelRust {
    fn handle(&self, request: Request<Bytes>) -> BoxFuture<'_, Response<Bytes>> {
        Box::pin(async move {
            let (mut parts, body) = request.into_parts();
            // Requests come from the phone itself, as far as the application can tell...
            parts.extensions.insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
            let request = axum::extract::Request::from_parts(parts, axum::body::Body::from(body));
            let Ok(response) = self.router.clone().oneshot(request).await;
            let (parts, body) = response.into_parts();
            let body = match body.collect().await {
                Ok(collected) => collected.to_bytes(),
                Err(error) => {
                    tracing::error!(%error, "reading the response body failed");
                    Bytes::new()
                }
            };
            Response::from_parts(parts, body)
        })
    }

    fn handle_streaming(&self, request: Request<Bytes>) -> BoxFuture<'_, Response<BodyStream>> {
        use futures_util::StreamExt as _;

        Box::pin(async move {
            let (mut parts, body) = request.into_parts();
            parts.extensions.insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
            let request = axum::extract::Request::from_parts(parts, axum::body::Body::from(body));
            let Ok(response) = self.router.clone().oneshot(request).await;
            let (parts, body) = response.into_parts();
            // Each piece as the application writes it, until it ends or fails...
            let body = body
                .into_data_stream()
                .take_while(|chunk| {
                    if let Err(error) = chunk {
                        tracing::error!(%error, "a streamed response failed");
                    }
                    std::future::ready(chunk.is_ok())
                })
                .filter_map(|chunk| std::future::ready(chunk.ok()))
                .boxed();
            Response::from_parts(parts, body)
        })
    }

    fn dispatch_event(&self, name: String, payload: Value) -> BoxFuture<'_, Result<(), ListenerError>> {
        Box::pin(async move {
            let event = laranative::NativeEvent { name, payload };
            self.application
                .scope(async || event.dispatch().await)
                .await
                .map_err(|error| ListenerError(format!("{error:#}")))
        })
    }

    fn connect(&self, phone: Arc<dyn laranative::Bridge>) {
        *PHONE.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(phone);
        laranative::phone_changed();
        // `laranative::call` and the modules built on it (`laranative::dialog`, ...) use it.
        let _ = laranative::install(Latest);
    }

    fn work_queue(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let Some(connection) = queue_connection(&self.application).await else { return };
            // The worker beside the app may have just taken a job, and a worker started now would
            // find the queue empty and stop while that job still runs: the queue is worked until
            // no job is waiting or running, for as long as BACKGROUND_WAIT...
            let deadline = tokio::time::Instant::now() + BACKGROUND_WAIT;
            loop {
                let result = self.application.command(&format!("queue:work {connection} --stop-when-empty")).await;
                if result.exit_code() != 0 {
                    tracing::error!(output = result.output(), "the queue worker failed");
                    return;
                }
                match jobs_left(&self.application, &connection).await {
                    None | Some(0) => return,
                    Some(left) if tokio::time::Instant::now() >= deadline => {
                        tracing::warn!(left, "the app's time in the background is ending with jobs not done");
                        return;
                    }
                    Some(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
                }
            }
        })
    }
}

/// The phone native calls go to: the one connected last. One process can run the app twice: on
/// Android, in the background without its screens, then with them once it's opened.
static PHONE: std::sync::RwLock<Option<Arc<dyn laranative::Bridge>>> = std::sync::RwLock::new(None);

/// The shell's bridge, as `laranative`'s: the phone connected last.
struct Latest;

impl Latest {
    fn phone() -> Option<Arc<dyn laranative::Bridge>> {
        PHONE.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

impl laranative::Bridge for Latest {
    fn call(&self, function: &str, parameters: Value) -> laranative::Call {
        match Self::phone() {
            Some(phone) => phone.call(function, parameters),
            None => Box::pin(async { Err(laranative::Error::Unavailable) }),
        }
    }

    fn is_connected(&self) -> bool {
        Self::phone().is_some_and(|phone| phone.is_connected())
    }
}

/// The variables a phone needs: SQLite in the app's own directory, and no outside services.
fn environment(base_path: &Path, origin: &str, key: String, overrides: Vec<(String, String)>) -> Env {
    let database = base_path.join("storage/app/database.sqlite");
    let defaults = [
        ("APP_ENV", "production".to_owned()),
        ("APP_DEBUG", "false".to_owned()),
        ("APP_KEY", key),
        ("APP_URL", origin.to_owned()),
        ("APP_BASE_PATH", base_path.display().to_string()),
        ("DB_CONNECTION", "sqlite".to_owned()),
        ("DATABASE_URL", format!("sqlite://{}?mode=rwc", database.display())),
        ("SESSION_DRIVER", "database".to_owned()),
        // An app keeps you signed in, as phones' apps do, rather than for a browser's two hours...
        ("SESSION_LIFETIME", "43200".to_owned()),
        ("CACHE_STORE", "database".to_owned()),
        // Jobs wait in the app's own database and run beside its requests, as a worker would run
        // them on a server, rather than inside the request that dispatched them...
        ("QUEUE_CONNECTION", "database".to_owned()),
        ("BROADCAST_CONNECTION", "log".to_owned()),
        ("MAIL_MAILER", "log".to_owned()),
        ("SMS_SENDER", "log".to_owned()),
        ("LOG_CHANNEL", "stderr".to_owned()),
        ("INERTIA_SSR", "false".to_owned()),
        ("OTEL_SDK_DISABLED", "true".to_owned()),
    ];

    defaults.into_iter().map(|(key, value)| (key.to_owned(), value)).chain(overrides).collect()
}

/// The installation's encryption key, made on first launch and kept in its storage.
fn app_key(base_path: &Path) -> Result<String, Error> {
    let path = base_path.join("storage/app.key");
    match std::fs::read_to_string(&path) {
        Ok(key) if !key.trim().is_empty() => Ok(key.trim().to_owned()),
        _ => {
            let key = laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::default());
            std::fs::write(&path, &key).map_err(|source| Error::Files { path, source })?;
            Ok(key)
        }
    }
}

/// How long the queue worker waits after the queue empties before looking again.
const QUEUE_IDLE: std::time::Duration = std::time::Duration::from_secs(2);

/// Run the application's queued jobs in the background, in this process: a phone has no other
/// process to run a worker in. Only the database queue works on a phone, and only with the jobs
/// table the skeleton's migrations make.
/// Start the application's ticks, which repeat while it runs, as its server starts them: a phone
/// app serves the application as `serve` would, so it's the server host to them.
///
/// Laravel Rust doesn't re-export starting ticks; its core has it public, as its server and queue
/// worker use. Worth a public API upstream, as for migrations.
async fn start_ticks(application: &Application) {
    application
        .scope(async || {
            if let Some(context) = laravel::context::Context::current() {
                laravel_core::task::ticks::start(&context, laravel::foundation::Host::Server);
            }
        })
        .await;
}

/// Run the application's scheduled tasks while it runs, as `schedule:work` would on a server:
/// the ones due now, then at the start of each minute. A phone has no binary for `schedule:work`
/// to start; run here, `schedule:run` runs closures, jobs and the app's commands in this process.
fn run_the_schedule(application: &Application) {
    let application = application.clone();
    tokio::spawn(async move {
        loop {
            let result = application.command("schedule:run --silent-when-idle").await;
            let output = result.output();
            if result.exit_code() != 0 {
                tracing::error!(output, "a scheduled task failed");
            } else if !output.trim().is_empty() {
                tracing::debug!(output, "ran scheduled tasks");
            }
            let into_minute = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_secs() % 60);
            tokio::time::sleep(std::time::Duration::from_secs(60 - into_minute)).await;
        }
    });
}

/// The queue connection the in-app worker runs, when it's the database and its table is there.
async fn queue_connection(application: &Application) -> Option<String> {
    let ready: laravel::Result<Option<(String, bool)>> = application
        .scope(async || {
            let connection = laravel::config::config().queue.default.clone();
            if connection != "database" {
                return Ok(None);
            }
            let has_jobs = laravel::db::default_connection()?.schema().has_table("jobs").await?;
            Ok(Some((connection, has_jobs)))
        })
        .await;

    match ready {
        Ok(Some((connection, true))) => Some(connection),
        Ok(Some((_, false))) => {
            tracing::warn!(
                "QUEUE_CONNECTION is database, but there's no jobs table, so queued jobs can't run: add the skeleton's jobs migration, or set QUEUE_CONNECTION=sync"
            );
            None
        }
        Ok(None) => None,
        Err(error) => {
            tracing::warn!(%error, "couldn't check the queue, so queued jobs won't run");
            None
        }
    }
}

/// How long the app's time in the background waits for jobs the worker beside it is running.
const BACKGROUND_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// The jobs waiting or running on `connection`'s queue, when it can count them; delayed jobs
/// aren't due, and don't count.
async fn jobs_left(application: &Application, connection: &str) -> Option<u64> {
    let connection = connection.to_owned();
    let left: laravel::Result<Option<u64>> = application
        .scope(async move || {
            let queue = laravel::config::config()
                .queue
                .connections
                .get(&connection)
                .map_or_else(|| "default".to_owned(), |config| config.queue().to_owned());
            let sizes = laravel::queue::manager().sizes(&connection, &queue).await?;
            Ok(sizes.map(|sizes| sizes.pending + sizes.reserved))
        })
        .await;
    left.unwrap_or_else(|error| {
        tracing::warn!(%error, "couldn't count the queue's jobs");
        None
    })
}

async fn work_the_queue(application: &Application) {
    let Some(connection) = queue_connection(application).await else { return };

    let application = application.clone();
    tokio::spawn(async move {
        let command = format!("queue:work {connection} --stop-when-empty");
        loop {
            let result = application.command(&command).await;
            let output = result.output();
            if result.exit_code() == 0 {
                if !output.trim().is_empty() {
                    tracing::debug!(output, "the queue worker ran jobs");
                }
                tokio::time::sleep(QUEUE_IDLE).await;
            } else {
                tracing::error!(
                    output,
                    errors = result.error_output(),
                    "the queue worker failed; trying again in half a minute"
                );
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            }
        }
    });
}

async fn migrate(application: &Application) -> Result<(), Error> {
    let result = application.command("migrate --force").await;
    if result.exit_code() == 0 {
        tracing::debug!(output = result.output(), "migrated the database");
        return Ok(());
    }

    Err(Error::Migrate(format!("{}{}", result.output(), result.error_output())))
}
