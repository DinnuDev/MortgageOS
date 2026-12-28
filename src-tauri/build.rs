fn main() {
    // Only this one command exists, and only the main window may call it.
    let commands = tauri_build::AppManifest::new().commands(&["call"]);
    if let Err(e) = tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands)) {
        panic!("{e:#}");
    }
}
