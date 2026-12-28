#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! The desktop shell: one window and one command. Everything else happens in `mortgage-app`.
use mortgage_app::App;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{Manager, State};

struct Core(Arc<Mutex<App>>);

#[tauri::command]
async fn call(core: State<'_, Core>, op: String, args: Value) -> Result<Value, String> {
    let core = core.0.clone();
    // Key derivation and disk work stay off the window's thread.
    let done = tauri::async_runtime::spawn_blocking(move || {
        let mut app = core.lock().unwrap_or_else(PoisonError::into_inner);
        mortgage_app::invoke(&mut app, &op, args)
    });
    Ok(done.await.unwrap_or_else(|_| json!({ "ok": false, "error": "Something went wrong and nothing was saved. Try again." })))
}

fn main() {
    let run = tauri::Builder::default()
        // Two copies writing to one workspace would be unsafe, so a second start brings the first to the front.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_local_data_dir()?;
            app.manage(Core(Arc::new(Mutex::new(App::new(dir)))));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![call])
        .run(tauri::generate_context!());
    if let Err(e) = run {
        eprintln!("MortgageOS could not start: {e}");
        std::process::exit(1);
    }
}
