//! Android: the phone's time in the background, with the app closed.
//!
//! The bridge plugin's `BackgroundWork` runs in the app's process without its activity, so
//! there's no webview and no Tauri. It loads the app's library and calls the function
//! [`background!`](crate::background!) defines there, which starts the application as the app
//! does, gives it a bridge back to Kotlin for the native calls that need no screen (secure storage,
//! the network, the device), and runs [`NativeApp::run_in_background`].

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[doc(hidden)]
pub use jni;
use jni::objects::{GlobalRef, JClass, JString, JValue};
use jni::sys::jstring;
use jni::{JNIEnv, JavaVM};
use serde_json::Value;

use crate::{Error, NativeApp};

/// Start the application in `data_dir` with `start`, run its time in the background, and stop it:
/// what [`background!`](crate::background!)'s function does. Returns what went wrong, if anything,
/// as a Java string, or null.
#[doc(hidden)]
pub fn run_from_java<'local, F, Fut>(
    mut env: JNIEnv<'local>,
    class: JClass<'local>,
    data_dir: JString<'local>,
    start: F,
) -> jstring
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: Future<Output = Result<NativeApp, Error>>,
{
    let outcome = run(&mut env, &class, &data_dir, start);
    if let Err(message) = &outcome {
        tracing::error!(%message, "the background work failed");
    }
    match outcome {
        Ok(()) => std::ptr::null_mut(),
        Err(message) => env.new_string(message).map(JString::into_raw).unwrap_or(std::ptr::null_mut()),
    }
}

fn run<F, Fut>(env: &mut JNIEnv<'_>, class: &JClass<'_>, data_dir: &JString<'_>, start: F) -> Result<(), String>
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: Future<Output = Result<NativeApp, Error>>,
{
    let data_dir: String = env.get_string(data_dir).map_err(|error| error.to_string())?.into();
    let vm = env.get_java_vm().map_err(|error| error.to_string())?;
    // The class, from this thread: other threads' class loaders can't find the app's classes...
    let class = env.new_global_ref(class).map_err(|error| error.to_string())?;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let outcome = runtime.block_on(async move {
        let started = std::time::Instant::now();
        let native = start(PathBuf::from(data_dir)).await.map_err(|error| error.to_string())?;
        native.connect(Kotlin { vm: Arc::new(vm), class: Arc::new(class) });
        let ran = native.run_in_background().await.map_err(|error| error.to_string());
        tracing::info!(elapsed = ?started.elapsed(), "ran the app's background work");
        ran
    });
    // The queue worker's loop and the like stop with it...
    runtime.shutdown_timeout(Duration::from_secs(5));
    outcome
}

/// Native calls in the background, to `BackgroundWork.call` in Kotlin.
struct Kotlin {
    vm: Arc<JavaVM>,
    class: Arc<GlobalRef>,
}

impl laranative::Bridge for Kotlin {
    fn call(&self, function: &str, parameters: Value) -> laranative::Call {
        let (vm, class, function) = (Arc::clone(&self.vm), Arc::clone(&self.class), function.to_owned());
        Box::pin(async move {
            let name = function.clone();
            let answer = tokio::task::spawn_blocking(move || call_kotlin(&vm, &class, &name, &parameters))
                .await
                .map_err(|error| error.to_string())
                .and_then(|answer| answer);
            let answer = match answer {
                Ok(answer) => answer,
                Err(message) => {
                    return Err(laranative::Error::Native { function, code: "BRIDGE".to_owned(), message });
                }
            };
            if answer.get("unavailable").and_then(Value::as_bool) == Some(true) {
                return Err(laranative::Error::Unavailable);
            }
            if let Some(error) = answer.get("error") {
                let text = |key: &str| error.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
                return Err(laranative::Error::Native { function, code: text("code"), message: text("message") });
            }
            Ok(answer.get("result").cloned().unwrap_or(Value::Null))
        })
    }
}

/// `BackgroundRust.call(function, parameters)`: JSON in, JSON out.
fn call_kotlin(vm: &JavaVM, class: &GlobalRef, function: &str, parameters: &Value) -> Result<Value, String> {
    let mut env = vm.attach_current_thread().map_err(|error| error.to_string())?;
    let answer = ask_kotlin(&mut env, class, function, parameters);
    // A Java exception left pending would end the process when this thread goes back to Java...
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    answer
}

fn ask_kotlin(env: &mut JNIEnv<'_>, class: &GlobalRef, function: &str, parameters: &Value) -> Result<Value, String> {
    let function = env.new_string(function).map_err(|error| error.to_string())?;
    let parameters = env.new_string(parameters.to_string()).map_err(|error| error.to_string())?;
    let class: &JClass<'_> = class.as_obj().into();
    let answer = env
        .call_static_method(
            class,
            "call",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(&function), JValue::Object(&parameters)],
        )
        .and_then(|answer| answer.l())
        .map_err(|error| error.to_string())?;
    let answer: String = env.get_string(&JString::from(answer)).map_err(|error| error.to_string())?.into();
    serde_json::from_str(&answer).map_err(|error| error.to_string())
}
