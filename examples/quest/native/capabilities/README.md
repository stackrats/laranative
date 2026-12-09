# Capabilities

LaraNative's own calls need none here: the app reaches the phone through Laravel. Add a capability
file (JSON or TOML) only to let the app's pages call another Tauri plugin's commands themselves:
https://v2.tauri.app/security/capabilities/

Keep the folder, even empty. Tauri's build watches it, and when a watched folder is missing, Cargo
rebuilds the app's library on every build.
