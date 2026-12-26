//! Android: HTTPS from the app's Rust.
//!
//! reqwest, which `laravel::http::client` is, asks the platform which certificates to trust, with
//! `rustls-platform-verifier`. On Android that's Java's to say, so it has to be told where Java and
//! the app are before the first call, or that call panics. The bridge plugin does it as it starts,
//! before the application does, and before the app's time in the background: `Https.kt`. The Kotlin
//! the crate calls is in the plugin too (`CertificateVerifier.kt`).

use jni_for_https::EnvUnowned;
use jni_for_https::errors::{Error, LogErrorAndDefault};
use jni_for_https::objects::{JClass, JObject};

/// `Https.setUp(context)`, in Kotlin. Setting it up again does nothing.
#[unsafe(no_mangle)]
extern "system" fn Java_com_laranative_bridge_Https_setUp<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    context: JObject<'local>,
) {
    env.with_env(|env| -> Result<(), Error> {
        if let Err(error) = rustls_platform_verifier::android::init_with_env(env, context) {
            tracing::error!(%error, "HTTPS from the app's Rust won't work");
            env.exception_clear();
        }
        Ok(())
    })
    .resolve::<LogErrorAndDefault>();
}
