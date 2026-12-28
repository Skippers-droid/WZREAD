pub mod commands;
pub mod db;
pub mod extension;
pub mod http_client;
pub mod models;
pub mod paths;
#[cfg(not(target_os = "android"))]
pub mod server;
pub mod services;
pub mod suwayomi;
pub mod sync;

use commands::database::wipe_database_command;
use commands::database::{get_log_dir, list_log_files};
use commands::events::events;
use commands::extension::{get_episode_streams, get_novel_chapter};
use commands::settings::{
    finish_onboarding, get_app_state, get_setting, save_initial_settings, server_info, set_setting,
    suwayomi_status_ipc,
};
use commands::storage::{
    get_default_storage_dir, get_storage_dir, pick_storage_folder, platform, read_text_file,
    set_storage_dir,
};
use commands::library_scan::scan_library;
use commands::extension_update::{get_auto_update_enabled, set_auto_update_enabled_cmd};
use commands::theme::{list_custom_themes, pick_theme_folder};
use commands::tts::speech;
use commands::sync::{
    sync_apply, sync_close_session, sync_discover, sync_pair, sync_preview, sync_start_host,
    sync_status, sync_stop_host,
};

use extension::bus::{start_update_check_task, ExtensionBus};
use extension::http_proxy::extension_fetch;
use extension::set_app_handle;
use extension::webview_bridge::WebviewBridge;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{generate_context, Builder, Manager, WebviewWindowBuilder};
use tracing_subscriber;

use wzread_extension::http_proxy::cloudflare_store_cookies as store_cf_cookies;
use wzread_extension::{__cmd__extension_fetch, __tauri_command_name_extension_fetch};

fn install_panic_hook() {
    std::panic::set_hook(Box::new(move |info| {
        let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let thread_name = std::thread::current()
            .name()
            .unwrap_or("unknown")
            .to_string();

        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            s.to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "<non-string panic payload>".to_string()
        };

        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());

        let entry = format!(
            "\n========================================\n[{}] CRASH/PANIC on thread '{}'\nLocation: {}\nPayload: {}\n========================================\n",
            timestamp, thread_name, location, payload
        );

        eprintln!("{}", entry);

        let Some(log_dir) = paths::log_dir() else {
            return;
        };
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_dir.join("crash.log"))
        {
            let _ = file.write_all(entry.as_bytes());
            let _ = file.write_all(b"\n");
        }
    }));
}

fn start_sync_bus(_pool: db::DbPool) {
    tauri::async_runtime::spawn(async move {
        tracing::info!("Background sync bus started");
        loop {
            tokio::time::sleep(tokio::time::Duration::from_secs(300)).await;
        }
    });
}

