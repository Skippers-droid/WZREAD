
use crate::extension::handler::ExtensionHandler;
use crate::extension::helpers::{ensure_extension_script, remove_stale_extension_scripts};
use crate::extension::http_proxy::register_extension_sites;
use crate::extension::loader::{fetch_manifest, find_extension_in_manifest};
use crate::models::*;
use crate::services::SourceService;
use anyhow::Result;
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::Write;
use tracing::{debug, error, info, warn};

fn is_verbose() -> bool {
    std::env::var("WZREAD_VERBOSE")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false)
}

fn log_extension_install(extension_id: &str, message: &str) {
    if let Some(log_dir) = crate::paths::log_dir() {
        let _ = std::fs::create_dir_all(&log_dir);
        let log_path = log_dir.join("extension-install.log");
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log_path) {
            let timestamp = chrono::Local::now()
                .format("%Y-%m-%d %H:%M:%S%.3f")
                .to_string();
            let _ = writeln!(file, "[{}] [{}] {}", timestamp, extension_id, message);
        }
    }
}

async fn mihon_all_results(
    mode: &str,
    query: &str,
    page: i64,
    kind: Option<&str>,
) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for (id, info) in crate::extension::provider::active_infos(kind).await {
        let source_id = id.trim_start_matches("tachiyomi:").to_string();
        let result = match mode {
            "search" => crate::extension::provider::browse(&source_id, "search", 1, Some(query)).await,
            "latest" => crate::extension::provider::browse(&source_id, "latest", page, None).await,
            _ => crate::extension::provider::browse(&source_id, "popular", 1, None).await,
        };
        let Ok(v) = result else { continue };
        let empty = v
            .get("data")
            .and_then(|d| d.as_array())
            .map(|a| a.is_empty())
            .unwrap_or(true);
        if v.get("error").is_some() || empty {
            continue;
        }
        out.push((
            id.clone(),
            json!({
                "success": true,
                "data": v.get("data").cloned().unwrap_or(json!([])),
                "total": v.get("total").cloned().unwrap_or(json!(0)),
                "page": v.get("page").cloned().unwrap_or(json!(page)),
                "per_page": v.get("per_page").cloned().unwrap_or(json!(0)),
                "has_more": v.get("has_more").cloned().unwrap_or(json!(false)),
                "info": info,
                "extensionId": id,
                "isActive": true,
            }),
        ));
    }
    out
}

impl ExtensionHandler {
    pub async fn download_extension(
        &self,
        extension_id: &str,
        worker_id: &str,
        source_override: Option<&Source>,
    ) -> Result<()> {
        let verbose = is_verbose();

        log_extension_install(
            extension_id,
            &format!("=== Starting installation for {}", extension_id),
        );
        debug!("download_extension: verbose={}", verbose);

        self.update_worker_status(worker_id, "downloading", "Fetching manifest...")
            .await;
        log_extension_install(extension_id, "Step 1/7: Fetching manifest from source");
        info!(
            "download_extension[{}]: fetching manifest from {}",
            extension_id, self.source_path
        );

        let manifest = match fetch_manifest(&self.source_path).await {
            Ok(m) => {
                if verbose {
                    log_extension_install(
                        extension_id,
                        &format!(
                            "Manifest fetched successfully, {} extensions",
                            m.extensions.len()
                        ),
                    );
                }
                debug!(
                    "download_extension[{}]: manifest fetched, {} extensions",
                    extension_id,
                    m.extensions.len()
                );
                m
            }
            Err(e) => {
                let msg = format!("Failed to fetch manifest: {}", e);
                error!("download_extension[{}]: {}", extension_id, msg);
                log_extension_install(extension_id, &format!("ERROR Step 1: {}", msg));
                self.update_worker_status(worker_id, "failed", &msg).await;
                self.complete_worker(worker_id, Some(msg.clone())).await;
                return Err(e);
            }
        };

        self.update_worker_status(worker_id, "downloading", "Finding extension...")
            .await;
        log_extension_install(extension_id, "Step 2/7: Looking up extension in manifest");

        let ext_info = match find_extension_in_manifest(&manifest, extension_id) {
            Some(info) => {
                if verbose {
                    log_extension_install(
                        extension_id,
                        &format!("Found extension: {} (v{})", info.name, info.version.clone()),
                    );
                }
                debug!(
                    "download_extension[{}]: found extension info: {:?}",
                    extension_id, info.name
                );
                info
            }
            None => {
                let msg = format!("Extension not found in manifest: {}", extension_id);
                error!("download_extension[{}]: {}", extension_id, msg);
                log_extension_install(extension_id, &format!("ERROR Step 2: {}", msg));
                self.update_worker_status(worker_id, "failed", &msg).await;
                self.complete_worker(worker_id, Some(msg.clone())).await;
                return Err(anyhow::anyhow!(msg));
            }
        };

                let ext_sites: Vec<String> = ext_info
                    .sites
                    .clone()
                    .or_else(|| ext_info.site.clone().map(|s| vec![s]))
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.trim().to_string())
                    .collect();
                let site_warning: Option<String> = if ext_sites.is_empty() {
                    Some(format!(
                        "Extension '{}' has no `site` configured, so it has no origin allow-list and may reach any origin.",
                        extension_id
                    ))
                } else {
                    None
                };
                if let Some(ref warning) = site_warning {
                    warn!("download_extension[{}]: {}", extension_id, warning);
                    log_extension_install(extension_id, &format!("WARN Step 2b: {}", warning));
                    self.emit_warning(worker_id, warning.clone()).await;
                }
                register_extension_sites(extension_id, &ext_sites);

