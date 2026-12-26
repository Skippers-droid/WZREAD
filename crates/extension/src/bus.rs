use anyhow::Result;
use serde_json::Value;
use std::path::PathBuf;

use crate::webview_bridge::get_webview_bridge;

pub struct ExtensionBus {
    js_dir: PathBuf,
    timeout_seconds: u64,
}

impl ExtensionBus {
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
        let bridge = get_webview_bridge()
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

        bridge
            .execute(extension_id, method, params, script, self.timeout_seconds)
            .await
    }
}
