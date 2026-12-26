use std::path::PathBuf;
use std::sync::OnceLock;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use anyhow::Result;
use getrandom::getrandom;
use serde_json::Value;

use crate::db::{DbConn, DbPool};
use crate::tracker_api::TrackerConfig;

static DEVICE_KEY: OnceLock<[u8; 32]> = OnceLock::new();

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn from_hex(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err("Invalid hex length".to_string());
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hi = (bytes[i] as char).to_digit(16).ok_or("Invalid hex")? as u8;
        let lo = (bytes[i + 1] as char).to_digit(16).ok_or("Invalid hex")? as u8;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Ok(out)
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    getrandom(&mut out).expect("getrandom failed");
    out
}

fn read_key_file(path: &PathBuf) -> Option<[u8; 32]> {
    match std::fs::read(path) {
        Ok(bytes) if bytes.len() == 32 => {
            let mut k = [0u8; 32];
            k.copy_from_slice(&bytes);
            Some(k)
        }
        _ => None,
    }
}

fn load_or_create_key() -> Result<[u8; 32], String> {
    if let Some(key) = DEVICE_KEY.get() {
        return Ok(*key);
    }
    let db_path = crate::db::pool::get_db_path().map_err(|e| format!("{:#}", e))?;
    let dir = db_path
        .parent()
        .ok_or_else(|| "Database path has no parent directory".to_string())?
        .to_path_buf();
    let key_path = dir.join("sensitive.key");

    let key = match read_key_file(&key_path) {
        Some(k) => k,
        None => match read_key_file(&dir.join("tracker.key")) {
            Some(k) => {
                let _ = std::fs::write(&key_path, k);
                k
            }
            None => {
                let k = random_bytes::<32>();
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                std::fs::write(&key_path, k).map_err(|e| {
                    format!(
                        "Failed to store sensitive key file '{}': {}",
                        key_path.display(),
                        e
                    )
                })?;
                k
            }
        },
    };

    let _ = DEVICE_KEY.set(key);
    Ok(*DEVICE_KEY.get().unwrap_or(&key))
}

pub struct TrackerService;

