//! The dev server: serves the Laravel Go app on this computer's network, for LaraNative Dev, and
//! prints the QR code it scans. The app runs in this process, built for this computer.

laranative_runtime::dev_main!(laranative_runtime::built_library!());
