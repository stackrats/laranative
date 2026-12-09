// The webview calls no commands of this plugin: only Rust does, through the plugin handle.
const COMMANDS: &[&str] = &[];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).android_path("android").ios_path("ios").build();
    // Where the plugin interface's Swift package is, for the app's build script
    // (`laranative_build`), which builds each plugin's Swift package against it...
    let api = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("ios-api");
    println!("cargo::rerun-if-changed=ios-api");
    println!("cargo::metadata=ios_api={}", api.display());
}
