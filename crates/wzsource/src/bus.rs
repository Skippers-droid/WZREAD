use anyhow::Result;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::bridge::get_js_bridge;
use std::sync::Arc;

const RPC_CACHE_TTL: Duration = Duration::from_secs(120);
const SEARCH_CACHE_TTL: Duration = Duration::from_secs(60);
const DETAILS_CACHE_TTL: Duration = Duration::from_secs(180);

static GLOBAL_BUS: OnceLock<Arc<ExtensionBus>> = OnceLock::new();

pub fn set_global_bus(bus: Arc<ExtensionBus>) {
    let _ = GLOBAL_BUS.set(bus);
}

pub fn global_bus() -> Option<Arc<ExtensionBus>> {
    GLOBAL_BUS.get().cloned()
}

fn ttl_for(method: &str) -> Duration {
    match method {
        "search" => SEARCH_CACHE_TTL,
        "manga_info" | "getFilters" | "getSettings" => DETAILS_CACHE_TTL,
        _ => RPC_CACHE_TTL,
    }
}
const RPC_CACHE_MAX_ENTRIES: usize = 300;

fn rpc_cache() -> &'static Mutex<HashMap<String, (Instant, Value)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Value)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub struct ExtensionBus {
    js_dir: PathBuf,
    timeout_seconds: u64,
}

impl ExtensionBus {
    pub fn invalidate_cache() {
        if let Ok(mut guard) = rpc_cache().lock() {
            guard.clear();
        }
    }

    pub fn new(js_dir: PathBuf, timeout_seconds: u64) -> Self {
        Self {
            js_dir,
            timeout_seconds,
        }
    }

    pub fn set_js_dir(&mut self, js_dir: PathBuf) {
        self.js_dir = js_dir;
    }

    pub async fn execute(
        &self,
        extension_id: &str,
        method: &str,
        params: Vec<Value>,
    ) -> Result<Value> {
        let cache_key = format!(
            "{}::{}::{}",
            extension_id,
            method,
            serde_json::to_string(&params).unwrap_or_default()
        );

        if let Ok(guard) = rpc_cache().lock() {
            if let Some((at, value)) = guard.get(&cache_key) {
                if at.elapsed() < ttl_for(method) {
                    return Ok(value.clone());
                }
            }
        }

        let bridge = get_js_bridge()
            .ok_or_else(|| anyhow::anyhow!("Extension bridge not initialized"))?;

        let js_dir = crate::paths::extensions_dir().unwrap_or_else(|| self.js_dir.clone());
        let ext_dir = js_dir.join(extension_id);
        let index_path = ext_dir.join("index.cjs");
        let legacy_path = ext_dir.join(format!("{}.cjs", extension_id));
        let js_path = if index_path.exists() {
            index_path
        } else if legacy_path.exists() {
            legacy_path
        } else {
            let fallback = std::fs::read_dir(&ext_dir)
                .ok()
                .into_iter()
                .flatten()
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .find(|path| {
                    path.is_file()
                        && path
                            .extension()
                            .and_then(|ext| ext.to_str())
                            .map(|ext| ext.eq_ignore_ascii_case("cjs"))
                            .unwrap_or(false)
                });
            fallback.unwrap_or(legacy_path)
        };

        if !js_path.exists() {
            return Err(anyhow::anyhow!(
                "JS file not found for extension '{}': {:?}",
                extension_id,
                js_path
            ));
        }

        let script = std::fs::read_to_string(&js_path).map_err(|e| {
            anyhow::anyhow!(
                "Failed to read extension script '{}': {}",
                js_path.display(),
                e
            )
        })?;

        let result = bridge
            .execute(extension_id, method, params, script, self.timeout_seconds)
            .await;

        if let Ok(value) = &result {
            let is_error = value.get("error").is_some()
                || value.get("success").and_then(|v| v.as_bool()) == Some(false);
            if !is_error {
                if let Ok(mut guard) = rpc_cache().lock() {
                    if guard.len() >= RPC_CACHE_MAX_ENTRIES {
                        guard.retain(|_, (at, _)| at.elapsed() < RPC_CACHE_TTL);
                    }
                    guard.insert(cache_key, (Instant::now(), value.clone()));
                }
            }
        }

        result
    }
}
