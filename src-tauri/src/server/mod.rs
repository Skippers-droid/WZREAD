pub mod auth;
pub mod hub;
pub mod protocol;
pub mod search;
pub mod web;
pub mod ws;

use std::sync::Arc;
use std::sync::OnceLock;

use once_cell::sync::Lazy;

use crate::db::DbPool;
use crate::extension::bus::ExtensionBus;

static URL: OnceLock<String> = OnceLock::new();
static TOKEN: OnceLock<String> = OnceLock::new();
static RUNNING: OnceLock<actix_web::dev::ServerHandle> = OnceLock::new();
static CONTEXT: OnceLock<ServerCtx> = OnceLock::new();

pub struct ServerCtx {
    pub pool: DbPool,
    pub bus: Arc<ExtensionBus>,
}

pub fn context() -> Option<&'static ServerCtx> {
    CONTEXT.get()
}

pub fn hub() -> &'static hub::Hub {
    static HUB: Lazy<hub::Hub> = Lazy::new(hub::Hub::new);
    &HUB
}

tokio::task_local! {
    pub static CURRENT_CONN: Option<u64>;
}

pub fn current_conn() -> Option<u64> {
    CURRENT_CONN.try_with(|conn| *conn).ok().flatten()
}

pub fn info() -> Option<(String, String)> {
    let url = URL.get()?;
    let token = TOKEN.get()?;
    Some((url.clone(), token.clone()))
}

pub fn push_app_event(payload: serde_json::Value) {
    hub().publish(protocol::ServerFrame::push("app:event", payload));
}

pub fn start(pool: DbPool, bus: Arc<ExtensionBus>) {
    if CONTEXT.set(ServerCtx { pool, bus }).is_err() {
        return;
    }

    crate::extension::webview_bridge::set_transport(Arc::new(|frame: &str| {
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
                let _ = actix_web::rt::spawn(status_pusher());

                let factory = move || {
                    let token = ws_token.clone();
                    actix_web::App::new()
                        .app_data(actix_web::web::Data::new(token))
                        .route("/ws", actix_web::web::get().to(ws::index))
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

async fn status_pusher() {
    let mut last = String::new();
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let status = crate::suwayomi::status().await;
        let text = serde_json::to_string(&status).unwrap_or_default();
        if text != last {
            let value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
            hub().publish(protocol::ServerFrame::push("suwayomi.status", value));
            last = text;
        }
    }
}

pub fn shutdown() {
    if let Some(handle) = RUNNING.get() {
        let _ = handle.stop(false);
    }
}
