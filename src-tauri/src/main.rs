#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use base64::Engine as _;
use shopledger_core::Engine;
use std::sync::Arc;
use tauri::Manager;
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
async fn open_invoice(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<Engine>>,
    id: String,
    thermal: bool,
    token: String,
) -> Result<(), String> {
    let engine = state.inner().clone();
    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("print");
    let path =
        tauri::async_runtime::spawn_blocking(move || -> Result<std::path::PathBuf, String> {
            let response = engine
                .execute(
                    "file_read",
                    serde_json::json!({"kind":"invoice","id":id,"thermal":thermal}),
                    &token,
                )
                .map_err(|e| e.to_string())?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(response["data_base64"].as_str().unwrap_or(""))
                .map_err(|e| e.to_string())?;
            std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
            let path = cache.join(format!("{}.pdf", shopledger_core::model::id()));
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            Ok(path)
        })
        .await
        .map_err(|e| e.to_string())??;
    app.opener()
        .open_path(path.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn request(
    state: tauri::State<'_, Arc<Engine>>,
    command: String,
    payload: serde_json::Value,
    token: String,
) -> Result<serde_json::Value, String> {
    let engine = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        engine
            .execute(&command, payload, &token)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let engine = Engine::open(app.path().app_data_dir()?)?;
            let auto = engine.clone();
            std::thread::spawn(move || {
                loop {
                    if let Err(error) = auto.automatic_backup() {
                        eprintln!("Automatic backup: {error}");
                    }
                    std::thread::sleep(std::time::Duration::from_secs(60));
                }
            });
            app.manage(engine);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![request, open_invoice])
        .run(tauri::generate_context!())
        .expect("Run ShopLedger");
}
