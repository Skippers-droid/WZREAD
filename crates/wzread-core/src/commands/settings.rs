use crate::db::DbConn;
use crate::db::DbPool;
use crate::models::UserSettings;
use crate::services::ComicService;
use crate::services::{SettingsService, SourceService};
use crate::sync::tracker::TrackerConfig;
use serde_json::{json, Value};

fn redact_and_migrate_sensitive(
    pool: &DbPool,
    conn: &DbConn,
    obj: &mut serde_json::Map<String, Value>,
) {
    for key in crate::services::store::SENSITIVE_KEYS {
        let plain = obj
            .get(*key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if !plain.is_empty() {
            let _ = crate::accounts::sensitive_set(pool, key, &plain);
            let _ = SettingsService::set_setting(conn, key, &"");
        }
        obj.insert(key.to_string(), Value::String(String::new()));
    }
}

fn attach_source_extensions(conn: &DbConn, sources_value: &mut Value) -> Result<(), String> {
    let Some(arr) = sources_value.as_array_mut() else {
        return Ok(());
    };
    for source in arr.iter_mut() {
        let Some(obj) = source.as_object_mut() else {
            continue;
        };
        let Some(source_id) = obj.get("id").and_then(|v| v.as_i64()) else {
            continue;
        };
        let stored = SourceService::get_loaded_extensions(conn, source_id).unwrap_or_default();
        let extensions: Vec<Value> = stored
            .iter()
            .filter(|e| e.is_active)
            .map(|e| {
                json!({
                    "id": e.extension_id,
                    "name": e.extension_name,
                    "version": e.version,
                    "is_active": e.is_active,
                    "download_status": e.download_status,
                })
            })
            .collect();
        obj.insert("extensions".to_string(), Value::Array(extensions));
    }
    Ok(())
}

fn strip_source_extension_fields(sources_value: &mut Value) {
    let Some(arr) = sources_value.as_array_mut() else {
        return;
    };
    for source in arr.iter_mut() {
        if let Some(obj) = source.as_object_mut() {
            for key in [
                "loaded_extensions",
                "loaded_extensions_active",
                "loaded_extension_ids",
                "download_statuses",
            ] {
                obj.remove(key);
            }
        }
    }
}

fn retain_user_sources(sources_value: &mut Value) {
    if let Some(arr) = sources_value.as_array_mut() {
        arr.retain(|source| {
            !source
                .get("source_link")
                .and_then(|value| value.as_str())
                .map(|link| link.trim_start().starts_with("builtin:"))
                .unwrap_or(false)
        });
    }
}

pub fn build_tracker_status(conn: &DbConn) -> Result<Value, String> {
    let sqlite = conn.conn();
    let mangabaka = crate::sync::tracker::TrackerService::get_mangabaka_tracker_config(sqlite)
        .map_err(|e| e.to_string())?;
    let mangaupdates =
        crate::sync::tracker::TrackerService::get_mangaupdates_tracker_config(sqlite)
            .map_err(|e| e.to_string())?;
    let kitsu =
        crate::sync::tracker::TrackerService::get_kitsu_tracker_config(sqlite)
            .map_err(|e| e.to_string())?;
    let mangabaka_configured =
        crate::sync::tracker::TrackerService::is_mangabaka_configured(&mangabaka);
    let mangaupdates_configured =
        crate::sync::tracker::TrackerService::is_mangaupdates_configured(&mangaupdates);
    let kitsu_configured = crate::sync::tracker::TrackerService::is_kitsu_configured(&kitsu);
    let infos = vec![
        serde_json::json!({
            "name": "MangaBaka",
            "base_url": crate::sync::tracker::api::MANGAKA_BASE_URL,
            "my_path": crate::sync::tracker::api::MANGAKA_MY_PATH,
            "configured": mangabaka_configured,
            "tracker": mangabaka,
        }),
        serde_json::json!({
            "name": "MangaUpdates",
            "base_url": crate::sync::tracker::mangaupdates::MANGAUPDATES_BASE_URL,
            "my_path": "",
            "configured": mangaupdates_configured,
            "tracker": mangaupdates,
        }),
        serde_json::json!({
            "name": "Kitsu",
            "base_url": crate::sync::tracker::kitsu::KITSU_BASE_URL,
            "my_path": "",
            "configured": kitsu_configured,
            "tracker": kitsu,
        }),
    ];
    Ok(serde_json::json!({ "trackers": infos }))
}

pub fn apply_extension_site_policy() {
    let enabled = crate::accounts::system::get_host_setting_bool("allow_unchecked_extension_sites");
    crate::extension::http_proxy::set_allow_unchecked_sites(enabled);
}

pub fn apply_compatibility_layer(pool: &DbPool) {
    let Ok(conn) = DbConn::get(pool) else {
        return;
    };
    let Ok(Some(value)) = SettingsService::get_setting::<Value>(&conn, "compatibility_layer") else {
        return;
    };
    if let Some(layer) = value
        .as_str()
        .and_then(wzsource::compat::layer::parse_compat_layer)
    {
        wzsource::compat::layer::set_compat_layer(layer);
    }
}

pub async fn get_settings(session: Option<String>, section: String) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    get_settings_section(&pool, &section, None)
}

