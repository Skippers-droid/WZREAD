pub use wzread_core::{
    accounts, commands, db, extension, http_client, models, suwayomi, sync,
};
pub use wzread_server as server;

pub mod commands_bridge;
pub mod paths;
pub mod services;
pub mod webview_bridge;

#[cfg(target_os = "android")]
pub mod android_jni;

use crate::commands_bridge::{
    activate_theme_pack, deactivate_theme_pack, events, export_logs_to_downloads,
    finish_onboarding, get_app_state, get_auto_update_enabled, get_default_storage_dir,
    get_episode_streams, get_log_dir, get_novel_chapter, get_setting, get_storage_dir,
    list_custom_themes, list_log_files, pick_storage_folder, pick_theme_folder, platform,
    read_text_file, save_initial_settings, save_text_to_downloads, scan_library,
    server_info, set_auto_update_enabled_cmd, set_setting, set_storage_dir, speech,
    suwayomi_status_ipc, sync_connect, sync_start_host, sync_status, sync_stop_host,
    theme_safe_mode, translate_text, wipe_database_command,
};

use crate::extension::bus::{start_update_check_task, ExtensionBus};
use crate::webview_bridge::{set_app_handle, WebviewBridge};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{generate_context, Builder, Manager, WebviewWindowBuilder};
use tracing_subscriber;

use wzsource::http_proxy::cloudflare_store_cookies as store_cf_cookies;

#[cfg(target_os = "android")]
fn android_external_data_dir() -> Option<PathBuf> {
    crate::android_jni::external_data_dir()
}

pub fn push_app_event(payload: serde_json::Value) {
    crate::server::push_app_event(payload);
}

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

fn start_sync_bus() {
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
                        theme_safe_mode,
                        activate_theme_pack,
                        deactivate_theme_pack,
                        speech,
            wipe_database_command,
            save_text_to_downloads,
            export_logs_to_downloads,
            get_app_state,
            save_initial_settings,
            finish_onboarding,
            suwayomi_status_ipc,
            server_info,
            get_setting,
            set_setting,
            extension_fetch,
            install_paperback_source,
            sync_status,
            sync_start_host,
            sync_stop_host,
            sync_connect,
            cloudflare_open_challenge,
            cloudflare_close_challenge,
            cloudflare_store_cookies,
            cloudflare_get_cookies,
            get_log_dir,
            list_log_files,
            scan_library,
            get_auto_update_enabled,
            set_auto_update_enabled_cmd,
            accounts_list,
            accounts_session_valid,
            accounts_create,
            accounts_unlock,
            accounts_set_avatar,
            accounts_local,
            mangabaka_feed,
            mangabaka_search,
            media_server_status,
            media_server_save,
            media_server_install,
            jellyfin_test,
            translate_text,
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
                let public_dir = android_external_data_dir().unwrap_or_else(|| app_data_dir.clone());
                std::fs::create_dir_all(&public_dir).map_err(|e| {
                    format!(
                        "cannot create app data directory {}: {e}",
                        public_dir.display()
                    )
                })?;
                paths::set_app_data_dir(public_dir.clone());
                tracing::info!("App data directory: {:?}", paths::app_data_dir());

                init_logging(paths::log_dir());
            }

            let app_handle = app.handle().clone();
            set_app_handle(app_handle.clone());

            let bridge = Arc::new(WebviewBridge::new(app_handle.clone()));
            bridge.start_listener();
            crate::webview_bridge::set_webview_bridge(bridge);
            wzread_core::context::set_extension_response_handler(Box::new(|id, payload| {
                crate::webview_bridge::dispatch_response(id, payload);
            }));
            #[cfg(target_os = "android")]
            wzread_core::context::set_download_saver(Box::new(|filename, text| {
                crate::android_jni::save_to_downloads(filename, text)
            }));

            if let Err(e) = crate::accounts::init() {
                return Err(format!("Failed to initialize system database: {:#}", e));
            }
            wzread_core::context::set_sensitive_key_provider(Box::new(|account_id| {
                crate::accounts::sessions::sensitive_key_copy(account_id)
                    .map(zeroize::Zeroizing::new)
            }));
            wzread_core::context::set_session_revoked_hook(Box::new(|token| {
                crate::server::hub().revoke_session(token);
            }));
            wzread_core::context::set_account_unused_hook(Box::new(|account_id| {
                crate::commands::sync::stop_host_for_account(account_id);
            }));
            let _ = wzread_core::context::set_server_info_provider(Box::new(wzread_server::info));
            wzread_core::context::set_app_event_forwarder(Box::new(|payload| {
                use tauri::Emitter;
                if let Some(app) = crate::webview_bridge::get_app_handle() {
                    let _ = app.emit("app:event", payload.clone());
                }
                crate::push_app_event(payload);
            }));
            wzread_core::context::set_asset_resolver(Box::new(|path| {
                let app = crate::webview_bridge::get_app_handle()?;
                let resolver = app.asset_resolver();
                if !path.is_empty() {
                    if let Some(asset) = resolver.get(path.to_string()) {
                        return Some((asset.mime_type.to_string(), asset.bytes.to_vec()));
                    }
                }
                resolver
                    .get("index.html".to_string())
                    .map(|asset| (asset.mime_type.to_string(), asset.bytes.to_vec()))
            }));
            crate::commands::settings::apply_extension_site_policy();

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

            let bus = app.state::<Arc<ExtensionBus>>().inner().clone();
            wzsource::bus::set_global_bus(bus.clone());
            start_sync_bus();
            start_update_check_task(bus.clone());
            crate::commands::extension_update::start_auto_update_task();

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
                let suwayomi_enabled = crate::accounts::sessions::active_contexts()
                    .into_iter()
                    .find_map(|ctx| {
                        let conn = db::DbConn::get(&ctx.pool).ok()?;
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
                    tracing::info!("Suwayomi runtime enabled; starting the sidecar automatically");
                    crate::suwayomi::start();
                } else {
                    tracing::info!("Suwayomi runtime disabled by setting — sidecar will not start");
                }
            }
            crate::extension::init_runtime_bridges();
            tauri::async_runtime::spawn(async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    let unloaded = wzsource::runtime::registry()
                        .unload_idle(std::time::Duration::from_secs(600));
                    if unloaded > 0 {
                        tracing::info!("Unloaded {} idle source engine contexts", unloaded);
                    }
                    #[cfg(not(target_os = "android"))]
                    {
                        let idle = wzsource::runtime::registry()
                            .idle_for(wzsource::runtime::EngineKind::Tachiyomi);
                        if idle.map(|d| d > std::time::Duration::from_secs(1800)).unwrap_or(false)
                            && crate::suwayomi::is_running().await
                        {
                            crate::suwayomi::shutdown();
                            wzsource::runtime::registry().unload_idle(std::time::Duration::ZERO);
                            tracing::info!("Stopped idle Suwayomi JVM after 30 minutes of inactivity");
                        }
                    }
                }
            });

            crate::server::start(bus.clone());

                        #[cfg(not(target_os = "android"))]
                        {
                        let web_enabled = crate::accounts::system::get_host_setting_bool("web_access_enabled");
                        let web_port = crate::accounts::system::get_host_setting_u16("web_port")
                            .unwrap_or(crate::server::web::DEFAULT_WEB_PORT);
                        if web_enabled {
                            if let Err(e) = crate::server::web::apply(true, web_port) {
                                tracing::warn!("Web access server failed to start: {}", e);
                            }
                        }
                        }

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
async fn accounts_session_valid(session: String) -> Result<bool, String> {
    Ok(crate::accounts::session_account_id(&session).is_some())
}

