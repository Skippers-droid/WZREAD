use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use anyhow::Result;
use getrandom::getrandom;
use once_cell::sync::Lazy;
use serde_json::Value;

use super::api;
use super::kitsu;
use super::mangaupdates;
use super::api::TrackerConfig;

static DEVICE_KEYS: Lazy<Mutex<HashMap<i64, [u8; 32]>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));
static LEGACY_DB_PATH: OnceLock<PathBuf> = OnceLock::new();
static LEGACY_KEY_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn init_paths(db_path: PathBuf, key_dir: PathBuf) {
    let _ = LEGACY_DB_PATH.set(db_path);
    let _ = LEGACY_KEY_DIR.set(key_dir);
}

fn db_path() -> Result<PathBuf, String> {
    if let Some(account_id) = crate::context::current_account() {
        return crate::db::pool::account_db_path(account_id).map_err(|e| e.to_string());
    }
    LEGACY_DB_PATH
        .get()
        .cloned()
        .ok_or_else(|| "Tracker storage is not initialised".to_string())
}

fn key_dir() -> Result<PathBuf, String> {
    if let Some(account_id) = crate::context::current_account() {
        return crate::db::pool::account_dir(account_id).map_err(|e| e.to_string());
    }
    LEGACY_KEY_DIR
        .get()
        .cloned()
        .ok_or_else(|| "Tracker storage is not initialised".to_string())
}

fn open_conn() -> Result<rusqlite::Connection> {
    let conn = rusqlite::Connection::open(db_path().map_err(anyhow::Error::msg)?)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    Ok(conn)
}

fn settings_get(conn: &rusqlite::Connection, key: &str) -> Result<Option<Value>> {
    let result: std::result::Result<String, rusqlite::Error> =
        conn.query_row("SELECT value FROM settings WHERE key = ?", [key], |row| {
            row.get(0)
        });
    match result {
        Ok(value) => Ok(serde_json::from_str(&value).map_err(anyhow::Error::msg)?),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(anyhow::Error::msg(e)),
    }
}