pub fn get_settings_section(
    pool: &DbPool,
    section: &str,
    include: Option<&[String]>,
) -> Result<Value, String> {
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    apply_compatibility_layer(pool);

    match section {
        "all" => {
            let mut map =
                SettingsService::get_all_settings_map(&conn).map_err(|e| e.to_string())?;
            let obj = map
                .as_object_mut()
                .ok_or_else(|| "Settings map is not an object".to_string())?;
            redact_and_migrate_sensitive(pool, &conn, obj);
            let wants = |key: &str| match include {
                None => true,
                Some(keys) => keys.iter().any(|k| k == key),
            };
            if wants("trackers") {
                let tracker_status = build_tracker_status(&conn).map_err(|e| e.to_string())?;
                let list = tracker_status
                    .get("trackers")
                    .cloned()
                    .unwrap_or_else(|| Value::Array(Vec::new()));
                obj.insert("trackers".to_string(), list);
            }
            if wants("sources") {
                let sources = SourceService::get_all_sources(&conn).map_err(|e| e.to_string())?;
                let mut sources_value =
                    serde_json::to_value(sources).map_err(|e| e.to_string())?;
                attach_source_extensions(&conn, &mut sources_value)?;
                strip_source_extension_fields(&mut sources_value);
                retain_user_sources(&mut sources_value);
                obj.insert("sources".to_string(), sources_value);
            }
            if wants("active_extensions") {
                let active_extensions = SourceService::get_active_extensions(&conn)
                    .map_err(|e| e.to_string())?;
                let ext_list: Vec<Value> = active_extensions
                    .iter()
                    .map(|ext| {
                        json!({
                            "id": ext.extension_id,
                            "name": ext.extension_name,
                            "version": ext.version,
                            "is_active": ext.is_active,
                            "download_status": ext.download_status,
                            "source_id": ext.source_id,
                        })
                    })
                    .collect();
                obj.insert(
                    "active_extensions".to_string(),
                    Value::Array(ext_list),
                );
            }
            let novel_reading =
                SettingsService::get_setting::<Value>(&conn, "novel_reading_setting")
                    .map_err(|e| e.to_string())?
                    .unwrap_or(Value::Null);
            let comic_reading =
                SettingsService::get_setting::<Value>(&conn, "comic_reading_setting")
                    .map_err(|e| e.to_string())?
                    .unwrap_or(Value::Null);
            obj.insert("novel_reading_setting".to_string(), novel_reading);
            obj.insert("comic_reading_setting".to_string(), comic_reading);
            if wants("tags") {
                let tags = crate::services::ComicService::get_all_tags(&conn)
                    .map_err(|e| e.to_string())?;
                let tag_list: Vec<Value> = tags
                    .into_iter()
                    .map(|tag| {
                        serde_json::json!({
                            "id": tag.id,
                            "name": tag.name,
                            "color": tag.color,
                            "sort_order": tag.sort_order,
                            "created_at": tag.created_at,
                        })
                    })
                    .collect();
                obj.insert("tags".to_string(), Value::Array(tag_list));
            }
            Ok(map)
        }
        "sources" => {
            let sources = SourceService::get_all_sources(&conn).map_err(|e| e.to_string())?;
            let mut sources_value = serde_json::to_value(sources).map_err(|e| e.to_string())?;
            attach_source_extensions(&conn, &mut sources_value)?;
            strip_source_extension_fields(&mut sources_value);
            retain_user_sources(&mut sources_value);
            Ok(json!({ "section": "sources", "sources": sources_value }))
        }
        "trackers" => {
            let mut tracker_status = build_tracker_status(&conn).map_err(|e| e.to_string())?;
            if let Some(obj) = tracker_status.as_object_mut() {
                obj.insert("section".to_string(), json!("trackers"));
            }
            Ok(tracker_status)
        }
        "network" => Ok(json!({
            "section": "network",
        })),
        "library" => {
            let cache_enabled =
                SettingsService::get_setting::<bool>(&conn, "library_cache_enabled")
                    .map_err(|e| e.to_string())?
                    .unwrap_or(true);

            let indexing_enabled =
                SettingsService::get_setting::<bool>(&conn, "library_indexing_enabled")
                    .map_err(|e| e.to_string())?
                    .unwrap_or(true);

            Ok(json!({
                "section": "library",
                "cache_enabled": cache_enabled,
                "indexing_enabled": indexing_enabled,
            }))
        }
        _ => Err(format!("Unknown section: {}", section)),
    }
}