fn show_startup_error(app: &tauri::App, message: &str) {
    tracing::error!("Startup failed: {}", message);
    eprintln!("WZRead startup failed: {}", message);

    let detail = serde_json::to_string(message)
        .unwrap_or_else(|_| "\"Unknown startup error\"".to_string());

    let builder = WebviewWindowBuilder::new(
        app,
        "main",
        tauri::WebviewUrl::App("startup-error.html".into()),
    )
    .title("WZRead startup error")
    .inner_size(800.0, 600.0)
    .initialization_script(&format!(
        "window.__WZREAD_STARTUP_ERROR__ = {};",
        detail
    ))
    .initialization_script(
        "window.addEventListener('DOMContentLoaded', function () { if (window.renderStartupError) { window.renderStartupError(); } });",
    );

    match builder.build() {
        Ok(window) => {
            let _ = window.eval("if (window.renderStartupError) { window.renderStartupError(); }");
        }
        Err(err) => {
            tracing::error!("Failed to show startup error page: {}", err);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    install_panic_hook();

    #[cfg(not(target_os = "android"))]
    {
        let _ = paths::ensure_default_data_dir();
        let log_file = init_logging(paths::log_dir());
        tracing::info!("Starting WzReadRust application");
        match log_file {
            Some(log_file) => tracing::info!("Log file located at: {:?}", log_file),
            None => tracing::info!("Logging to stderr (app data directory not resolved)"),
        }
    }
    #[cfg(target_os = "android")]
    let log_file: Option<PathBuf> = None;

    let extensions_dir = paths::extensions_dir().unwrap_or_else(PathBuf::new);

    let extension_bus = Arc::new(ExtensionBus::new(extensions_dir, 300));

    let builder = Builder::default()
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .manage(extension_bus);

#[cfg(not(target_os = "android"))]
let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());

    let app = builder
        .invoke_handler(tauri::generate_handler![
            events,
            get_novel_chapter,
            get_episode_streams,
            get_storage_dir,
            get_default_storage_dir,
            platform,
            set_storage_dir,
            pick_storage_folder,
            read_text_file,
            pick_theme_folder,
            list_custom_themes,
            speech,
            wipe_database_command,
            get_app_state,
            save_initial_settings,
            finish_onboarding,
            suwayomi_status_ipc,
            server_info,
            get_setting,
            set_setting,
            extension_fetch,
            sync_status,
            sync_start_host,
            sync_stop_host,
            sync_discover,
            sync_pair,
            sync_preview,
            sync_apply,
            sync_close_session,
            cloudflare_open_challenge,
            cloudflare_close_challenge,
            cloudflare_store_cookies,
            cloudflare_get_cookies,
            get_log_dir,
            list_log_files,
            scan_library,
            get_auto_update_enabled,
            set_auto_update_enabled_cmd,
        ])
        .setup(move |app| {
            let setup_result: Result<(), String> = (|| {
            #[cfg(not(target_os = "android"))]
            {
                if let Some(dir) = paths::ensure_default_data_dir() {
                    tracing::info!("Default data directory: {:?}", dir);
                }
            }
            #[cfg(target_os = "android")]
            {
                let app_data_dir = app
                    .path()
                    .app_local_data_dir()
                    .map_err(|e| format!("app data directory unavailable: {e}"))?;
                std::fs::create_dir_all(&app_data_dir).map_err(|e| {
                    format!(
                        "cannot create app data directory {}: {e}",
                        app_data_dir.display()
                    )
                })?;
                paths::set_app_data_dir(app_data_dir.clone());
                tracing::info!("App data directory: {:?}", paths::app_data_dir());

                init_logging(paths::log_dir());
            }

            let app_handle = app.handle().clone();
            set_app_handle(app_handle.clone());

            let bridge = Arc::new(WebviewBridge::new(app_handle.clone()));
            bridge.start_listener();
            crate::extension::webview_bridge::set_webview_bridge(bridge);

            let pool = match db::init_pool() {
                Ok(pool) => pool,
                Err(e) => {
                    return Err(format!("Failed to initialize database: {:#}", e));
                }
            };
            if let Ok(conn) = db::DbConn::get(&pool) {
                commands::settings::apply_extension_site_policy(&conn);
            }
            app.manage(pool);

            let main_config = &app.config().app.windows[0];

            let local_data_dir = app
                .path()
                .app_local_data_dir()
                .map_err(|e| format!("app data directory unavailable: {e}"))?;
            let data_dir = local_data_dir.join("webview");
            std::fs::create_dir_all(&data_dir).map_err(|e| {
                format!(
                    "cannot create webview data directory {}: {e}",
                    data_dir.display()
                )
            })?;

            let mut window = None;
            let mut last_error = None;
            for attempt in 0..5 {
                if attempt > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(500 * attempt));
                }
                let builder = match WebviewWindowBuilder::from_config(app, main_config) {
                    Ok(builder) => builder,
                    Err(err) => {
                        last_error = Some(err.to_string());
                        break;
                    }
                };
                match builder.data_directory(data_dir.clone()).build() {
                    Ok(built) => {
                        window = Some(built);
                        break;
                    }
                    Err(err) => {
                        let message = err.to_string();
                        tracing::warn!(
                            "Window creation attempt {}/5 failed: {}",
                            attempt + 1,
                            message
                        );
                        let retryable =
                            message.contains("0x800700AA") || message.contains("in use");
                        last_error = Some(message);
                        if !retryable {
                            break;
                        }
                    }
                }
            }

            if window.is_none() {
                let detail = last_error.unwrap_or_else(|| "unknown error".to_string());
                let message = format!(
                    "WZRead could not start because another application is currently using WebView2 (for example Windows Search).\n\nDetails: {}\n\nClose the other application and start WZRead again.",
                    detail
                );
                return Err(message);
            }

            #[cfg(debug_assertions)]
            if let Some(window) = &window {
                window.open_devtools();
            }

            let pool = app.state::<db::DbPool>().inner().clone();
            let bus = app.state::<Arc<ExtensionBus>>().inner().clone();
            start_sync_bus(pool.clone());
            start_update_check_task(pool.clone(), bus.clone());
            crate::commands::extension_update::start_auto_update_task(pool.clone());

            if let Ok(db_path) = db::pool::get_db_path() {
                let key_dir = db_path
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("."));
                crate::sync::tracker::service::init_paths(db_path, key_dir);
            } else {
                tracing::warn!("Tracker storage not initialised: database path unavailable");
            }

            #[cfg(not(target_os = "android"))]
            {
                let suwayomi_enabled = db::DbConn::get(&pool)
                    .ok()
                    .and_then(|conn| {
                        crate::services::SettingsService::get_setting::<bool>(
                            &conn,
                            "suwayomi_enabled",
                        )
                        .ok()
                        .flatten()
                    })
                    .unwrap_or(true);
                crate::suwayomi::set_runtime_enabled(suwayomi_enabled);
                if suwayomi_enabled {
                    crate::suwayomi::start();
                    tauri::async_runtime::spawn(async {
                        for _ in 0..90 {
                            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                            if crate::suwayomi::is_running().await {
                                if let Some(client) = crate::suwayomi::client().await {
                                    match client.trigger_global_update().await {
                                        Ok(_) => tracing::info!("Suwayomi global library update queued"),
                                        Err(e) => {
                                            tracing::warn!("Suwayomi global update failed: {}", e)
                                        }
                                    }
                                }
                                return;
                            }
                        }
                        tracing::warn!("Suwayomi never became ready; skipped global library update");
                    });
                } else {
                    tracing::info!("Suwayomi runtime disabled by setting — sidecar will not start");
                }
            }

            #[cfg(not(target_os = "android"))]
            crate::server::start(pool.clone(), bus.clone());

            Ok(())
            })();
            if let Err(message) = setup_result {
                show_startup_error(app, &message);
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
                #[cfg(not(target_os = "android"))]
                crate::server::shutdown();
            }
            tauri::RunEvent::Exit { .. } => {
                #[cfg(not(target_os = "android"))]
                crate::suwayomi::shutdown();
                #[cfg(not(target_os = "android"))]
                crate::server::shutdown();
            }
            _ => {}
        }
    });
}