#[tauri::command]
async fn extension_fetch(
    id: String,
    extension_id: String,
    url: String,
    opts: Option<wzsource::http_proxy::FetchOpts>,
) -> Result<wzsource::http_proxy::FetchResult, wzsource::http_proxy::FetchError> {
    wzsource::http_proxy::extension_fetch(id, extension_id, url, opts)
}


#[tauri::command]
async fn install_paperback_source(
    session: Option<String>,
    registry_url: String,
    source_id: String,
    confirm: Option<bool>,
) -> Result<serde_json::Value, String> {
    crate::commands::extension::install_paperback_source_command(
        session,
        registry_url,
        source_id,
        confirm,
    )
    .await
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
    wzsource::http_proxy::cloudflare_get_cookies(extension_id, domain)
        .map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
async fn accounts_list() -> Result<serde_json::Value, String> {
    crate::commands::accounts::accounts_list()
}

#[tauri::command(rename_all = "snake_case")]
async fn accounts_create(
    name: String,
    password: String,
    avatar: String,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::commands::accounts::accounts_create(&name, &password, &avatar, None)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command(rename_all = "snake_case")]
async fn accounts_unlock(
    id: i64,
    password: String,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::commands::accounts::accounts_unlock(id, &password, None)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command(rename_all = "snake_case")]
async fn accounts_set_avatar(
    session: String,
    data_base64: String,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::commands::accounts::accounts_set_avatar(&session, &data_base64)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command(rename_all = "snake_case")]
async fn media_server_status(session: Option<String>) -> Result<serde_json::Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    crate::commands::extensions::media_server::media_server_status(&pool).await
}

#[tauri::command(rename_all = "snake_case")]
async fn media_server_save(
    session: Option<String>,
    provider: String,
    jellyfin_url: Option<String>,
    jellyfin_api_key: Option<String>,
) -> Result<serde_json::Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    crate::commands::extensions::media_server::media_server_save(
        &pool,
        &provider,
        jellyfin_url.as_deref().unwrap_or_default(),
        jellyfin_api_key.as_deref().unwrap_or_default(),
    )
}

#[tauri::command(rename_all = "snake_case")]
async fn media_server_install(
    session: Option<String>,
    extension_id: String,
) -> Result<serde_json::Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let installed = tokio::task::spawn_blocking(move || {
        crate::commands::extensions::media_server::install_builtin(&pool, &extension_id)
    })
    .await
    .map_err(|e| e.to_string())??;
    crate::extension::ExtensionHandler::invalidate().await;
    Ok(installed)
}

#[tauri::command(rename_all = "snake_case")]
async fn jellyfin_test(
    session: Option<String>,
    url: String,
    api_key: Option<String>,
) -> Result<serde_json::Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    crate::commands::extensions::media_server::jellyfin_test(
        &pool,
        &url,
        api_key.as_deref().unwrap_or_default(),
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn mangabaka_feed(
    kind: String,
    section: String,
    page: Option<i64>,
    limit: Option<i64>,
) -> Result<serde_json::Value, String> {
    crate::sync::tracker::api::mangabaka_feed(&kind, &section, page, limit).await
}

#[tauri::command(rename_all = "snake_case")]
async fn mangabaka_search(
    query: String,
    kind: String,
    page: Option<i64>,
    limit: Option<i64>,
) -> Result<serde_json::Value, String> {
    crate::sync::tracker::api::mangabaka_search(&query, &kind, page, limit).await
}

#[tauri::command(rename_all = "snake_case")]
async fn accounts_local() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(crate::accounts::local_session)
        .await
        .map_err(|e| e.to_string())?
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