impl TrackerService {
    pub fn encrypt_key(plain: &str) -> Result<String, String> {
        if plain.is_empty() {
            return Ok(String::new());
        }
        let kek = load_or_create_key()?;
        let nonce_bytes: [u8; 12] = random_bytes();
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&kek));
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), plain.as_bytes())
            .map_err(|e| e.to_string())?;
        Ok(format!("enc:v1:{}:{}", to_hex(&nonce_bytes), to_hex(&ct)))
    }

    pub fn decrypt_key(stored: &str) -> Result<Option<String>, String> {
        if stored.is_empty() {
            return Ok(None);
        }
        let Some(rest) = stored.strip_prefix("enc:v1:") else {
            return Ok(Some(stored.to_string()));
        };
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() != 2 {
            tracing::warn!("Stored tracker API key has an invalid encrypted format");
            return Ok(None);
        }
        let kek = match load_or_create_key() {
            Ok(k) => k,
            Err(e) => {
                tracing::warn!("Could not load sensitive key file: {}", e);
                return Ok(None);
            }
        };
        let Ok(nonce) = from_hex(parts[0]) else {
            return Ok(None);
        };
        if nonce.len() != 12 {
            return Ok(None);
        }
        let Ok(ct) = from_hex(parts[1]) else {
            return Ok(None);
        };
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&kek));
        match cipher.decrypt(Nonce::from_slice(&nonce), ct.as_ref()) {
            Ok(plain) => Ok(Some(String::from_utf8(plain).map_err(|e| e.to_string())?)),
            Err(_) => {
                tracing::warn!(
                    "Stored tracker API key could not be decrypted with the sensitive key file; \
                     enter it again in Settings to re-encrypt it"
                );
                Ok(None)
            }
        }
    }

    fn load_tracker_config(conn: &DbConn, key: &str) -> Result<Option<TrackerConfig>> {
        let val: Option<Value> = crate::services::SettingsService::get_setting(conn, key)?;
        match val {
            Some(v) => {
                let mut tracker: Option<TrackerConfig> = serde_json::from_value(v).ok();
                if let Some(t) = tracker.as_mut() {
                    if let Some(stored) = t.api_key.clone() {
                        let decrypted =
                            Self::decrypt_key(stored.as_str()).map_err(anyhow::Error::msg)?;
                        t.api_key = decrypted;
                    }
                    if let Some(stored) = t.api_key_2.clone() {
                        let decrypted =
                            Self::decrypt_key(stored.as_str()).map_err(anyhow::Error::msg)?;
                        t.api_key_2 = decrypted;
                    }
                }
                Ok(tracker)
            }
            None => Ok(None),
        }
    }

    pub fn get_mangabaka_tracker_config(conn: &DbConn) -> Result<Option<TrackerConfig>> {
        Self::load_tracker_config(conn, "mangabaka_tracker")
    }

    pub fn get_mangaupdates_tracker_config(conn: &DbConn) -> Result<Option<TrackerConfig>> {
        Self::load_tracker_config(conn, "mangaupdates_tracker")
    }

    pub fn get_all_tracker_configs(conn: &DbConn) -> Result<Vec<TrackerConfig>> {
        let mut trackers = Vec::new();
        if let Some(t) = Self::get_mangabaka_tracker_config(conn)? {
            trackers.push(t);
        }
        if let Some(t) = Self::get_mangaupdates_tracker_config(conn)? {
            trackers.push(t);
        }
        Ok(trackers)
    }

    pub fn save_mangabaka_tracker_config(conn: &DbConn, tracker: &TrackerConfig) -> Result<()> {
        Self::store_tracker_config(conn, "mangabaka_tracker", tracker)
    }

    pub fn save_mangaupdates_tracker_config(conn: &DbConn, tracker: &TrackerConfig) -> Result<()> {
        Self::store_tracker_config(conn, "mangaupdates_tracker", tracker)
    }

    pub fn save_tracker_config_by_name(conn: &DbConn, tracker: &TrackerConfig) -> Result<()> {
        if tracker.name == "MangaUpdates" {
            Self::save_mangaupdates_tracker_config(conn, tracker)
        } else {
            Self::save_mangabaka_tracker_config(conn, tracker)
        }
    }

    fn store_tracker_config(conn: &DbConn, key: &str, tracker: &TrackerConfig) -> Result<()> {
        let mut stored_tracker = tracker.clone();
        if let Some(plain) = stored_tracker.api_key.clone() {
            stored_tracker.api_key = Some(Self::encrypt_key(&plain).map_err(anyhow::Error::msg)?);
        }
        if let Some(plain) = stored_tracker.api_key_2.clone() {
            stored_tracker.api_key_2 = Some(Self::encrypt_key(&plain).map_err(anyhow::Error::msg)?);
        }
        let tracker_json = serde_json::to_value(&stored_tracker)?;
        crate::services::SettingsService::set_setting(conn, key, &tracker_json)?;

        Ok(())
    }

    pub fn is_mangabaka_configured(tracker: &Option<TrackerConfig>) -> bool {
        tracker
            .as_ref()
            .map(|t| t.api_key.as_ref().map(|k| !k.is_empty()).unwrap_or(false))
            .unwrap_or(false)
    }

    pub fn is_mangaupdates_configured(tracker: &Option<TrackerConfig>) -> bool {
        tracker
            .as_ref()
            .map(|t| {
                t.api_key.as_ref().map(|k| !k.is_empty()).unwrap_or(false)
                    && t.api_key_2.as_ref().map(|k| !k.is_empty()).unwrap_or(false)
            })
            .unwrap_or(false)
    }

    pub async fn sync_tracked_comic(
        pool: &DbPool,
        extension_id: &str,
        id: &str,
        title: &str,
        progress_chapter: Option<f64>,
    ) -> Result<Value> {
        let kind = {
            let conn = DbConn::get(pool)?;
            let key = format!("tracked_manga_{}_{}", extension_id, id);
            let tracked: Option<Value> =
                crate::services::SettingsService::get_setting(&conn, &key)?;
            let mut kind: Option<&'static str> = None;
            if let Some(obj) = tracked.as_ref().and_then(|t| t.as_object()) {
                if obj.get("tracker").and_then(|v| v.as_str()) == Some("mangabaka") {
                    kind = Some("mangabaka");
                } else if obj.get("tracker").and_then(|v| v.as_str()) == Some("mangaupdates") {
                    kind = Some("mangaupdates");
                }
            }
            if kind.is_none()
                && tracked
                    .as_ref()
                    .map(|t| t.get("mangabaka_series_id").is_some())
                    .unwrap_or(false)
            {
                kind = Some("mangabaka");
            }
            if kind.is_none()
                && tracked
                    .as_ref()
                    .map(|t| t.get("mangaupdates_series_id").is_some())
                    .unwrap_or(false)
            {
                kind = Some("mangaupdates");
            }
            if kind.is_none() {
                // Fall back to the first available tracker config.
                if Self::get_mangabaka_tracker_config(&conn)?.is_some() {
                    kind = Some("mangabaka");
                } else if Self::get_mangaupdates_tracker_config(&conn)?.is_some() {
                    kind = Some("mangaupdates");
                }
            }
            kind
        };

        let kind = match kind {
            Some(k) => k,
            None => return Err(anyhow::anyhow!("No tracker configured")),
        };

        let tracker = {
            let conn = DbConn::get(pool)?;
            let t = match kind {
                "mangabaka" => Self::get_mangabaka_tracker_config(&conn)?,
                _ => Self::get_mangaupdates_tracker_config(&conn)?,
            };
            let Some(t) = t else {
                return Err(anyhow::anyhow!(
                    "{} tracker is not configured",
                    if kind == "mangabaka" {
                        "MangaBaka"
                    } else {
                        "MangaUpdates"
                    }
                ));
            };
            if !t.enabled {
                return Err(anyhow::anyhow!("Tracker is not enabled"));
            }
            let has_credentials = if kind == "mangabaka" {
                t.api_key.as_ref().map(|k| !k.is_empty()).unwrap_or(false)
            } else {
                t.api_key.as_ref().map(|k| !k.is_empty()).unwrap_or(false)
                    && t.api_key_2.as_ref().map(|k| !k.is_empty()).unwrap_or(false)
            };
            if !has_credentials {
                return Err(anyhow::anyhow!(
                    "{} API credentials are not configured",
                    if kind == "mangabaka" {
                        "MangaBaka"
                    } else {
                        "MangaUpdates"
                    }
                ));
            }
            t
        };

        match kind {
            "mangabaka" => {
                Self::sync_to_mangabaka(pool, &tracker, extension_id, id, title, progress_chapter)
                    .await
            }
            _ => {
                Self::sync_to_mangaupdates(
                    pool,
                    &tracker,
                    extension_id,
                    id,
                    title,
                    progress_chapter,
                )
                .await
            }
        }
    }

    async fn sync_to_mangabaka(
        pool: &DbPool,
        tracker: &TrackerConfig,
        extension_id: &str,
        id: &str,
        title: &str,
        progress_chapter: Option<f64>,
    ) -> Result<Value> {
        let api_key = tracker
            .api_key
            .clone()
            .filter(|k| !k.is_empty())
            .ok_or_else(|| anyhow::anyhow!("No MangaBaka API key configured"))?;

        crate::tracker_api::verify_mangabaka_key(&api_key)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;

        let series_id = crate::tracker_api::match_mangabaka_series_id(title)
            .await
            .map_err(|e| anyhow::anyhow!(e))?
            .ok_or_else(|| anyhow::anyhow!("Could not find \"{}\" on MangaBaka", title))?;

        let mut payload = serde_json::json!({ "state": "reading" });
        if let Some(p) = progress_chapter {
            payload["progress_chapter"] = serde_json::json!(p);
        }
        let entry = crate::tracker_api::upsert_library_entry(&api_key, series_id, &payload)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;

        let info = crate::tracker_api::get_mangabaka_series_info(series_id)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;

        let key = format!("tracked_manga_{}_{}", extension_id, id);
        let conn = DbConn::get(pool)?;
        let mut tracked: Value =
            crate::services::SettingsService::get_setting::<Value>(&conn, &key)?
                .unwrap_or_else(|| serde_json::json!({}));
        if let Some(obj) = tracked.as_object_mut() {
            obj.insert(
                "extension_id".to_string(),
                Value::String(extension_id.to_string()),
            );
            obj.insert("ext_id".to_string(), Value::String(id.to_string()));
            obj.insert("title".to_string(), Value::String(title.to_string()));
            obj.insert(
                "mangabaka_series_id".to_string(),
                serde_json::json!(info.series_id),
            );
            obj.insert(
                "latest_chapter".to_string(),
                serde_json::json!(info.latest_chapter),
            );
            obj.insert(
                "total_chapters".to_string(),
                serde_json::json!(info.total_chapters),
            );
            obj.insert("status".to_string(), serde_json::json!(info.status));
            obj.insert("year".to_string(), serde_json::json!(info.year));
            obj.insert(
                "last_updated_at".to_string(),
                serde_json::json!(info.last_updated_at),
            );
            obj.insert(
                "days_since_update".to_string(),
                serde_json::json!(info.days_since_update),
            );
            obj.insert("entry".to_string(), entry);
            obj.insert(
                "last_synced_at".to_string(),
                Value::String(chrono::Utc::now().to_rfc3339()),
            );
        }
        crate::services::SettingsService::set_setting(&conn, &key, &tracked)?;
        Ok(tracked)
    }

    async fn sync_to_mangaupdates(
        pool: &DbPool,
        tracker: &TrackerConfig,
        extension_id: &str,
        id: &str,
        title: &str,
        progress_chapter: Option<f64>,
    ) -> Result<Value> {
        let session_token = tracker
            .api_key_2
            .clone()
            .filter(|k| !k.is_empty())
            .ok_or_else(|| anyhow::anyhow!("No MangaUpdates session token configured"))?;

        // Search for the series on MangaUpdates
        let search_results = crate::mangaupdates_api::search_series(title, Some(1))
            .await
            .map_err(|e| anyhow::anyhow!(e))?;
        let series = search_results
            .result
            .and_then(|v| v.into_iter().next())
            .ok_or_else(|| anyhow::anyhow!("Could not find \"{}\" on MangaUpdates", title))?;

        let series_id = series
            .id
            .ok_or_else(|| anyhow::anyhow!("Series has no ID"))?;

        // Determine reading status from progress
        let status = if progress_chapter.unwrap_or(0.0) > 0.0 {
            "reading"
        } else {
            "plan to read"
        };
        let chapters_read = progress_chapter.map(|p| p as i64);

        // Update user's series on MangaUpdates
        let _entry = crate::mangaupdates_api::update_user_series(
            &session_token,
            series_id,
            status,
            None,
            chapters_read,
            None,
        )
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

        let key = format!("tracked_manga_{}_{}", extension_id, id);
        let conn = DbConn::get(pool)?;
        let mut tracked: Value =
            crate::services::SettingsService::get_setting::<Value>(&conn, &key)?
                .unwrap_or_else(|| serde_json::json!({}));
        if let Some(obj) = tracked.as_object_mut() {
            obj.insert(
                "extension_id".to_string(),
                Value::String(extension_id.to_string()),
            );
            obj.insert("ext_id".to_string(), Value::String(id.to_string()));
            obj.insert("title".to_string(), Value::String(title.to_string()));
            obj.insert(
                "mangaupdates_series_id".to_string(),
                serde_json::json!(series_id),
            );
            obj.insert("latest_chapter".to_string(), serde_json::json!(0));
            obj.insert("total_chapters".to_string(), serde_json::json!(false));
            obj.insert("status".to_string(), serde_json::json!(status));
            obj.insert(
                "mangaupdates_title".to_string(),
                serde_json::json!(series.title),
            );
            obj.insert("entry".to_string(), serde_json::json!({}));
            obj.insert(
                "last_synced_at".to_string(),
                Value::String(chrono::Utc::now().to_rfc3339()),
            );
        }
        crate::services::SettingsService::set_setting(&conn, &key, &tracked)?;
        Ok(tracked)
    }
}
