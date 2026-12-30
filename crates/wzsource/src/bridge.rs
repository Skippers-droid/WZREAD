use anyhow::Result;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

pub type BridgeFuture<'a> = Pin<Box<dyn Future<Output = Result<Value>> + Send + 'a>>;

pub trait JsBridge: Send + Sync {
    fn execute<'a>(
        &'a self,
        extension_id: &'a str,
        method: &'a str,
        params: Vec<Value>,
        script: String,
        timeout_seconds: u64,
    ) -> BridgeFuture<'a>;

    fn available(&self) -> bool {
        true
    }
}

static BRIDGE: OnceLock<Arc<dyn JsBridge>> = OnceLock::new();

pub fn set_js_bridge(bridge: Arc<dyn JsBridge>) {
    let _ = BRIDGE.set(bridge);
}

pub fn get_js_bridge() -> Option<Arc<dyn JsBridge>> {
    BRIDGE.get().cloned()
}

pub fn bridge_available() -> bool {
    BRIDGE.get().map(|b| b.available()).unwrap_or(false)
}