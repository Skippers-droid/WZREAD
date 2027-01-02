use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use once_cell::sync::Lazy;

use crate::extension::bus::ExtensionBus;

use crate::server::config::ServerConfig;

pub mod assets;
pub mod auth;
pub mod config;
pub mod hub;
pub mod media;
pub mod protocol;
pub mod router;
pub mod search;
pub mod web;
pub mod ws;

static URL: OnceLock<String> = OnceLock::new();
static TOKEN: OnceLock<String> = OnceLock::new();
static RUNNING: OnceLock<actix_web::dev::ServerHandle> = OnceLock::new();
static CONTEXT: OnceLock<ServerCtx> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);

pub struct ServerCtx {
    pub bus: Arc<ExtensionBus>,
}

pub fn context() -> Option<&'static ServerCtx> {
    CONTEXT.get()
}

pub fn hub() -> &'static hub::Hub {
    static HUB: Lazy<hub::Hub> = Lazy::new(hub::Hub::new);
    &HUB
}

pub use crate::context::CURRENT_ACCOUNT;

tokio::task_local! {
    pub static CURRENT_CONN: Option<u64>;
}

pub fn current_conn() -> Option<u64> {
    CURRENT_CONN.try_with(|conn| *conn).ok().flatten()
}

pub fn current_account() -> Option<i64> {
    crate::context::current_account()
}

pub fn info() -> Option<(String, String)> {
    let url = URL.get()?;
    let token = TOKEN.get()?;
    Some((url.clone(), token.clone()))
}

pub fn push_app_event(payload: serde_json::Value) {
    let frame = protocol::ServerFrame::push("app:event", payload);
    match current_account() {
        Some(account_id) => hub().publish_account(account_id, frame),
        None => tracing::warn!("Dropped app event without an account context"),
    }
}

pub fn install_core_hooks() {
    let _ = crate::context::set_server_info_provider(Box::new(info));
    let _ = crate::context::set_asset_resolver(Box::new(assets::resolve));
    let _ = crate::context::set_app_event_forwarder(Box::new(push_app_event));
    crate::context::set_sensitive_key_provider(Box::new(|account_id| {
        crate::accounts::sessions::sensitive_key_copy(account_id)
            .map(zeroize::Zeroizing::new)
    }));
    crate::context::set_session_revoked_hook(Box::new(|token| {
        hub().revoke_session(token);
    }));
    crate::context::set_account_unused_hook(Box::new(|account_id| {
        crate::commands::sync::stop_host_for_account(account_id);
    }));
}

fn register_extension_transport() {
    crate::context::set_extension_transport(Arc::new(|frame: &str| {
        let target = current_conn()
            .or_else(|| hub().host_conn())
            .or_else(|| hub().single_conn());
        let Some(conn_id) = target else {
            return false;
        };
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(frame) {
            if value.get("type").and_then(|v| v.as_str()) == Some("extension.request") {
                if let Some(payload) = value.get("payload") {
                    let request_id = payload
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    let extension_id = payload
                        .get("extension_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if !request_id.is_empty() {
                        hub().record_pending(request_id, conn_id, extension_id);
                    }
                }
            }
        }
        if hub().send_to_conn(conn_id, frame.to_string()) {
            return true;
        }
        if let Some(host) = hub().host_conn() {
            if host != conn_id {
                return hub().send_to_conn(host, frame.to_string());
            }
        }
        false
    }));
}

struct ServerEventSink;

impl wzsource::core::events::EventSink for ServerEventSink {
    fn emit(&self, event: &str, payload: &serde_json::Value) {
        if event == "app:event" {
            push_app_event(payload.clone());
        }
    }
}

pub fn run(config: ServerConfig) -> Result<(), String> {
    if STARTED.swap(true, Ordering::SeqCst) {
        return Err("Server already started".to_string());
    }
    if let Some(data) = config.data.clone() {
        std::fs::create_dir_all(&data)
            .map_err(|e| format!("Cannot create data directory {}: {}", data.display(), e))?;
        wzsource::core::paths::set_app_data_dir(data);
    }
    if let Err(e) = crate::accounts::init() {
        return Err(format!("Failed to initialize system database: {:#}", e));
    }
    let allowed_hosts = config.allowed_host_list();
    auth::set_allowed_hosts(allowed_hosts);

    let extensions_dir = crate::paths::extensions_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("./extensions"));
    let bus = Arc::new(ExtensionBus::new(extensions_dir, 300));
    if CONTEXT.set(ServerCtx { bus: bus.clone() }).is_err() {
        return Err("Server context already initialized".to_string());
    }
    wzsource::core::bus::set_global_bus(bus.clone());
    crate::extension::init_runtime_bridges();
    wzsource::core::bridge::set_js_bridge(Arc::new(wzsource::core::embedded::EmbeddedBridge::new()));
    wzsource::core::events::set_event_sink(Box::new(ServerEventSink));

    let generated_token = config
        .admin_token
        .as_deref()
        .map(|value| value.trim().is_empty())
        .unwrap_or(true);
    let token = if generated_token {
        auth::new_token()
    } else {
        config.admin_token.clone().unwrap_or_default()
    };
    if TOKEN.set(token.clone()).is_err() {
        return Err("Server token already initialized".to_string());
    }

    let port = config.bind.port();
    let _ = crate::accounts::system::set_host_setting(
        "web_access_enabled",
        &serde_json::json!(true),
    );
    let _ = crate::accounts::system::set_host_setting(
        "web_port",
        &serde_json::json!(port),
    );

    register_extension_transport();
    install_core_hooks();
    crate::commands::settings::apply_extension_site_policy();
    crate::commands::extensions::repositories::init_shared_jvm_bridge();
    let restored_compat = crate::commands::extensions::repositories::restore_compat_packages();
    if restored_compat > 0 {
        tracing::info!(
            "Restored {} compatibility package(s) from disk",
            restored_compat
        );
    }

    let (bound_port, handle) =
        web::serve_on(&config.bind.ip().to_string(), port, token.clone())?;
    let display_host = if config.bind.ip().is_unspecified() {
        "127.0.0.1".to_string()
    } else {
        config.bind.ip().to_string()
    };
    let url = format!("ws://{}:{}/ws", display_host, bound_port);
    let _ = URL.set(url.clone());
    let _ = RUNNING.set(handle);

    if generated_token {
        println!(
            "wzread-server listening on {} (HTTP UI: http://{}:{})",
            config.bind, display_host, bound_port
        );
        println!("Admin token: {}", token);
    } else {
        println!(
            "wzread-server listening on {} (HTTP UI: http://{}:{})",
            config.bind, display_host, bound_port
        );
    }
    Ok(())
}

