use once_cell::sync::OnceCell;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Listener};
use tokio::sync::oneshot;
use tracing::{info, warn};

use wzsource::bridge::{set_js_bridge, JsBridge};

static WEBVIEW_BRIDGE: OnceCell<Arc<WebviewBridge>> = OnceCell::new();
static APP_HANDLE: OnceCell<AppHandle> = OnceCell::new();

struct TauriEventSink(AppHandle);

impl wzsource::events::EventSink for TauriEventSink {
    fn emit(&self, event: &str, payload: &Value) {
        let _ = self.0.emit(event, payload.clone());
    }
}

pub fn set_app_handle(app: AppHandle) {
    let _ = APP_HANDLE.set(app.clone());
    wzsource::events::set_event_sink(Box::new(TauriEventSink(app)));
}

pub fn get_app_handle() -> Option<&'static AppHandle> {
    APP_HANDLE.get()
}

pub fn set_webview_bridge(bridge: Arc<WebviewBridge>) {
    if WEBVIEW_BRIDGE.set(bridge).is_ok() {
        if let Some(bridge) = WEBVIEW_BRIDGE.get() {
            set_js_bridge(bridge.clone());
        }
    }
}

pub fn dispatch_response(id: String, payload: Value) {
    let Some(bridge) = WEBVIEW_BRIDGE.get() else {
        return;
    };
    let response = if let Some(error) = payload.get("error").and_then(|e| e.as_str()) {
        json!({ "error": error })
    } else {
        json!({ "result": payload.get("result").cloned().unwrap_or(Value::Null) })
    };
    let pending = bridge.pending.clone();
    tauri::async_runtime::spawn(async move {
        let mut map = pending.lock().await;
        if let Some(tx) = map.remove(&id) {
            let _ = tx.send(response);
        }
    });
}

pub fn transport_active() -> bool {
    wzread_core::context::extension_transport().is_some()
}

pub fn get_webview_bridge() -> Option<&'static Arc<WebviewBridge>> {
    WEBVIEW_BRIDGE.get()
}

pub struct WebviewBridge {
    pending: Arc<tokio::sync::Mutex<HashMap<String, oneshot::Sender<Value>>>>,
    app_handle: AppHandle,
}

impl WebviewBridge {
    pub fn new(app_handle: AppHandle) -> Self {
        Self {
            pending: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            app_handle,
        }
    }

    pub fn start_listener(&self) {
        let pending = self.pending.clone();

        self.app_handle.listen("extension:response", move |event| {
            let payload: Value = match serde_json::from_str(event.payload()) {
                Ok(v) => v,
                Err(e) => {
                    warn!("[WebviewBridge] Failed to parse response: {}", e);
                    return;
                }
            };

            let id = match payload.get("id").and_then(|v| v.as_str()) {
                Some(id) => id.to_string(),
                None => {
                    warn!("[WebviewBridge] Response missing id: {}", payload);
                    return;
                }
            };

            let response = if let Some(error) = payload.get("error").and_then(|e| e.as_str()) {
                json!({ "error": error })
            } else {
                json!({ "result": payload.get("result").cloned().unwrap_or(Value::Null) })
            };

            let pending_clone = pending.clone();
            tauri::async_runtime::spawn(async move {
                let mut map = pending_clone.lock().await;
                if let Some(tx) = map.remove(&id) {
                    let _ = tx.send(response);
                }
            });
        });

        info!("[WebviewBridge] Started listening for extension responses");
    }

    pub async fn execute(
        &self,
        extension_id: &str,
        method: &str,
        params: Vec<Value>,
        script: String,
        timeout_seconds: u64,
    ) -> anyhow::Result<Value> {
        let id = format!(
            "{}_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            rand_id()
        );

        let (tx, rx) = oneshot::channel();

        {
            let mut map = self.pending.lock().await;
            map.insert(id.clone(), tx);
        }

        let request = json!({
            "id": id,
            "extension_id": extension_id,
            "script": script,
            "method": method,
            "params": params,
        });

        let sent = match wzread_core::context::extension_transport() {
            Some(publish) => {
                let frame = serde_json::to_string(&json!({
                    "id": id,
                    "type": "extension.request",
                    "payload": request,
                }))
                .unwrap_or_default();
                if frame.is_empty() {
                    Err(anyhow::anyhow!("Failed to serialize extension request"))
                } else if publish(&frame) {
                    Ok(())
                } else {
                    self.app_handle
                        .emit("extension:request", &request)
                        .map_err(|e| anyhow::anyhow!("Failed to send extension request: {}", e))
                }
            }
            None => self
                .app_handle
                .emit("extension:request", &request)
                .map_err(|e| anyhow::anyhow!("Failed to send extension request: {}", e)),
        };

        if let Err(e) = sent {
            let mut map = self.pending.lock().await;
            map.remove(&id);
            return Err(e);
        }

        let timeout = std::time::Duration::from_secs(timeout_seconds);
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(response)) => {
                if let Some(error) = response.get("error").and_then(|e| e.as_str()) {
                    return Err(anyhow::anyhow!(
                        "RPC error for {}::{}: {}",
                        extension_id,
                        method,
                        error
                    ));
                }

                Ok(response.get("result").cloned().unwrap_or(Value::Null))
            }
            Ok(Err(_)) => Err(anyhow::anyhow!(
                "Extension '{}' channel closed during '{}'",
                extension_id,
                method
            )),
            Err(_) => {
                let mut map = self.pending.lock().await;
                map.remove(&id);
                Err(anyhow::anyhow!(
                    "Extension '{}' timed out during '{}'",
                    extension_id,
                    method
                ))
            }
        }
    }
}

impl JsBridge for WebviewBridge {
    fn execute<'a>(
        &'a self,
        extension_id: &'a str,
        method: &'a str,
        params: Vec<Value>,
        script: String,
        timeout_seconds: u64,
    ) -> wzsource::bridge::BridgeFuture<'a> {
        Box::pin(async move {
            WebviewBridge::execute(self, extension_id, method, params, script, timeout_seconds)
                .await
        })
    }
}

fn rand_id() -> String {
    format!("{:x}", rand::random::<u32>())
}
