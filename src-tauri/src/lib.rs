pub use wzread_core::{accounts, commands, db, extension, http_client, models, suwayomi, sync};
pub use wzread_server as server;

pub mod bootstrap;
pub mod native;
pub mod paths;
pub mod services;
pub mod webview_bridge;
pub mod window;

#[cfg(target_os = "android")]
pub mod android_jni;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{generate_context, Builder};

use crate::extension::bus::ExtensionBus;

pub fn push_app_event(payload: serde_json::Value) {
    crate::server::push_app_event(payload);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    bootstrap::install_panic_hook();

    #[cfg(not(target_os = "android"))]
    {
        let _ = paths::ensure_default_data_dir();
        let log_file = bootstrap::init_logging(paths::log_dir());
        tracing::info!("Starting WzReadRust application");
        match log_file {
            Some(log_file) => tracing::info!("Log file located at: {:?}", log_file),
            None => tracing::info!("Logging to stderr (app data directory not resolved)"),
        }
    }
    #[cfg(target_os = "android")]
    let _log_file: Option<PathBuf> = None;

    let extensions_dir = paths::extensions_dir().unwrap_or_else(PathBuf::new);

    let extension_bus = Arc::new(ExtensionBus::new(extensions_dir, 300));

    let builder = Builder::default()
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .register_uri_scheme_protocol("theme", |_ctx, request| {
            let method = request.method().as_str().to_string();
            let path = request.uri().path().to_string();
            let response = wzread_core::theme::serve_theme_pack(&method, &path);
            tauri::http::Response::builder()
                .status(response.status)
                .header("Content-Type", response.content_type)
                .header("Content-Security-Policy", wzread_core::theme::FRAME_CSP)
                .header("Access-Control-Allow-Origin", "*")
                .header("Cache-Control", "no-store")
                .header("X-Content-Type-Options", "nosniff")
                .body(response.body)
                .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
        })
        .manage(extension_bus);

    #[cfg(not(target_os = "android"))]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());

    let app = builder
        .invoke_handler(tauri::generate_handler![
            native::events,
            native::server_info,
            native::pick_storage_folder,
            native::pick_theme_folder,
            native::read_text_file,
            native::read_file_base64,
            native::save_text_to_downloads,
            native::export_logs_to_downloads,
            native::speech,
            native::extension_fetch,
            native::cloudflare_open_challenge,
            native::cloudflare_close_challenge,
            native::accounts_set_avatar,
        ])
        .setup(|app| {
            if let Err(message) = bootstrap::setup(app) {
                window::show_startup_error(app, &message);
            }
            Ok(())
        })
        .build(generate_context!())
        .expect("error while building tauri application");

    app.run(|_handle, event| {
        match event {
            tauri::RunEvent::ExitRequested { .. } => {
                #[cfg(not(target_os = "android"))]
                crate::suwayomi::shutdown();
                crate::server::shutdown();
            }
            tauri::RunEvent::Exit { .. } => {
                #[cfg(not(target_os = "android"))]
                crate::suwayomi::shutdown();
                crate::server::shutdown();
            }
            _ => {}
        }
    });
}