pub fn start(bus: Arc<ExtensionBus>) {
    if CONTEXT.set(ServerCtx { bus }).is_err() {
        return;
    }

    register_extension_transport();

    let token = auth::new_token();
    if TOKEN.set(token.clone()).is_err() {
        return;
    }

    let ws_token = token.clone();
    let started = std::thread::Builder::new()
        .name("ws-server".to_string())
        .spawn(move || {
            let system = actix_web::rt::System::new();
            system.block_on(async move {
                let _ = actix_web::rt::spawn(library_watcher());

                let factory = move || {
                    let token = ws_token.clone();
                    actix_web::App::new()
                        .app_data(actix_web::web::Data::new(token))
                        .route("/ws", actix_web::web::get().to(ws::index))
                        .route(
                            "/api/extension-fetch",
                            actix_web::web::post().to(web::extension_fetch_api),
                        )
                        .route(
                            "/api/extension-fetch",
                            actix_web::web::method(actix_web::http::Method::OPTIONS)
                                .to(web::extension_fetch_preflight),
                        )
                        .route("/media", actix_web::web::get().to(media::index))
                };

                let server = match actix_web::HttpServer::new(factory).disable_signals().bind("127.0.0.1:0") {
                    Ok(server) => server,
                    Err(e) => {
                        tracing::warn!("WebSocket server failed to bind: {}", e);
                        return;
                    }
                };

                if let Some(addr) = server.addrs().first() {
                    let url = format!("ws://{}/ws", addr);
                    if URL.set(url.clone()).is_ok() {
                        tracing::info!("WebSocket server listening at {} (GET /ws)", url);
                    }
                }

                let running = server.run();
                if RUNNING.set(running.handle()).is_ok() {
                    let _ = running.await;
                }
            });
        });

    if started.is_err() {
        tracing::warn!("WebSocket server thread could not start");
    }
}

fn library_signature(root: &std::path::Path, depth: u32) -> String {
    let mut entries: Vec<String> = Vec::new();
    collect_library_entries(root, "", 0, depth, &mut entries);
    entries.sort();
    entries.join("|")
}

fn collect_library_entries(
    path: &std::path::Path,
    prefix: &str,
    level: u32,
    max_depth: u32,
    out: &mut Vec<String>,
) {
    if level > max_depth {
        return;
    }
    let Ok(read) = std::fs::read_dir(path) else {
        return;
    };
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let relative = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", prefix, name)
        };
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_dir() {
            collect_library_entries(&entry.path(), &relative, level + 1, max_depth, out);
        } else {
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|value| value.as_secs())
                .unwrap_or(0);
            out.push(format!("{}:{}:{}", relative, modified, metadata.len()));
        }
    }
}

async fn library_watcher() {
    let mut signatures: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        for ctx in crate::accounts::sessions::active_contexts() {
            let Ok(root) = crate::db::pool::account_dir(ctx.account_id) else {
                continue;
            };
            let library_root = root.join("library");
            let signature = library_signature(&library_root, 4);
            if signatures.get(&ctx.account_id).map(|known| *known == signature).unwrap_or(false) {
                continue;
            }
            signatures.insert(ctx.account_id, signature);
            let account_id = ctx.account_id;
            let pool = ctx.pool.clone();
            let root = root.clone();
            crate::context::CURRENT_ACCOUNT
                .scope(account_id, async move {
                    let scanned = match crate::db::DbConn::get(&pool) {
                        Ok(conn) => {
                            crate::commands::library_scan::scan_library_at(&root, &conn)
                        }
                        Err(_) => 0,
                    };
                    if scanned == 0 {
                        return;
                    }
                    match crate::commands::events::comics_event::library_payload(&pool) {
                        Ok(payload) => {
                            push_app_event(serde_json::json!({
                                "jsonrpc": "2.0",
                                "method": "library.updated",
                                "params": payload,
                            }));
                            tracing::info!(
                                "Library watcher ingested {} items for account {}",
                                scanned,
                                account_id
                            );
                        }
                        Err(error) => tracing::warn!(
                            "Library watcher payload failed for account {}: {}",
                            account_id,
                            error
                        ),
                    }
                })
                .await;
        }
    }
}

pub fn shutdown() {
    if let Some(handle) = RUNNING.get() {
        let _ = handle.stop(false);
    }
}