pub async fn save_settings(session: Option<String>, settings: UserSettings) -> Result<(), String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    SettingsService::save_user_settings(&conn, &settings).map_err(|e| e.to_string())
}

pub async fn get_user_agent(session: Option<String>) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let agent = SettingsService::get_user_agent(&conn).map_err(|e| e.to_string())?;
    serde_json::to_value(&agent).map_err(|e| e.to_string())
}

pub async fn save_user_agent(session: Option<String>, user_agent: String) -> Result<(), String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    SettingsService::save_user_agent(&conn, &user_agent).map_err(|e| e.to_string())
}

pub async fn get_setting(session: Option<String>, key: String) -> Result<Value, String> {
    if crate::accounts::system::is_host_setting(&key) {
        return crate::accounts::system::get_host_setting(&key).map(|value| value.unwrap_or(Value::Null));
    }
    let pool = match crate::accounts::pool_for_session(session.as_deref()) {
        Ok(pool) => pool,
        Err(_) => return Ok(Value::Null),
    };
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let value = SettingsService::get_setting::<Value>(&conn, &key).map_err(|e| e.to_string())?;
    serde_json::to_value(&value).map_err(|e| e.to_string())
}

pub async fn set_setting(
    session: Option<String>,
    key: String,
    value: String,
) -> Result<Value, String> {
    if crate::accounts::system::is_host_setting(&key) {
        let parsed = serde_json::from_str::<Value>(&value).unwrap_or(Value::String(value));
        crate::accounts::system::set_host_setting(&key, &parsed)?;
        if key == "allow_unchecked_extension_sites" || key == "web_access_enabled" {
            apply_extension_site_policy();
        }
        return Ok(serde_json::json!({ "success": true }));
    }
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    SettingsService::set_setting(&conn, &key, &value).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "success": true }))
}

pub async fn get_trackers(session: Option<String>) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    build_tracker_status(&conn)
}

pub async fn set_tracker(session: Option<String>, tracker: TrackerConfig) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let sqlite = conn.conn();

    if tracker.name == "MangaUpdates" {
        crate::sync::tracker::TrackerService::save_mangaupdates_tracker_config(sqlite, &tracker)
            .map_err(|e| e.to_string())?;
    } else if tracker.name == "Kitsu" {
        crate::sync::tracker::TrackerService::save_kitsu_tracker_config(sqlite, &tracker)
            .map_err(|e| e.to_string())?;
    } else {
        crate::sync::tracker::TrackerService::save_mangabaka_tracker_config(sqlite, &tracker)
            .map_err(|e| e.to_string())?;
    }

    if let Some(api_key) = tracker.api_key.clone().filter(|k| !k.is_empty()) {
        if tracker.name == "MangaUpdates" {
            if let Some(password) = tracker.api_key_2.clone().filter(|k| !k.is_empty()) {
                crate::sync::tracker::mangaupdates::login(&api_key, &password)
                    .await
                    .map_err(|e| e.to_string())?;
            }
        } else if tracker.name == "Kitsu" {
            if let Some(password) = tracker.api_key_2.clone().filter(|k| !k.is_empty()) {
                crate::sync::tracker::kitsu::login(&api_key, &password)
                    .await
                    .map_err(|e| e.to_string())?;
            }
        } else {
            crate::sync::tracker::api::verify_mangabaka_key(&api_key)
                .await
                .map_err(|e| e.to_string())?;
        }
    }

    Ok(json!({
        "success": true,
    }))
}

pub async fn get_version() -> Result<String, String> {
    Ok(std::env!("CARGO_PKG_VERSION").to_string())
}

pub async fn get_app_state(session: Option<String>) -> Result<Value, String> {
    let pool = match crate::accounts::pool_for_session(session.as_deref()) {
        Ok(pool) => pool,
        Err(_) => {
            return Ok(serde_json::json!({ "initialized": true, "comic_count": 0 }));
        }
    };
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;

    let initialized = match SettingsService::get_setting::<String>(&conn, "app_initialized") {
        Ok(Some(val)) => val == "true",
        _ => false,
    };

    let comics = ComicService::get_all_comics(&conn).map_err(|e| e.to_string())?;

    Ok(serde_json::json!({
        "initialized": initialized,
        "comic_count": comics.len(),
    }))
}