fn settings_set(conn: &rusqlite::Connection, key: &str, value: &Value) -> Result<()> {
    let value_str = serde_json::to_string(value)?;
    conn.execute(
        r#"
        INSERT INTO settings (key, value)
        VALUES (?, ?)
        ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP
        "#,
        rusqlite::params![key, value_str],
    )?;
    Ok(())
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn from_hex(s: &str) -> std::result::Result<Vec<u8>, String> {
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

fn load_or_create_key() -> std::result::Result<[u8; 32], String> {
    let scope = crate::context::current_account().unwrap_or(0);
    if let Some(key) = DEVICE_KEYS.lock().unwrap().get(&scope).copied() {
        return Ok(key);
    }
    let dir = key_dir()?;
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

    DEVICE_KEYS.lock().unwrap().insert(scope, key);
    Ok(key)
}

pub struct TrackerService;

impl TrackerService {
    pub fn encrypt_key(plain: &str) -> std::result::Result<String, String> {
        if plain.is_empty() {
            return Ok(String::new());
        }
        if let Some(key) = crate::accounts::sensitive_key_current() {
            let ciphertext = crate::accounts::crypto::encrypt_bytes(&key, plain.as_bytes())
                .ok_or_else(|| "Failed to encrypt tracker key".to_string())?;
            return Ok(format!("enc:v2:{}", ciphertext));
        }
        let kek = load_or_create_key()?;
        let nonce_bytes: [u8; 12] = random_bytes();
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&kek));
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), plain.as_bytes())
            .map_err(|e| e.to_string())?;
        Ok(format!("enc:v1:{}:{}", to_hex(&nonce_bytes), to_hex(&ct)))
    }

    pub fn decrypt_key(stored: &str) -> std::result::Result<Option<String>, String> {
        if stored.is_empty() {
            return Ok(None);
        }
        if let Some(rest) = stored.strip_prefix("enc:v2:") {
            let Some(key) = crate::accounts::sensitive_key_current() else {
                tracing::warn!("Profile is locked; cannot decrypt tracker key");
                return Ok(None);
            };
            let Some(plain) = crate::accounts::crypto::decrypt_bytes(&key, rest) else {
                tracing::warn!("Stored tracker API key could not be decrypted with the profile key");
                return Ok(None);
            };
            return Ok(Some(String::from_utf8(plain).map_err(|e| e.to_string())?));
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

    fn load_tracker_config(conn: &rusqlite::Connection, key: &str) -> Result<Option<TrackerConfig>> {
        let val = settings_get(conn, key)?;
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

    pub fn get_mangabaka_tracker_config(
        conn: &rusqlite::Connection,
    ) -> Result<Option<TrackerConfig>> {
        Self::load_tracker_config(conn, "mangabaka_tracker")
    }

    pub fn get_mangaupdates_tracker_config(
        conn: &rusqlite::Connection,
    ) -> Result<Option<TrackerConfig>> {
        Self::load_tracker_config(conn, "mangaupdates_tracker")
    }

    pub fn get_kitsu_tracker_config(
        conn: &rusqlite::Connection,
    ) -> Result<Option<TrackerConfig>> {
        Self::load_tracker_config(conn, "kitsu_tracker")
    }

    pub fn get_all_tracker_configs(conn: &rusqlite::Connection) -> Result<Vec<TrackerConfig>> {
        let mut trackers = Vec::new();
        if let Some(t) = Self::get_mangabaka_tracker_config(conn)? {
            trackers.push(t);
        }
        if let Some(t) = Self::get_mangaupdates_tracker_config(conn)? {
            trackers.push(t);
        }
        if let Some(t) = Self::get_kitsu_tracker_config(conn)? {
            trackers.push(t);
        }
        Ok(trackers)
    }

    pub fn save_mangabaka_tracker_config(
        conn: &rusqlite::Connection,
        tracker: &TrackerConfig,
    ) -> Result<()> {
        Self::store_tracker_config(conn, "mangabaka_tracker", tracker)
    }

    pub fn save_mangaupdates_tracker_config(
        conn: &rusqlite::Connection,
        tracker: &TrackerConfig,
    ) -> Result<()> {
        Self::store_tracker_config(conn, "mangaupdates_tracker", tracker)
    }

    pub fn save_kitsu_tracker_config(
        conn: &rusqlite::Connection,
        tracker: &TrackerConfig,
    ) -> Result<()> {
        Self::store_tracker_config(conn, "kitsu_tracker", tracker)
    }

    pub fn save_tracker_config_by_name(
        conn: &rusqlite::Connection,
        tracker: &TrackerConfig,
    ) -> Result<()> {
        match tracker.name.as_str() {
            "MangaUpdates" => Self::save_mangaupdates_tracker_config(conn, tracker),
            "Kitsu" => Self::save_kitsu_tracker_config(conn, tracker),
            _ => Self::save_mangabaka_tracker_config(conn, tracker),
        }
    }

    fn store_tracker_config(
        conn: &rusqlite::Connection,
        key: &str,
        tracker: &TrackerConfig,
    ) -> Result<()> {
        let mut stored_tracker = tracker.clone();
        if let Some(plain) = stored_tracker.api_key.clone() {
            stored_tracker.api_key = Some(Self::encrypt_key(&plain).map_err(anyhow::Error::msg)?);
        }
        if let Some(plain) = stored_tracker.api_key_2.clone() {
            stored_tracker.api_key_2 =
                Some(Self::encrypt_key(&plain).map_err(anyhow::Error::msg)?);
        }
        let tracker_json = serde_json::to_value(&stored_tracker)?;
        settings_set(conn, key, &tracker_json)?;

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

    pub fn is_kitsu_configured(tracker: &Option<TrackerConfig>) -> bool {
        Self::is_mangaupdates_configured(tracker)
    }

    pub async fn sync_tracked_comic(
        extension_id: &str,
        id: &str,
        title: &str,
        progress_chapter: Option<f64>,
    ) -> Result<Value> {
        let requested_kind: Option<&'static str> = {
            let conn = open_conn()?;
            let key = format!("tracked_manga_{}_{}", extension_id, id);
            let tracked = settings_get(&conn, &key)?;
            let mut kind: Option<&'static str> = None;
            if let Some(obj) = tracked.as_ref().and_then(|t| t.as_object()) {
                match obj.get("tracker").and_then(|v| v.as_str()) {
                    Some("mangabaka") => kind = Some("mangabaka"),
                    Some("mangaupdates") => kind = Some("mangaupdates"),
                    Some("kitsu") => kind = Some("kitsu"),
                    _ => {}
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
            if kind.is_none()
                && tracked
                    .as_ref()
                    .map(|t| t.get("kitsu_manga_id").is_some())
                    .unwrap_or(false)
            {
                kind = Some("kitsu");
            }
            kind
        };

        let candidates: Vec<(&'static str, TrackerConfig)> = {
            let conn = open_conn()?;
            let mut out = Vec::new();
            for (kind, creds, config) in [
                (
                    "mangabaka",
                    false,
                    Self::get_mangabaka_tracker_config(&conn)?,
                ),
                (
                    "mangaupdates",
                    true,
                    Self::get_mangaupdates_tracker_config(&conn)?,
                ),
                ("kitsu", true, Self::get_kitsu_tracker_config(&conn)?),
            ] {
                let Some(t) = config else { continue };
                if !t.enabled {
                    continue;
                }
                let has_credentials = if creds {
                    t.api_key.as_ref().map(|k| !k.is_empty()).unwrap_or(false)
                        && t.api_key_2.as_ref().map(|k| !k.is_empty()).unwrap_or(false)
                } else {
                    t.api_key.as_ref().map(|k| !k.is_empty()).unwrap_or(false)
                };
                if !has_credentials {
                    continue;
                }
                out.push((kind, t));
            }
            out
        };

        if candidates.is_empty() {
            return Err(anyhow::anyhow!("No tracker configured"));
        }

        let targets: Vec<(&'static str, TrackerConfig)> = match requested_kind {
            Some(kind) => candidates.into_iter().filter(|(k, _)| *k == kind).collect(),
            None => candidates,
        };
        if targets.is_empty() {
            return Err(anyhow::anyhow!(
                "Requested tracker is not configured or not enabled"
            ));
        }

        let mut synced_any = false;
        let mut last_error = String::new();
        for (kind, tracker) in &targets {
            let result = match *kind {
                "mangabaka" => {
                    Self::sync_to_mangabaka(tracker, extension_id, id, title, progress_chapter)
                        .await
                }
                "mangaupdates" => {
                    Self::sync_to_mangaupdates(
                        tracker,
                        extension_id,
                        id,
                        title,
                        progress_chapter,
                    )
                    .await
                }
                _ => {
                    Self::sync_to_kitsu(tracker, extension_id, id, title, progress_chapter).await
                }
            };
            match result {
                Ok(_) => synced_any = true,
                Err(e) => {
                    tracing::warn!("{} tracker sync failed: {}", kind, e);
                    last_error = format!("{:#}", e);
                }
            }
        }

        if !synced_any {
            return Err(anyhow::anyhow!(last_error));
        }

        let conn = open_conn()?;
        let key = format!("tracked_manga_{}_{}", extension_id, id);
        let tracked = settings_get(&conn, &key)?.unwrap_or_else(|| serde_json::json!({}));
        Ok(tracked)
    }

    async fn sync_to_mangabaka(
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

        api::verify_mangabaka_key(&api_key)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;

        let series_id = api::match_mangabaka_series_id(title)
            .await
            .map_err(|e| anyhow::anyhow!(e))?
            .ok_or_else(|| anyhow::anyhow!("Could not find \"{}\" on MangaBaka", title))?;

        let mut payload = serde_json::json!({ "state": "reading" });
        if let Some(p) = progress_chapter {
            payload["progress_chapter"] = serde_json::json!(p);
        }
        let entry = api::upsert_library_entry(&api_key, series_id, &payload)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;

        let info = api::get_mangabaka_series_info(series_id)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;

        let key = format!("tracked_manga_{}_{}", extension_id, id);
        let conn = open_conn()?;
        let mut tracked = settings_get(&conn, &key)?.unwrap_or_else(|| serde_json::json!({}));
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
            obj.insert("tracker".to_string(), Value::String("mangabaka".into()));
        }
        settings_set(&conn, &key, &tracked)?;
        Ok(tracked)
    }

    async fn sync_to_mangaupdates(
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

        let search_results = mangaupdates::search_series(title, Some(1))
            .await
            .map_err(|e| anyhow::anyhow!(e))?;
        let series = search_results
            .result
            .and_then(|v| v.into_iter().next())
            .ok_or_else(|| anyhow::anyhow!("Could not find \"{}\" on MangaUpdates", title))?;

        let series_id = series
            .id
            .ok_or_else(|| anyhow::anyhow!("Series has no ID"))?;

        let status = if progress_chapter.unwrap_or(0.0) > 0.0 {
            "Reading"
        } else {
            "Plan to Read"
        };
        let chapters_read = progress_chapter.map(|p| p as i64);

        let _entry = mangaupdates::update_user_series(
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
        let conn = open_conn()?;
        let mut tracked = settings_get(&conn, &key)?.unwrap_or_else(|| serde_json::json!({}));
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
            obj.insert(
                "tracker".to_string(),
                Value::String("mangaupdates".into()),
            );
        }
        settings_set(&conn, &key, &tracked)?;
        Ok(tracked)
    }

    async fn sync_to_kitsu(
        tracker: &TrackerConfig,
        extension_id: &str,
        id: &str,
        title: &str,
        progress_chapter: Option<f64>,
    ) -> Result<Value> {
        let username = tracker
            .api_key
            .clone()
            .filter(|k| !k.is_empty())
            .ok_or_else(|| anyhow::anyhow!("No Kitsu username configured"))?;
        let password = tracker
            .api_key_2
            .clone()
            .filter(|k| !k.is_empty())
            .ok_or_else(|| anyhow::anyhow!("No Kitsu password configured"))?;

        let token = kitsu::login(&username, &password)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;
        let user_id = kitsu::current_user_id(&token)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;

        let results = kitsu::search_manga(title, 1)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;
        let manga = results
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("Could not find \"{}\" on Kitsu", title))?;
        let manga_id = manga
            .id
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Series has no ID"))?;

        let status = if progress_chapter.unwrap_or(0.0) > 0.0 {
            "current"
        } else {
            "planned"
        };
        let progress = progress_chapter.map(|p| p as i64);

        let entry = kitsu::upsert_library_entry(&token, &user_id, &manga_id, status, progress)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;

        let key = format!("tracked_manga_{}_{}", extension_id, id);
        let conn = open_conn()?;
        let mut tracked = settings_get(&conn, &key)?.unwrap_or_else(|| serde_json::json!({}));
        if let Some(obj) = tracked.as_object_mut() {
            obj.insert(
                "extension_id".to_string(),
                Value::String(extension_id.to_string()),
            );
            obj.insert("ext_id".to_string(), Value::String(id.to_string()));
            obj.insert("title".to_string(), Value::String(title.to_string()));
            obj.insert("kitsu_manga_id".to_string(), serde_json::json!(manga_id));
            obj.insert(
                "kitsu_title".to_string(),
                serde_json::json!(manga.canonical_title),
            );
            obj.insert(
                "latest_chapter".to_string(),
                serde_json::json!(manga.chapter_count),
            );
            obj.insert("total_chapters".to_string(), serde_json::json!(false));
            obj.insert("status".to_string(), serde_json::json!(status));
            obj.insert("entry".to_string(), entry);
            obj.insert(
                "last_synced_at".to_string(),
                Value::String(chrono::Utc::now().to_rfc3339()),
            );
            obj.insert("tracker".to_string(), Value::String("kitsu".into()));
        }
        settings_set(&conn, &key, &tracked)?;
        Ok(tracked)
    }
}