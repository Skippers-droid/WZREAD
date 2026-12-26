use crate::extension::handler::ExtensionHandler;
use crate::extension::helpers::{ensure_extension_script, remove_stale_extension_scripts};
use crate::extension::loader::{fetch_manifest, find_extension_in_manifest, manifest_extension_id};
use crate::services::SourceService;
use anyhow::Result;
use serde_json::{json, Value};
use tracing::info;

impl ExtensionHandler {
    pub async fn check_extension_updates(&self) -> Result<Value> {
        self.load_extensions().await?;

        let manifest = fetch_manifest(&self.source_path).await?;

        let installed: Vec<(String, String, Option<String>)> = {
            let conn = crate::db::DbConn::get(&self.pool)?;
            let source = SourceService::get_active_source(&conn)?
                .ok_or_else(|| anyhow::anyhow!("No active source found"))?;
            SourceService::get_loaded_extensions(&conn, source.id)?
                .into_iter()
                .filter(|ext| ext.download_status == "completed")
                .filter_map(|ext| {
                    ext.extension_id
                        .map(|id| (id, ext.extension_name, ext.version))
                })
                .collect()
        };

        let mut updates = Vec::new();
        for (id, name, current_version) in installed {
            let latest_version =
                find_extension_in_manifest(&manifest, &id).map(|ext| ext.version.clone());

            let has_update = match (&current_version, &latest_version) {
                (Some(current), Some(latest)) => current != latest,
                (None, Some(_)) => true,
                _ => false,
            };

            updates.push(json!({
                "id": id,
                "extension_id": id,
                "name": name,
                "current_version": current_version,
                "latest_version": latest_version,
                "has_update": has_update,
                "update_available": has_update,
            }));
        }

        Ok(json!({
            "success": true,
            "updates": updates,
        }))
    }

    pub async fn update_extension(&self, extension_id: &str) -> Result<()> {
        self.load_extensions().await?;

        let manifest = fetch_manifest(&self.source_path).await?;
        let ext_info = find_extension_in_manifest(&manifest, extension_id)
            .ok_or_else(|| anyhow::anyhow!("Extension not found in manifest: {}", extension_id))?
            .clone();

        let (source_id, stored_id): (i64, String) = {
            let conn = crate::db::DbConn::get(&self.pool)?;
            let source = SourceService::get_active_source(&conn)?
                .ok_or_else(|| anyhow::anyhow!("No active source found"))?;
            let stored = SourceService::get_loaded_extensions(&conn, source.id)?
                .into_iter()
                .find(|ext| {
                    ext.extension_id.as_deref() == Some(extension_id)
                        || ext
                            .extension_id
                            .as_deref()
                            .map(|stored_id| {
                                crate::extension::loader::stored_extension_matches_manifest(
                                    stored_id,
                                    &ext.extension_name,
                                    &ext_info,
                                )
                            })
                            .unwrap_or(false)
                })
                .ok_or_else(|| anyhow::anyhow!("Extension not installed: {}", extension_id))?;
            (
                source.id,
                stored
                    .extension_id
                    .unwrap_or_else(|| extension_id.to_string()),
            )
        };

        let canonical_id = manifest_extension_id(&ext_info);
        let target_id = if stored_id.is_empty() {
            canonical_id.as_str()
        } else {
            stored_id.as_str()
        };
        let ext_dir = self.extensions_dir.join(target_id);
        std::fs::create_dir_all(&ext_dir)?;

        let script_path = ensure_extension_script(
            &self.source_path,
            target_id,
            &self.extensions_dir,
            ext_info.script_path.as_deref(),
            true,
            ext_info.kind.as_deref(),
            ext_info.sha256.as_deref(),
            ext_info.jar_url.as_deref(),
        )
        .await
        .map_err(|e| anyhow::anyhow!("Failed to download JS for {}: {}", extension_id, e))?;
        remove_stale_extension_scripts(&ext_dir, &script_path);

        {
            let conn = crate::db::DbConn::get(&self.pool)?;
            SourceService::update_extension_metadata(
                &conn,
                source_id,
                target_id,
                &ext_info.name,
                ext_info.description.as_deref().unwrap_or_default(),
                &ext_info.version,
            )?;
        }

        let mut extensions = self.extensions.lock().await;
        if let Some(info) = extensions.get_mut(target_id) {
            info.name = ext_info.name.clone();
            info.version = ext_info.version.clone();
            info.description = ext_info.description.clone().unwrap_or_default();
            info.author = ext_info.author.clone().unwrap_or_default();
            info.kind = crate::models::manifest_kind(&ext_info);
        }

        info!("Extension updated successfully: {}", extension_id);
        Ok(())
    }
}
