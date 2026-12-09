//! The runtime suite (`tests/suite`), against Laravel Go: an app built with
//! `laranative.com/go/phone` and `-tags laranative_suite`, which serves the suite's routes, in its
//! library. Set `LARANATIVE_GO_LIBRARY` to it, as `scripts/check` does:
//!
//! ```sh
//! cd examples/hello-go && go build -tags laranative_suite -buildmode=c-shared -o ../../target/go/libhello-go.so ./phone
//! ```
//!
//! Skipped otherwise. A Go library starts once in a process, so this is one test.

mod suite;

use laranative_runtime::NativeApp;
use laranative_runtime::library::LibraryApp;

#[tokio::test(flavor = "multi_thread")]
async fn laravel_go_passes_the_runtime_suite() {
    let Ok(library) = std::env::var("LARANATIVE_GO_LIBRARY") else {
        eprintln!("skipped: set LARANATIVE_GO_LIBRARY to a Laravel Go app built with -tags laranative_suite");
        return;
    };
    let data = tempfile::tempdir().unwrap();

    let started = std::time::Instant::now();
    let native = NativeApp::start(LibraryApp::new(library), suite::options(data.path()))
        .await
        .expect("the Laravel Go app didn't start");
    eprintln!("started in {:?}", started.elapsed());
    assert!(data.path().join("laravel/storage/app/database.sqlite").exists(), "no SQLite database");

    suite::run(&native, data.path()).await;
}