        self.update_worker_status(worker_id, "downloading", "Creating directories...")
            .await;
        log_extension_install(extension_id, "Step 3/7: Creating extension directory");

        let ext_dir = self.extensions_dir.join(extension_id);
        match std::fs::create_dir_all(&ext_dir) {
            Ok(()) => {
                if verbose {
                    log_extension_install(
                        extension_id,
                        &format!("Directory created: {}", ext_dir.display()),
                    );
                }
                debug!(
                    "download_extension[{}]: created dir {}",
                    extension_id,
                    ext_dir.display()
                );
            }
            Err(e) => {
                let msg = format!("Failed to create directory {}: {}", ext_dir.display(), e);
                error!("download_extension[{}]: {}", extension_id, msg);
                log_extension_install(extension_id, &format!("ERROR Step 3: {}", msg));
                self.update_worker_status(worker_id, "failed", &msg).await;
                self.complete_worker(worker_id, Some(msg.clone())).await;
                return Err(e.into());
            }
        }

        self.update_worker_status(worker_id, "downloading", "Downloading extension JS...")
            .await;
        log_extension_install(extension_id, "Step 4/7: Downloading extension JavaScript");

        let script_path = match ensure_extension_script(
            &self.source_path,
            extension_id,
            &self.extensions_dir,
            ext_info.script_path.as_deref(),
            true,
            ext_info.kind.as_deref(),
            ext_info.sha256.as_deref(),
            ext_info.jar_url.as_deref(),
        )
        .await
        {
            Ok(path) => {
                if verbose {
                    log_extension_install(
                        extension_id,
                        &format!("Script downloaded: {}", path.display()),
                    );
                }
                debug!(
                    "download_extension[{}]: script at {}",
                    extension_id,
                    path.display()
                );
                path
            }
            Err(e) => {
                let msg = format!("Failed to download JS for {}: {}", extension_id, e);
                error!("download_extension[{}]: {}", extension_id, msg);
                log_extension_install(extension_id, &format!("ERROR Step 4: {}", msg));
                self.update_worker_status(worker_id, "failed", &msg).await;
                self.complete_worker(worker_id, Some(msg.clone())).await;
                return Err(anyhow::anyhow!(msg));
            }
        };
        remove_stale_extension_scripts(&ext_dir, &script_path);
        debug!(
            "download_extension[{}]: stale scripts removed",
            extension_id
        );

        self.update_worker_status(worker_id, "downloading", "Registering extension...")
            .await;
        log_extension_install(extension_id, "Step 5/7: Registering extension in database");