pub async fn save_initial_settings(
    session: Option<String>,
    language: String,
    storage_dir: String,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;

    SettingsService::set_setting(&conn, "app_language", &language).map_err(|e| e.to_string())?;

    SettingsService::set_setting(&conn, "storage_dir", &storage_dir).map_err(|e| e.to_string())?;

    SettingsService::set_setting(&conn, "app_initialized", &"true".to_string())
        .map_err(|e| e.to_string())?;

    Ok(serde_json::json!({ "success": true }))
}

pub async fn finish_onboarding(
    session: Option<String>,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;

    SettingsService::set_setting(&conn, "app_initialized", &"true".to_string())
        .map_err(|e| e.to_string())?;

    Ok(serde_json::json!({
        "success": true,
        "runtime_enabled": true,
    }))
}

pub async fn server_info() -> Result<Value, String> {
    server_info_impl().await
}

async fn server_info_impl() -> Result<Value, String> {
    Ok(match crate::context::server_info() {
        Some((url, token)) => serde_json::json!({ "url": url, "token": token }),
        None => Value::Null,
    })
}

pub async fn get_tracked_comics(session: Option<String>) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;

    let all = SettingsService::get_all_settings_map(&conn).map_err(|e| e.to_string())?;
    let mut tracked_entries: Vec<serde_json::Value> = Vec::new();
    if let Some(map) = all.as_object() {
        for (key, value) in map {
            if let Some(rest) = key.strip_prefix("tracked_manga_") {
                if let Some((ext_id, comic_id)) = rest.rsplit_once('_') {
                    let mut entry = value.clone();
                    if entry.is_null() || !entry.is_object() {
                        entry = serde_json::json!({});
                    }
                    if let Some(obj) = entry.as_object_mut() {
                        obj.entry("extension_id")
                            .or_insert(serde_json::Value::String(ext_id.to_string()));
                        obj.entry("id")
                            .or_insert(serde_json::Value::String(comic_id.to_string()));
                        obj.entry("ext_id")
                            .or_insert(serde_json::Value::String(comic_id.to_string()));
                    }
                    tracked_entries.push(entry);
                }
            }
        }
    }

    let db_comics = ComicService::get_all_comics(&conn).map_err(|e| e.to_string())?;
    let mut enriched = Vec::new();
    for entry in tracked_entries {
        let ext_id = entry
            .get("extension_id")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let comic_id = entry.get("id").and_then(|v| v.as_str()).unwrap_or("");

        let mut merged = entry.clone();

        if merged.get("latest_chapter_date").is_none() {
            if let Some(last_updated) = merged.get("last_updated_at").and_then(|v| v.as_str()) {
                merged["latest_chapter_date"] = Value::String(last_updated.to_string());
            }
        }

        if let Some(db_comic) = db_comics
            .iter()
            .find(|c| c.extension_id == ext_id && c.ext_id == comic_id)
        {
            if let Some(cover) = &db_comic.cover {
                merged["cover"] = Value::String(cover.clone());
            }
            if merged.get("title").and_then(|v| v.as_str()).is_none() {
                merged["title"] = serde_json::to_value(&db_comic.title).unwrap_or(Value::Null);
            }
            if merged.get("status").and_then(|v| v.as_str()).is_none() {
                merged["status"] =
                    serde_json::to_value(db_comic.status.as_deref()).unwrap_or(Value::Null);
            }
            if merged
                .get("published_date")
                .and_then(|v| v.as_str())
                .is_none()
            {
                merged["published_date"] =
                    serde_json::to_value(db_comic.published_date.as_deref()).unwrap_or(Value::Null);
            }
            if merged
                .get("next_check_at")
                .and_then(|v| v.as_str())
                .is_none()
            {
                merged["next_check_at"] =
                    serde_json::to_value(db_comic.next_check_at.as_deref()).unwrap_or(Value::Null);
            }

            if merged.get("latest_chapter_date").is_none() {
                merged["latest_chapter_date"] =
                    serde_json::to_value(db_comic.latest_chapter_date.as_deref())
                        .unwrap_or(Value::Null);
            }
        }
        enriched.push(merged);
    }

    Ok(serde_json::to_value(enriched).map_err(|e| e.to_string())?)
}