fn init_logging(log_dir: Option<PathBuf>) -> Option<PathBuf> {
    let verbose = std::env::var("WZREAD_VERBOSE")
        .map(|v| v == "1" || v == "true" || v == "debug" || v == "trace")
        .unwrap_or(false);
    let max_level = if verbose {
        tracing::Level::TRACE
    } else {
        tracing::Level::INFO
    };

    let log_dir = match log_dir {
        Some(log_dir) => log_dir,
        None => {
            set_subscriber(std::io::stderr, max_level);
            return None;
        }
    };

    if let Err(e) = std::fs::create_dir_all(&log_dir) {
        eprintln!(
            "Warning: could not create log directory {}: {} — logging to stderr",
            log_dir.display(),
            e
        );
    }

    let log_file = log_dir.join("wzread.log");
    rotate_log_if_needed(&log_file);
    match File::create(&log_file) {
        Ok(file) => {
            set_subscriber(file, max_level);
            Some(log_file)
        }
        Err(e) => {
            eprintln!(
                "Warning: could not create log file {}: {} — logging to stderr",
                log_file.display(),
                e
            );
            set_subscriber(std::io::stderr, max_level);
            None
        }
    }
}

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

fn rotate_log_if_needed(log_file: &PathBuf) {
    let Ok(metadata) = std::fs::metadata(log_file) else {
        return;
    };
    if metadata.len() < MAX_LOG_BYTES {
        return;
    }
    let rotated = log_file.with_extension(format!(
        "wzread.{}.log",
        chrono::Local::now().format("%Y%m%d_%H%M%S")
    ));
    let _ = std::fs::rename(log_file, &rotated);
    tracing::info!("Rotated log file to {:?}", rotated);
}

fn set_subscriber<W>(writer: W, max_level: tracing::Level)
where
    W: for<'writer> tracing_subscriber::fmt::writer::MakeWriter<'writer> + Send + Sync + 'static,
{
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(max_level)
        .with_target(false)
        .with_thread_ids(true)
        .with_thread_names(true)
        .with_writer(writer)
        .finish();
    let _ = tracing::subscriber::set_global_default(subscriber);
}

#[tauri::command]
async fn cloudflare_store_cookies(
    extension_id: String,
    domain: String,
    cookies: Vec<String>,
) -> Result<(), String> {
    store_cf_cookies(extension_id, domain, cookies)
}

#[tauri::command]
async fn cloudflare_get_cookies(
    extension_id: String,
    domain: String,
) -> Result<Vec<String>, String> {
    wzread_extension::http_proxy::cloudflare_get_cookies(extension_id, domain)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cloudflare_open_challenge(url: String, app: tauri::AppHandle) -> Result<(), String> {
    let challenge_url = format!(
        "cloudflare-challenge.html?url={}",
        urlencoding::encode(&url)
    );
    let window = tauri::WebviewWindowBuilder::new(
        &app,
        "cloudflare-challenge",
        tauri::WebviewUrl::App(challenge_url.into()),
    )
    .title("Cloudflare Challenge")
    .inner_size(900.0, 700.0)
    .build()
    .map_err(|e| e.to_string())?;
    window.show().map_err(|e| e.to_string())?;
    window.set_focus().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn cloudflare_close_challenge(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("cloudflare-challenge") {
        window.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}