        let conn = match crate::db::DbConn::get(&self.pool) {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("Failed to get DB connection: {}", e);
                error!("download_extension[{}]: {}", extension_id, msg);
                log_extension_install(extension_id, &format!("ERROR Step 5: {}", msg));
                self.update_worker_status(worker_id, "failed", &msg).await;
                self.complete_worker(worker_id, Some(msg.clone())).await;
                return Err(e);
            }
        };

        let source = match source_override {
            Some(s) => s.clone(),
            None => match SourceService::get_active_source(&conn) {
                Ok(Some(s)) => {
                    if verbose {
                        log_extension_install(
                            extension_id,
                            &format!("Active source: {}", s.source_name),
                        );
                    }
                    s
                }
                Ok(None) => {
                    let msg = "No active source found";
                    error!("download_extension[{}]: {}", extension_id, msg);
                    log_extension_install(extension_id, &format!("ERROR Step 5: {}", msg));
                    self.update_worker_status(worker_id, "failed", msg).await;
                    self.complete_worker(worker_id, Some(msg.to_string())).await;
                    return Err(anyhow::anyhow!(msg));
                }
                Err(e) => {
                    let msg = format!("Failed to get active source: {}", e);
                    error!("download_extension[{}]: {}", extension_id, msg);
                    log_extension_install(extension_id, &format!("ERROR Step 5: {}", msg));
                    self.update_worker_status(worker_id, "failed", &msg).await;
                    self.complete_worker(worker_id, Some(msg.clone())).await;
                    return Err(e);
                }
            },
        };

        let ext_list = vec![ExtensionListItem {
            name: ext_info.name.clone(),
            id: extension_id.to_string(),
            version: ext_info.version.clone(),
            description: ext_info.description.clone().unwrap_or_default(),
            author: ext_info.author.clone().unwrap_or_default(),
            cover: ext_info.cover.clone().or_else(|| ext_info.icon.clone()),
            is_active: true,
            is_loaded: true,
            download_status: "completed".to_string(),
            source_name: source.source_name.clone(),
            source_id: None,
            kind: manifest_kind(ext_info),
            extension_type: crate::models::manifest_extension_type(ext_info),
        }];

        let mut conn_mut = match crate::db::DbConn::get(&self.pool) {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("Failed to get DB connection for registration: {}", e);
                error!("download_extension[{}]: {}", extension_id, msg);
                log_extension_install(extension_id, &format!("ERROR Step 5b: {}", msg));
                self.update_worker_status(worker_id, "failed", &msg).await;
                self.complete_worker(worker_id, Some(msg.clone())).await;
                return Err(e);
            }
        };

        if let Err(e) = SourceService::save_loaded_extensions(&mut conn_mut, source.id, &ext_list) {
            let msg = format!("Failed to save loaded extensions: {}", e);
            error!("download_extension[{}]: {}", extension_id, msg);
            log_extension_install(extension_id, &format!("ERROR Step 5c: {}", msg));
            self.update_worker_status(worker_id, "failed", &msg).await;
            self.complete_worker(worker_id, Some(msg.clone())).await;
            return Err(e);
        }

        if let Err(e) = SourceService::set_active_extension(&mut conn_mut, extension_id, true) {
            let msg = format!("Failed to set active extension: {}", e);
            error!("download_extension[{}]: {}", extension_id, msg);
            log_extension_install(extension_id, &format!("ERROR Step 5d: {}", msg));
            self.update_worker_status(worker_id, "failed", &msg).await;
            self.complete_worker(worker_id, Some(msg.clone())).await;
            return Err(e);
        }

        let mut extensions_map = self.extensions.lock().await;
        let info = ExtensionInfo {
            name: ext_info.name.clone(),
            version: ext_info.version.clone(),
            description: ext_info.description.clone().unwrap_or_default(),
            author: ext_info.author.clone().unwrap_or_default(),
            kind: manifest_kind(ext_info),
            site: ext_info.site.clone(),
            sites: ext_info.sites.clone(),
        };
        extensions_map.insert(extension_id.to_string(), info);
        drop(extensions_map);

        let mut paths_map = self.extension_paths.lock().await;
        paths_map.insert(extension_id.to_string(), ext_dir.clone());
        drop(paths_map);

        let mut active_ids = self.active_extension_ids.lock().await;
        if !active_ids.contains(&extension_id.to_string()) {
            active_ids.push(extension_id.to_string());
        }
        drop(active_ids);

        if verbose {
            log_extension_install(extension_id, "Extension registered in memory and database");
        }
        debug!(
            "download_extension[{}]: registered in DB and memory",
            extension_id
        );

        self.update_worker_status(worker_id, "completed", "Installation complete!")
            .await;
        self.complete_worker(worker_id, None).await;

        log_extension_install(extension_id, "=== Installation completed successfully ===");
        info!("Extension installed successfully: {}", extension_id);
        Ok(())
    }

    pub async fn search_extension(&self, extension_id: &str, query: String) -> Result<Value> {
        if crate::extension::provider::is_tachiyomi(extension_id) {
            let source_id = self.sidecar_source_id_for_extension(extension_id).await?;
            return crate::extension::provider::browse(&source_id, "search", 1, Some(&query))
                .await;
        }
        self.load_extensions().await?;

        let extensions = self.extensions.lock().await;
        if !extensions.contains_key(extension_id) {
            return Err(anyhow::anyhow!("Extension not found: {}", extension_id));
        }

        let active_ids = self.active_extension_ids.lock().await;
        if !active_ids.contains(&extension_id.to_string()) {
            return Err(anyhow::anyhow!("Extension not active: {}", extension_id));
        }

        let user_agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });

        match self
            .execute_extension_rpc(
                extension_id,
                "search",
                vec![json!(query), json!(user_agent)],
            )
            .await
        {
            Ok(v) => Ok(v),
            Err(e) => {
                tracing::error!("Failed to execute search for {}: {}", extension_id, e);
                Ok(json!({ "error": e.to_string(), "data": [] }))
            }
        }
    }

    pub async fn get_popular_extension(&self, extension_id: &str, page: i64) -> Result<Value> {
        if crate::extension::provider::is_tachiyomi(extension_id) {
            let source_id = self.sidecar_source_id_for_extension(extension_id).await?;
            return crate::extension::provider::browse(&source_id, "popular", page, None).await;
        }
        self.load_extensions().await?;

        let extensions = self.extensions.lock().await;
        if !extensions.contains_key(extension_id) {
            return Err(anyhow::anyhow!("Extension not found: {}", extension_id));
        }

        let active_ids = self.active_extension_ids.lock().await;
        if !active_ids.contains(&extension_id.to_string()) {
            return Err(anyhow::anyhow!("Extension not active: {}", extension_id));
        }

        let user_agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });

        match self
            .execute_extension_rpc(
                extension_id,
                "getPopular",
                vec![json!(user_agent), json!(page)],
            )
            .await
        {
            Ok(v) => Ok(v),
            Err(e) => {
                tracing::error!("Failed to execute getPopular for {}: {}", extension_id, e);
                Ok(json!({ "error": e.to_string(), "data": [] }))
            }
        }
    }

    pub async fn get_latest_extension(&self, extension_id: &str, page: i64) -> Result<Value> {
        if crate::extension::provider::is_tachiyomi(extension_id) {
            let source_id = self.sidecar_source_id_for_extension(extension_id).await?;
            return crate::extension::provider::browse(&source_id, "latest", page, None).await;
        }
        self.load_extensions().await?;

        let extensions = self.extensions.lock().await;
        if !extensions.contains_key(extension_id) {
            return Err(anyhow::anyhow!("Extension not found: {}", extension_id));
        }

        let active_ids = self.active_extension_ids.lock().await;
        if !active_ids.contains(&extension_id.to_string()) {
            return Err(anyhow::anyhow!("Extension not active: {}", extension_id));
        }

        let user_agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });

        match self
            .execute_extension_rpc(
                extension_id,
                "getLatest",
                vec![json!(user_agent), json!(page)],
            )
            .await
        {
            Ok(v) => Ok(v),
            Err(e) => {
                tracing::error!("Failed to execute getLatest for {}: {}", extension_id, e);
                Ok(json!({ "error": e.to_string(), "data": [] }))
            }
        }
    }

    pub async fn get_filtered_extension(
        &self,
        extension_id: &str,
        filter: &str,
        page: i64,
    ) -> Result<Value> {
        if crate::extension::provider::is_tachiyomi(extension_id) {
            let source_id = self.sidecar_source_id_for_extension(extension_id).await?;
            return crate::extension::provider::filtered(&source_id, filter, page).await;
        }
        self.load_extensions().await?;

        let extensions = self.extensions.lock().await;
        if !extensions.contains_key(extension_id) {
            return Err(anyhow::anyhow!("Extension not found: {}", extension_id));
        }

        let active_ids = self.active_extension_ids.lock().await;
        if !active_ids.contains(&extension_id.to_string()) {
            return Err(anyhow::anyhow!("Extension not active: {}", extension_id));
        }

        let user_agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });

        match self
            .execute_extension_rpc(
                extension_id,
                "getFiltered",
                vec![json!(filter), json!(user_agent), json!(page)],
            )
            .await
        {
            Ok(v) => Ok(v),
            Err(e) => {
                tracing::error!("Failed to execute getFiltered for {}: {}", extension_id, e);
                Ok(json!({ "error": e.to_string(), "data": [] }))
            }
        }
    }

    pub async fn get_pagination_extension(&self, extension_id: &str, page: i64) -> Result<Value> {
        if crate::extension::provider::is_tachiyomi(extension_id) {
            let source_id = self.sidecar_source_id_for_extension(extension_id).await?;
            return crate::extension::provider::browse(&source_id, "popular", page, None).await;
        }
        self.load_extensions().await?;

        let extensions = self.extensions.lock().await;
        if !extensions.contains_key(extension_id) {
            return Err(anyhow::anyhow!("Extension not found: {}", extension_id));
        }

        let active_ids = self.active_extension_ids.lock().await;
        if !active_ids.contains(&extension_id.to_string()) {
            return Err(anyhow::anyhow!("Extension not active: {}", extension_id));
        }

        let user_agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });

        match self
            .execute_extension_rpc(
                extension_id,
                "getPagination",
                vec![json!(user_agent), json!(page)],
            )
            .await
        {
            Ok(v) => Ok(v),
            Err(e) => {
                tracing::error!(
                    "Failed to execute getPagination for {}: {}",
                    extension_id,
                    e
                );
                Ok(json!({ "error": e.to_string(), "data": [] }))
            }
        }
    }

    pub async fn search_all(&self, query: String, kind: Option<String>) -> Result<Value> {
        self.load_extensions().await?;

        let extensions = self.extensions.lock().await;
        let mut results = serde_json::Map::new();
        let active_ids = self.active_extension_ids.lock().await;

        let user_agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });

        for (id, info) in extensions.iter() {
            if crate::extension::provider::is_tachiyomi(id) {
                continue;
            }
            if let Some(wanted) = kind.as_deref() {
                let wanted = wanted.trim().to_lowercase();
                if !wanted.is_empty() && wanted != "all" && info.kind != wanted {
                    continue;
                }
            }
            let is_active = active_ids.contains(id);

            if is_active {
                let result = match self
                    .execute_extension_rpc(id, "search", vec![json!(query), json!(user_agent)])
                    .await
                {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::error!("Failed to execute search for {}: {}", id, e);
                        json!({ "error": e.to_string(), "data": [] })
                    }
                };

                results.insert(
                    id.clone(),
                    json!({
                        "success": true,
                        "data": result.get("data").cloned().unwrap_or(json!([])),
                        "total": result.get("total").cloned().unwrap_or(json!(0)),
                        "page": result.get("page").cloned().unwrap_or(json!(1)),
                        "per_page": result.get("per_page").cloned().unwrap_or(json!(0)),
                        "has_more": result.get("has_more").cloned().unwrap_or(json!(false)),
                        "info": info,
                        "extensionId": id,
                        "isActive": is_active,
                    }),
                );
            }
        }

        for (id, entry) in mihon_all_results("search", &query, 1, kind.as_deref()).await {
            results.insert(id, entry);
        }

        Ok(Value::Object(results))
    }

    pub async fn get_popular_all(&self, kind: Option<String>) -> Result<Value> {
        self.load_extensions().await?;

        let extensions = self.extensions.lock().await;
        let mut results = serde_json::Map::new();
        let active_ids = self.active_extension_ids.lock().await;

        let user_agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });

        for (id, info) in extensions.iter() {
            if crate::extension::provider::is_tachiyomi(id) {
                continue;
            }
            if let Some(wanted) = kind.as_deref() {
                let wanted = wanted.trim().to_lowercase();
                if !wanted.is_empty() && wanted != "all" && info.kind != wanted {
                    continue;
                }
            }
            let is_active = active_ids.contains(id);

            if is_active {
                let result = match self
                    .execute_extension_rpc(id, "getPopular", vec![json!(user_agent), json!(1)])
                    .await
                {
                    Ok(v) => v,
                    Err(e) => {
                        let err_str = e.to_string();

                        if err_str.contains("Method not found")
                            || err_str.contains("method not found")
                        {
                            tracing::debug!(
                                "Extension {} does not implement getPopular, skipping",
                                id
                            );
                            continue;
                        }
                        tracing::error!("Failed to execute getPopular for {}: {}", id, err_str);
                        json!({ "error": err_str, "data": [] })
                    }
                };

                if result.get("error").is_some()
                    || result
                        .get("data")
                        .and_then(|d| d.as_array())
                        .map(|a| a.is_empty())
                        .unwrap_or(true)
                {
                    continue;
                }

                results.insert(
                    id.clone(),
                    json!({
                        "success": true,
                        "data": result.get("data").cloned().unwrap_or(json!([])),
                        "total": result.get("total").cloned().unwrap_or(json!(0)),
                        "page": result.get("page").cloned().unwrap_or(json!(1)),
                        "per_page": result.get("per_page").cloned().unwrap_or(json!(0)),
                        "has_more": result.get("has_more").cloned().unwrap_or(json!(false)),
                        "info": info,
                        "extensionId": id,
                        "isActive": is_active,
                    }),
                );
            }
        }

        for (id, entry) in mihon_all_results("popular", "", 1, kind.as_deref()).await {
            results.insert(id, entry);
        }

        Ok(Value::Object(results))
    }

    pub async fn get_latest_all(&self, page: i64, kind: Option<String>) -> Result<Value> {
        self.load_extensions().await?;

        let extensions = self.extensions.lock().await;
        let mut results = serde_json::Map::new();
        let active_ids = self.active_extension_ids.lock().await;

        let user_agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });

        for (id, info) in extensions.iter() {
            if crate::extension::provider::is_tachiyomi(id) {
                continue;
            }
            if let Some(wanted) = kind.as_deref() {
                let wanted = wanted.trim().to_lowercase();
                if !wanted.is_empty() && wanted != "all" && info.kind != wanted {
                    continue;
                }
            }
            let is_active = active_ids.contains(id);

            if is_active {
                let result = match self
                    .execute_extension_rpc(id, "getLatest", vec![json!(user_agent), json!(page)])
                    .await
                {
                    Ok(v) => v,
                    Err(e) => {
                        let err_str = e.to_string();

                        if err_str.contains("Method not found")
                            || err_str.contains("method not found")
                        {
                            tracing::debug!(
                                "Extension {} does not implement getLatest, skipping",
                                id
                            );
                            continue;
                        }
                        tracing::error!("Failed to execute getLatest for {}: {}", id, err_str);
                        json!({ "error": err_str, "data": [] })
                    }
                };

                if result.get("error").is_some()
                    || result
                        .get("data")
                        .and_then(|d| d.as_array())
                        .map(|a| a.is_empty())
                        .unwrap_or(true)
                {
                    continue;
                }

                results.insert(
                    id.clone(),
                    json!({
                        "success": true,
                        "data": result.get("data").cloned().unwrap_or(json!([])),
                        "total": result.get("total").cloned().unwrap_or(json!(0)),
                        "page": result.get("page").cloned().unwrap_or(json!(page)),
                        "per_page": result.get("per_page").cloned().unwrap_or(json!(0)),
                        "has_more": result.get("has_more").cloned().unwrap_or(json!(false)),
                        "info": info,
                        "extensionId": id,
                        "isActive": is_active,
                    }),
                );
            }
        }

        for (id, entry) in mihon_all_results("latest", "", page, kind.as_deref()).await {
            results.insert(id, entry);
        }

        Ok(Value::Object(results))
    }

    async fn sidecar_source_id_for_extension(&self, extension_id: &str) -> Result<String> {
        let pkg = crate::extension::provider::keiyoushi_package(extension_id)
            .unwrap_or_else(|| extension_id.to_string());
        for attempt in 0..10 {
            let sources = crate::suwayomi::installed_sources().await?;
            if let Some(found) = sources.iter().find(|s| {
                s.pkg_name
                    .as_deref()
                    .map(|p| p.eq_ignore_ascii_case(&pkg))
                    .unwrap_or(false)
            }) {
                return Ok(found.id.clone());
            }
            if attempt < 9 {
                crate::suwayomi::invalidate_source_cache();
                tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            }
        }
        Err(anyhow::anyhow!(
            "The sidecar has no source for extension {} ; make sure the extension is installed and the sidecar is running",
            extension_id
        ))
    }
}
