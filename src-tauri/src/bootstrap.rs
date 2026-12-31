use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use tauri::Manager;

use crate::extension::bus::{start_update_check_task, ExtensionBus};
use crate::webview_bridge::{set_app_handle, WebviewBridge};

#[cfg(target_os = "android")]
fn android_external_data_dir() -> Option<PathBuf> {
    crate::android_jni::external_data_dir()
}

fn allow_local_media_dir(app: &tauri::App, dir: &std::path::Path) {
    use tauri::Manager;
    let _ = app.asset_protocol_scope().allow_directory(dir, true);
}

fn start_sync_bus() {
    tauri::async_runtime::spawn(async move {
        tracing::info!("Background sync bus started");
        loop {
            tokio::time::sleep(tokio::time::Duration::from_secs(300)).await;
        }
    });
}

pub fn install_panic_hook() {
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

        let Some(log_dir) = crate::paths::log_dir() else {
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

pub fn init_logging(log_dir: Option<PathBuf>) -> Option<PathBuf> {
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

pub fn setup(app: &mut tauri::App) -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    {
        if let Some(dir) = crate::paths::ensure_default_data_dir() {
            tracing::info!("Default data directory: {:?}", dir);
            allow_local_media_dir(app, &dir);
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
        crate::paths::set_app_data_dir(public_dir.clone());
        allow_local_media_dir(app, &public_dir);
        allow_local_media_dir(app, &app_data_dir);
        tracing::info!("App data directory: {:?}", crate::paths::app_data_dir());

        init_logging(crate::paths::log_dir());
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
        crate::accounts::sessions::sensitive_key_copy(account_id).map(zeroize::Zeroizing::new)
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
        let builder = match tauri::WebviewWindowBuilder::from_config(app, main_config) {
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
                let retryable = message.contains("0x800700AA") || message.contains("in use");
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

    if let Ok(db_path) = crate::db::pool::get_db_path() {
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
                let conn = crate::db::DbConn::get(&ctx.pool).ok()?;
                crate::services::SettingsService::get_setting::<bool>(&conn, "suwayomi_enabled")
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
            let unloaded =
                wzsource::runtime::registry().unload_idle(std::time::Duration::from_secs(600));
            if unloaded > 0 {
                tracing::info!("Unloaded {} idle source engine contexts", unloaded);
            }
            #[cfg(not(target_os = "android"))]
            {
                let idle = wzsource::runtime::registry()
                    .idle_for(wzsource::runtime::EngineKind::Tachiyomi);
                if idle
                    .map(|d| d > std::time::Duration::from_secs(1800))
                    .unwrap_or(false)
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
}
