use crate::db::{DbConn, DbPool};
use crate::models::*;
use crate::services::store::is_sensitive_key;
use crate::services::{ComicService, SettingsService, SourceService};
use anyhow::{anyhow, Result};
use chrono::Utc;
use rusqlite::params;
use serde_json::{json, Map, Value};
use crate::sync::tracker::api::{fetch_mangabaka_library, MANGAKA_BASE_URL};
use crate::sync::tracker::TrackerService;

pub fn backup_category_wanted(include: Option<&[String]>, category: &str) -> bool {
    match include {
        None => true,
        Some(list) => list.iter().any(|c| c == category),
    }
}

fn parse_csv(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(s)) => s
            .split(',')
            .filter(|p| !p.is_empty())
            .map(|p| p.to_string())
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_bool_csv(value: Option<&Value>) -> Vec<bool> {
    match value {
        Some(Value::String(s)) => s
            .split(',')
            .filter(|p| !p.is_empty())
            .map(|p| p.eq_ignore_ascii_case("1") || p.eq_ignore_ascii_case("true"))
            .collect(),
        _ => Vec::new(),
    }
}

fn normalize_title_for_match(title: &str) -> String {
    title.trim().to_lowercase()
}

pub struct BackupService;

impl BackupService {
    pub fn get_backup_data(
        conn: &DbConn,
        include: Option<&[String]>,
    ) -> Result<Value, anyhow::Error> {
        let mut obj = Map::new();

        if backup_category_wanted(include, "sources") {
            let sources = SourceService::get_all_sources(conn)?;
            obj.insert(
                "sources".to_string(),
                json!({
                    "data": serde_json::to_value(sources)?,
                    "last_updated": Utc::now().timestamp_millis(),
                }),
            );
        }

        if backup_category_wanted(include, "trackers") {
            let tracker_val = SettingsService::get_setting::<Value>(conn, "mangabaka_tracker")?
                .unwrap_or(Value::Null);
            let api_key_val = SettingsService::get_setting::<Value>(conn, "mangabaka_api_key")?
                .unwrap_or(Value::Bool(false));
            let has_key = api_key_val.as_bool().unwrap_or(false)
                || api_key_val.as_str().map(|s| !s.is_empty()).unwrap_or(false);
            obj.insert(
                "trackers".to_string(),
                json!({
                    "data": json!({
                        "tracker": tracker_val,
                        "api_key": has_key,
                        "base_url": MANGAKA_BASE_URL,
                    }),
                    "last_updated": Utc::now().timestamp_millis(),
                }),
            );
        }

        if backup_category_wanted(include, "comics") {
            let comics = ComicService::get_all_comics(conn)?;
            obj.insert(
                "comics".to_string(),
                json!({
                    "data": serde_json::to_value(comics)?,
                    "last_updated": Utc::now().timestamp_millis(),
                }),
            );
        }

        if backup_category_wanted(include, "tags") {
            let tags = ComicService::get_all_tags(conn)?;
            obj.insert(
                "tags".to_string(),
                json!({
                    "data": serde_json::to_value(tags)?,
                    "last_updated": Utc::now().timestamp_millis(),
                }),
            );
        }

        if backup_category_wanted(include, "tracked") {
            let tracked = Self::collect_tracked_entries(conn)?;
            obj.insert(
                "tracked".to_string(),
                json!({
                    "data": serde_json::to_value(tracked)?,
                    "last_updated": Utc::now().timestamp_millis(),
                }),
            );
        }

        if backup_category_wanted(include, "reading_history") {
            let reading_history = Self::collect_reading_history(conn)?;
            obj.insert(
                "reading_history".to_string(),
                json!({
                    "data": serde_json::to_value(reading_history)?,
                    "last_updated": Utc::now().timestamp_millis(),
                }),
            );
        }

        if backup_category_wanted(include, "settings") {
            let settings = SettingsService::get_all_settings_map(conn)?;
            obj.insert(
                "settings".to_string(),
                json!({
                    "data": settings,
                    "last_updated": Utc::now().timestamp_millis(),
                }),
            );
        }

        Ok(Value::Object(obj))
    }

    pub fn restore_backup(conn: &DbConn, data: &Value) -> Result<(), anyhow::Error> {
        if let Some(obj) = data.as_object() {
            let data_of = |key: &str| obj.get(key).and_then(|v| v.get("data"));

            if let Some(sources) = data_of("sources").and_then(|v| v.as_array()) {
                for source in sources {
                    restore_source(conn, source)?;
                }
            }

            if let Some(trackers) = data_of("trackers") {
                if let Some(tracker) = trackers.get("tracker").and_then(|v| v.as_object()) {
                    let tracker_json = serde_json::to_value(tracker)?;
                    SettingsService::set_setting(conn, "mangabaka_tracker", &tracker_json)?;
                }
                let has_key = trackers
                    .get("api_key")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                SettingsService::set_setting(conn, "mangabaka_api_key", &has_key)?;
            }

            if let Some(comics) = data_of("comics").and_then(|v| v.as_array()) {
                for comic in comics {
                    let input = comic_to_save_input(comic)?;
                    let ext_id = input.extension_id.clone();
                    let comic_id = input.id.clone();
                    let should_overwrite = if let Some(existing) =
                        ComicService::get_comic(conn, &ext_id, &comic_id)?
                    {
                        let backup_chapters = input.latest_chapter.unwrap_or(0);
                        let local_chapters = existing.latest_chapter.unwrap_or(0);
                        if backup_chapters > local_chapters {
                            true
                        } else if backup_chapters == local_chapters {
                            true
                        } else {
                            false
                        }
                    } else {
                        true
                    };
                    if should_overwrite {
                        ComicService::save_comic(conn, input)?;
                    }
                }
            }

            if let Some(tags) = data_of("tags").and_then(|v| v.as_array()) {
                for tag in tags {
                    restore_tag(conn, tag)?;
                }
            }

            if let Some(tracked) = data_of("tracked").and_then(|v| v.as_array()) {
                for entry in tracked {
                    if let (Some(ext_id), Some(id)) = (
                        entry.get("extension_id").and_then(|v| v.as_str()),
                        entry.get("id").and_then(|v| v.as_str()),
                    ) {
                        let key = format!("tracked_manga_{}_{}", ext_id, id);
                        SettingsService::set_setting(conn, &key, entry)?;
                    }
                }
            }

            if let Some(reading_history) = data_of("reading_history").and_then(|v| v.as_array()) {
                for entry in reading_history {
                    let extension_id = entry
                        .get("extension_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let ext_id = entry
                        .get("ext_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let history = entry
                        .get("history")
                        .cloned()
                        .ok_or_else(|| anyhow!("reading history entry has no history"))?;
                    let history_str = serde_json::to_string(&history)?;
                    conn.conn().execute(
                        r#"
                        INSERT INTO reading_history_ext (extension_id, ext_id, history)
                        VALUES (?, ?, ?)
                        ON CONFLICT(extension_id, ext_id)
                        DO UPDATE SET history = excluded.history
                        "#,
                        params![extension_id, ext_id, history_str],
                    )?;
                }
            }

            if let Some(settings) = data_of("settings").and_then(|v| v.as_object()) {
                for (key, value) in settings {
                    if is_sensitive_key(key) {
                        continue;
                    }
                    SettingsService::set_setting(conn, key, value)?;
                }
            }
        }
        Ok(())
    }

    pub fn import_backup_manga(conn: &DbConn, data: &Value) -> Result<Vec<Value>, anyhow::Error> {
        if data.get("backupManga").is_none() {
            Self::restore_backup(conn, data)?;
            return Ok(Vec::new());
        }

        let items = data
            .get("backupManga")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut created = Vec::new();
        for item in items {
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let url = item.get("url").and_then(|v| v.as_str()).unwrap_or("");
            let ext_id = url.trim_start_matches('/').to_string();
            let id = ext_id.clone();
            let slug = if ext_id.is_empty() {
                "untitled".to_string()
            } else {
                ext_id.clone()
            };

            let status = match item.get("status") {
                Some(Value::String(s)) => Some(s.clone()),
                Some(Value::Number(n)) => match n.as_i64() {
                    Some(1) => Some("Ongoing".to_string()),
                    Some(2) => Some("Completed".to_string()),
                    _ => None,
                },
                _ => None,
            };

            let mut latest_chapter: Option<i64> = None;
            let mut latest_chapter_date: Option<String> = None;
            if let Some(chapters) = item.get("chapters").and_then(|v| v.as_array()) {
                for chapter in chapters {
                    if let Some(n) = chapter.get("chapterNumber").and_then(|v| v.as_i64()) {
                        if latest_chapter.map_or(true, |m| n > m) {
                            latest_chapter = Some(n);
                        }
                    }
                    if let Some(d) = chapter
                        .get("dateUpload")
                        .or_else(|| chapter.get("dateFetch"))
                        .and_then(|v| v.as_str())
                    {
                        if latest_chapter_date.as_deref().map_or(true, |m| d > m) {
                            latest_chapter_date = Some(d.to_string());
                        }
                    }
                }
            }

            let input = SaveComicInput {
                extension_id: String::new(),
                id: id.clone(),
                slug,
                title,
                alt_title: None,
                author: item
                    .get("author")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                description: item
                    .get("description")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                cover: item
                    .get("thumbnailUrl")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                status,
                type_: None,
                favorite: Some(false),
                tag_id: None,
                latest_chapter,
                latest_chapter_date,
                published_date: item
                    .get("dateAdded")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                chapters_synced_at: None,
                fail_count: Some(0),
                last_check_error: None,
            };
            let comic = ComicService::save_comic(conn, input)?;
            created.push(serde_json::to_value(&comic)?);
        }
        Ok(created)
    }

    pub fn import_mihon_backup(conn: &DbConn, bytes: &[u8]) -> Result<Vec<Value>, anyhow::Error> {
        use std::io::Read;
        let decompressed: Vec<u8> = if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
            let mut decoder = flate2::read::GzDecoder::new(bytes);
            let mut out = Vec::new();
            decoder.read_to_end(&mut out)?;
            out
        } else {
            bytes.to_vec()
        };

        let mut manga: Vec<Value> = Vec::new();
        let mut categories: Vec<Value> = Vec::new();
        let mut pos = 0usize;
        while pos < decompressed.len() {
            let (tag, next) = protobuf_varint(&decompressed, pos)?;
            pos = next;
            let field = tag >> 3;
            let wire = tag & 0x7;
            match wire {
                0 => {
                    let (_, n) = protobuf_varint(&decompressed, pos)?;
                    pos = n;
                }
                1 => {
                    if pos + 8 > decompressed.len() {
                        return Err(anyhow!("Truncated Mihon backup"));
                    }
                    pos += 8;
                }
                5 => {
                    if pos + 4 > decompressed.len() {
                        return Err(anyhow!("Truncated Mihon backup"));
                    }
                    pos += 4;
                }
                2 => {
                    let (len, n) = protobuf_varint(&decompressed, pos)?;
                    pos = n;
                    let end = pos
                        .checked_add(len as usize)
                        .ok_or_else(|| anyhow!("Mihon backup length overflow"))?;
                    if end > decompressed.len() {
                        return Err(anyhow!("Truncated Mihon backup"));
                    }
                    if field == 1 {
                        manga.push(parse_backup_manga(&decompressed[pos..end])?);
                    } else if field == 2 {
                        if let Some(category) = parse_backup_category(&decompressed[pos..end]) {
                            categories.push(category);
                        }
                    }
                    pos = end;
                }
                _ => return Err(anyhow!("Unsupported Mihon backup wire type {}", wire)),
            }
        }

        if manga.is_empty() {
            return Err(anyhow!("No manga entries found in this Mihon backup"));
        }
        let data = json!({ "backupManga": manga });
        let created = Self::import_backup_manga(conn, &data)?;
        Self::import_backup_categories(conn, &categories)?;
        Self::import_backup_history(conn, &created, &data)?;
        Ok(created)
    }

    fn import_backup_categories(conn: &DbConn, categories: &[Value]) -> Result<(), anyhow::Error> {
        for category in categories {
            let name = category
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            if ComicService::get_all_tags(conn)?
                .iter()
                .any(|tag| tag.name.trim().eq_ignore_ascii_case(&name))
            {
                continue;
            }
            ComicService::save_tag(
                conn,
                crate::models::SaveTagInput {
                    id: None,
                    name,
                    color: None,
                    sort_order: category.get("order").and_then(|v| v.as_i64()),
                },
            )?;
        }
        Ok(())
    }

    fn import_backup_history(
        conn: &DbConn,
        created: &[Value],
        data: &Value,
    ) -> Result<(), anyhow::Error> {
        let by_title: std::collections::HashMap<String, &Value> = created
            .iter()
            .filter_map(|c| {
                c.get("title")
                    .and_then(|v| v.as_str())
                    .map(|t| (normalize_title_for_match(t), c))
            })
            .collect();
        let items = data
            .get("backupManga")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        for item in items {
            let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let ext_id = item.get("url").and_then(|v| v.as_str()).unwrap_or("").trim_start_matches('/');
            if title.is_empty() || ext_id.is_empty() {
                continue;
            }
            let Some(comic) = by_title.get(&normalize_title_for_match(title)) else {
                continue;
            };
            let cover = comic.get("cover").and_then(|v| v.as_str()).map(str::to_string);
            let chapter_numbers: std::collections::HashMap<String, i64> = item
                .get("chapters")
                .and_then(|v| v.as_array())
                .map(|chapters| {
                    chapters
                        .iter()
                        .filter_map(|c| {
                            let url = c.get("url").and_then(|v| v.as_str())?.to_string();
                            let number = c.get("chapterNumber").and_then(|v| v.as_f64())?;
                            Some((url, number as i64))
                        })
                        .collect()
                })
                .unwrap_or_default();

            let mut history: std::collections::BTreeMap<String, Value> = std::collections::BTreeMap::new();
            if let Some(entries) = item.get("history").and_then(|v| v.as_array()) {
                for entry in entries {
                    let chapter_url = entry
                        .get("url")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .unwrap_or_default();
                    if chapter_url.is_empty() {
                        continue;
                    }
                    if history.contains_key(&chapter_url) {
                        continue;
                    }
                    let read_at = entry
                        .get("lastRead")
                        .and_then(|v| v.as_i64())
                        .map(protobuf_epoch_ms)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| Utc::now().to_rfc3339());
                    history.insert(
                        chapter_url.clone(),
                        json!({
                            "chapter_number": chapter_numbers.get(&chapter_url).copied().unwrap_or(0),
                            "chapter_slug": chapter_url,
                            "title": title,
                            "page_number": entry.get("lastPageRead").and_then(|v| v.as_i64()).unwrap_or(0),
                            "read_at": read_at,
                            "cover": cover,
                        }),
                    );
                }
            }
            if history.is_empty() {
                continue;
            }
            let history_json = serde_json::to_string(&history)?;
            conn.conn().execute(
                r#"
                INSERT INTO reading_history_ext (extension_id, ext_id, history, updated_at)
                VALUES ('', ?, ?, CURRENT_TIMESTAMP)
                ON CONFLICT(extension_id, ext_id) DO UPDATE SET
                    history = excluded.history,
                    updated_at = CURRENT_TIMESTAMP
                "#,
                params![ext_id, history_json],
            )?;
        }
        Ok(())
    }

    pub fn get_unassigned_comics(conn: &DbConn) -> Result<Vec<Comic>, anyhow::Error> {
        let comics = ComicService::get_all_comics(conn)?;
        let mut seen = std::collections::HashSet::new();
        Ok(comics
            .into_iter()
            .filter(|c| c.extension_id.trim().is_empty())
            .filter(|c| seen.insert(normalize_title_for_match(&c.title)))
            .collect())
    }

    pub fn delete_unmigrated_comic(conn: &DbConn, comic_id: i64) -> Result<(), anyhow::Error> {
        ComicService::delete_comic(conn, comic_id).map_err(|e| e.into())
    }


    pub fn assign_unmigrated_comic(
        conn: &DbConn,
        comic_id: i64,
        extension_id: &str,
    ) -> Result<Comic, anyhow::Error> {
        let comic = ComicService::get_comic_by_id(conn, comic_id)?
            .ok_or_else(|| anyhow!("Unmigrated comic not found: {}", comic_id))?;
        if !comic.extension_id.trim().is_empty() {
            anyhow::bail!("Comic {} is already assigned to a source", comic_id);
        }
        conn.conn().execute(
            "UPDATE comics SET extension_id = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
            params![extension_id, comic_id],
        )?;
        let updated = ComicService::get_comic_by_id(conn, comic_id)?
            .ok_or_else(|| anyhow!("Failed to reload comic after assignment"))?;
        Ok(updated)
    }

    pub fn auto_migrate(conn: &DbConn) -> Result<Value, anyhow::Error> {
        let unassigned = Self::get_unassigned_comics(conn)?;
        let all_comics = ComicService::get_all_comics(conn)?;
        let running: std::collections::HashSet<String> =
            SourceService::get_running_extensions(conn)
                .unwrap_or_default()
                .into_iter()
                .collect();
        let mut by_ext_id: Vec<(String, String)> = Vec::new();
        let mut title_to_ext_ids: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();

        for comic in &all_comics {
            if !comic.extension_id.trim().is_empty()
                && running.contains(&comic.extension_id)
            {
                by_ext_id.push((comic.ext_id.clone(), comic.extension_id.clone()));
                let norm = normalize_title_for_match(&comic.title);
                title_to_ext_ids
                    .entry(norm.clone())
                    .or_default()
                    .push(comic.extension_id.clone());
            }
        }

        let mut migrated: Vec<Value> = Vec::new();
        let mut auto_assigned: i64 = 0;
        let mut needs_choice: i64 = 0;

        let mut migrated_tag_id: Option<i64> = None;
        if auto_assigned > 0 {
            let migrated_tag = ComicService::save_tag(
                conn,
                crate::models::SaveTagInput {
                    id: None,
                    name: "Migrated".to_string(),
                    color: None,
                    sort_order: None,
                },
            )
            .ok();
            migrated_tag_id = migrated_tag.map(|t| t.id);
        }

        for comic in &unassigned {
            let mut migration_info = serde_json::to_value(&comic)?;
            let norm_title = normalize_title_for_match(&comic.title);
            let mut extension_id: Option<String> = None;

            let mut conflict = false;
            if let Some(existing) = by_ext_id.iter().find(|(ext_id, _)| *ext_id == comic.ext_id) {
                extension_id = Some(existing.1.clone());
            } else if let Some(matching_ext_ids) = title_to_ext_ids.get(&norm_title) {
                if matching_ext_ids.len() == 1 {
                    extension_id = Some(matching_ext_ids[0].clone());
                } else if matching_ext_ids.len() > 1 {
                    conflict = true;
                    migration_info["needs_choice"] = json!(true);
                    migration_info["candidate_extensions"] = json!(matching_ext_ids);
                    needs_choice += 1;
                }
            }

            if let Some(ext_id) = extension_id {
                let already_assigned = ComicService::get_comic(conn, &ext_id, &comic.ext_id)?
                    .map(|existing| existing.id != comic.id)
                    .unwrap_or(false);
                if already_assigned {
                    migration_info["migrated"] = json!(false);
                    migration_info["conflict"] = json!(true);
                    migration_info["reason"] = json!(
                        "A comic with this id is already assigned to that extension"
                    );
                    needs_choice += 1;
                } else {
                    conn.conn().execute(
                        "UPDATE comics SET extension_id = ? WHERE id = ?",
                        params![ext_id, comic.id],
                    )?;
                    if let Some(tag_id) = migrated_tag_id {
                        let _ = conn.conn().execute(
                            "UPDATE comics SET tag_id = ? WHERE id = ?",
                            params![tag_id, comic.id],
                        );
                    }
                    migration_info["extension_id"] = json!(ext_id);
                    migration_info["migrated"] = json!(true);
                    auto_assigned += 1;
                }
            } else if conflict {
                migration_info["migrated"] = json!(false);
                migration_info["conflict"] = json!(true);
                migration_info["reason"] = json!("Title exists on multiple extensions. Pick one.");
            } else {
                migration_info["migrated"] = json!(false);
                migration_info["conflict"] = json!(false);
                migration_info["reason"] = json!("No matching extension found");
            }

            migrated.push(migration_info);
        }

        let mut issues: Vec<Value> = Vec::new();
        if needs_choice > 0 {
            issues.push(json!({
                "type": "duplicate_titles",
                "count": needs_choice,
                "message": format!(
                    "{} comic(s) have the same title on multiple extensions. Please choose an extension.",
                    needs_choice
                )
            }));
        }

        Ok(json!({
            "auto_assigned": auto_assigned,
            "needs_choice": needs_choice,
            "conflicts": needs_choice,
            "total": unassigned.len(),
            "migrated": migrated,
            "issues": issues
        }))
    }

    pub async fn auto_migrate_with_mangabaka(pool: &DbPool) -> Result<Value, anyhow::Error> {
        let conn = DbConn::get(pool)?;
        let mut result = Self::auto_migrate(&conn)?;
        let remaining = Self::get_unassigned_comics(&conn)?;

        let mut auto_assigned = result
            .get("auto_assigned")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let mut searched = 0usize;
        let mut assigned = 0usize;

        for comic in &remaining {
            if searched >= 200 {
                break;
            }
            searched += 1;
            let matched = match crate::sync::tracker::api::match_mangabaka_series(&comic.title)
                .await
            {
                Ok(id) => id,
                Err(_) => continue,
            };
            let Some(matched) = matched else {
                continue;
            };
            let target_ext_id = matched.id.to_string();
            let taken = ComicService::get_comic(&conn, "mangabaka", &target_ext_id)?
                .map(|existing| existing.id != comic.id)
                .unwrap_or(false);
            if taken {
                continue;
            }
            let updated = conn.conn().execute(
                "UPDATE comics SET extension_id = 'mangabaka', ext_id = ?1, cover = COALESCE(?2, cover), description = COALESCE(?3, description) WHERE id = ?4",
                params![
                    target_ext_id,
                    matched.cover,
                    matched.description,
                    comic.id
                ],
            )?;
            if updated > 0 {
                assigned += 1;
                auto_assigned += 1;
                if let Some(list) = result
                    .get_mut("migrated")
                    .and_then(|v| v.as_array_mut())
                {
                    for entry in list {
                        if entry.get("id").and_then(|v| v.as_i64()) == Some(comic.id) {
                            entry["extension_id"] = serde_json::json!("mangabaka");
                            entry["ext_id"] = serde_json::json!(matched.id.to_string());
                            entry["migrated"] = serde_json::json!(true);
                            entry["conflict"] = serde_json::json!(false);
                            entry["needs_choice"] = serde_json::json!(false);
                            entry["matched_source"] = serde_json::json!("mangabaka");
                            break;
                        }
                    }
                }
            }
        }

        if let Some(obj) = result.as_object_mut() {
            obj.insert("auto_assigned".into(), serde_json::json!(auto_assigned));
            obj.insert("mangabaka_searched".into(), serde_json::json!(searched));
            obj.insert("mangabaka_matched".into(), serde_json::json!(assigned));
        }
        Ok(result)
    }

    pub fn import_bookmarks(conn: &DbConn, html: &str) -> Result<Vec<Value>, anyhow::Error> {
        let mut created: Vec<Value> = Vec::new();
        let lower = html.to_ascii_lowercase();
        let mut search_from: usize = 0;

        while let Some(a_start_rel) = lower[search_from..].find("<a ") {
            let a_start = search_from + a_start_rel;
            let gt_rel = html[a_start..]
                .find('>')
                .ok_or_else(|| anyhow!("malformed bookmark anchor tag: missing '>'"))?;
            let gt = a_start + gt_rel + 1;
            let tag = &html[a_start..gt];

            let href = extract_bookmark_href(tag);

            let close_rel = lower[gt..]
                .find("</a>")
                .ok_or_else(|| anyhow!("malformed bookmark anchor tag: missing '</a>'"))?;
            let close = gt + close_rel;
            let title = html[gt..close].trim().to_string();

            if href.is_empty() && title.is_empty() {
                search_from = close + 4;
                continue;
            }

            let ext_id = href.trim_start_matches('/').to_string();
            let id = ext_id.clone();
            let slug = if ext_id.is_empty() {
                "untitled".to_string()
            } else {
                ext_id.clone()
            };

            let input = SaveComicInput {
                extension_id: String::new(),
                id,
                slug,
                title,
                alt_title: None,
                author: None,
                description: None,
                cover: None,
                status: None,
                type_: None,
                favorite: Some(false),
                tag_id: None,
                latest_chapter: None,
                latest_chapter_date: None,
                published_date: None,
                chapters_synced_at: None,
                fail_count: Some(0),
                last_check_error: None,
            };

            let comic = ComicService::save_comic(conn, input)?;
            created.push(serde_json::to_value(&comic)?);

            search_from = close + 4;
        }

        Ok(created)
    }

    pub async fn migrate_mangabaka_library(pool: &DbPool) -> Result<i64, String> {
        let api_key = {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let tracker =
                TrackerService::get_mangabaka_tracker_config(conn.conn()).map_err(|e| e.to_string())?;
            let tracker =
                tracker.ok_or_else(|| "MangaBaka tracker is not configured".to_string())?;
            let api_key = tracker
                .api_key
                .ok_or_else(|| "No MangaBaka API key configured".to_string())?;
            if api_key.is_empty() {
                return Err("MangaBaka API key is not configured".to_string());
            }
            api_key
        };

        let entries = fetch_mangabaka_library(&api_key).await?;

        let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
        let mut count: i64 = 0;
        for entry in &entries {
            let input = library_entry_to_comic_input(entry);
            ComicService::save_comic(&conn, input).map_err(|e| e.to_string())?;
            count += 1;
        }
        Ok(count)
    }

    fn collect_tracked_entries(conn: &DbConn) -> Result<Vec<Value>, anyhow::Error> {
        let all = SettingsService::get_all_settings_map(conn)?;
        let mut entries = Vec::new();
        if let Some(map) = all.as_object() {
            for (key, value) in map {
                if key.starts_with("tracked_manga_") {
                    entries.push(value.clone());
                }
            }
        }
        Ok(entries)
    }

    fn collect_reading_history(conn: &DbConn) -> Result<Vec<Value>, anyhow::Error> {
        let mut stmt = conn
            .conn()
            .prepare("SELECT extension_id, ext_id, history FROM reading_history_ext")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (extension_id, ext_id, history_str) = row?;
            let history: Value =
                serde_json::from_str(&history_str).unwrap_or(Value::String(history_str));
            out.push(json!({
                "extension_id": extension_id,
                "ext_id": ext_id,
                "history": history,
            }));
        }
        Ok(out)
    }
}

fn restore_source(conn: &DbConn, source: &Value) -> Result<(), anyhow::Error> {
    let name = source
        .get("source_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("source_name is missing"))?
        .to_string();
    let link = source
        .get("source_link")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("source_link is missing"))?
        .to_string();
    let cover = source
        .get("source_cover")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let is_active = source
        .get("is_active")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    conn.conn().execute(
        r#"
        INSERT INTO source (source_name, source_link, source_cover, is_active)
        VALUES (?, ?, ?, ?)
        ON CONFLICT(source_name) DO UPDATE SET
            source_link = excluded.source_link,
            source_cover = excluded.source_cover,
            is_active = excluded.is_active
        "#,
        params![name, link, cover, if is_active { 1 } else { 0 }],
    )?;

    let source_id: i64 = conn.conn().query_row(
        "SELECT id FROM source WHERE source_name = ?",
        [name],
        |row| row.get(0),
    )?;

    let ext_ids = parse_csv(source.get("loaded_extension_ids"))
        .into_iter()
        .chain(parse_csv(source.get("loaded_extensions")));
    let mut seen = std::collections::HashSet::new();
    let ext_ids: Vec<String> = ext_ids.filter(|id| seen.insert(id.clone())).collect();
    let active_flags = parse_bool_csv(source.get("loaded_extensions_active"));
    let statuses = parse_csv(source.get("download_statuses"));

    conn.conn().execute(
        "DELETE FROM loaded_extension WHERE source_id = ?",
        params![source_id],
    )?;

    for (index, id) in ext_ids.iter().enumerate() {
        conn.conn().execute(
            r#"
            INSERT INTO loaded_extension
                (source_id, extension_name, extension_description, extension_id, is_active, version, download_status, loaded_at)
            VALUES (?, ?, NULL, ?, ?, NULL, ?, CURRENT_TIMESTAMP)
            "#,
            params![
                source_id,
                id,
                id,
                if index < active_flags.len() && active_flags[index] { 1 } else { 0 },
                if index < statuses.len() {
                    statuses[index].clone()
                } else {
                    "not_downloaded".to_string()
                }
            ],
        )?;
    }
    Ok(())
}

fn extract_bookmark_href(tag: &str) -> String {
    let lower = tag.to_ascii_lowercase();
    let key = "href=";
    if let Some(pos) = lower.find(key) {
        let after = &tag[pos + key.len()..];
        let after = after.trim_start();
        if let Some(rest) = after.strip_prefix('"') {
            if let Some(end) = rest.find('"') {
                return rest[..end].to_string();
            }
        }
    }
    String::new()
}

fn comic_to_save_input(comic: &Value) -> Result<SaveComicInput, anyhow::Error> {
    let extension_id = comic
        .get("extension_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let id = comic
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            comic
                .get("ext_id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    let slug = comic
        .get("slug")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| id.clone());
    let title = comic
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let alt_title = comic
        .get("alt_title")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let author = comic
        .get("author")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let description = comic
        .get("description")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let cover = comic
        .get("cover")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let status = comic
        .get("status")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let type_val = comic.get("type_").or_else(|| comic.get("type"));
    let type_ = type_val.and_then(|v| v.as_str()).map(|s| s.to_string());
    let favorite = comic.get("favorite").and_then(|v| v.as_bool());
    let tag_id = comic.get("tag_id").and_then(|v| v.as_i64());
    let latest_chapter = comic.get("latest_chapter").and_then(|v| v.as_i64());
    let latest_chapter_date = comic
        .get("latest_chapter_date")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let published_date = comic
        .get("published_date")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    Ok(SaveComicInput {
        extension_id,
        id,
        slug,
        title,
        alt_title,
        author,
        description,
        cover,
        status,
        type_,
        favorite,
        tag_id,
        latest_chapter,
        latest_chapter_date,
        published_date,
        chapters_synced_at: None,
        fail_count: Some(0),
        last_check_error: None,
    })
}

fn restore_tag(conn: &DbConn, tag: &Value) -> Result<(), anyhow::Error> {
    let name = tag
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("tag name is missing"))?
        .to_string();
    let id = tag.get("id").and_then(|v| v.as_i64());
    let color = tag
        .get("color")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let sort_order = tag.get("sort_order").and_then(|v| v.as_i64());
    ComicService::save_tag(
        conn,
        SaveTagInput {
            id,
            name,
            color,
            sort_order,
        },
    )?;
    Ok(())
}

fn library_entry_to_comic_input(entry: &serde_json::Value) -> SaveComicInput {
    let series = entry.get("series").cloned().unwrap_or_default();
    let entry_obj = entry.get("entry").cloned().unwrap_or_default();

    let series_id = series
        .get("id")
        .or_else(|| entry_obj.get("series_id"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let ext_id = series_id.to_string();

    let title = extract_series_title(&series);
    let mut slug = slugify(&title);
    if slug.is_empty() {
        slug = ext_id.clone();
    }

    let authors = series
        .get("authors")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<&str>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty());

    let description = series
        .get("description")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    let cover = extract_cover_url(&series);

    let status = series
        .get("status")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let type_ = series
        .get("type")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let latest_chapter = entry_obj
        .get("progress_chapter")
        .and_then(|v| v.as_f64())
        .map(|n| n as i64);
    let latest_chapter_date = entry_obj
        .get("updated_at")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let published_date = series
        .get("published")
        .and_then(|v| v.get("start_date"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    SaveComicInput {
        extension_id: String::new(),
        id: ext_id,
        slug,
        title,
        alt_title: None,
        author: authors,
        description,
        cover,
        status,
        type_,
        favorite: Some(false),
        tag_id: None,
        latest_chapter,
        latest_chapter_date,
        published_date,
        chapters_synced_at: None,
        fail_count: Some(0),
        last_check_error: None,
    }
}

fn extract_series_title(series: &serde_json::Value) -> String {
    if let Some(t) = series.get("title").and_then(|v| v.as_str()) {
        if !t.is_empty() {
            return t.to_string();
        }
    }
    if let Some(titles) = series.get("titles").and_then(|v| v.as_array()) {
        for t in titles {
            let traits = t
                .get("traits")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let is_official = traits.iter().any(|v| v.as_str() == Some("official"));
            let is_primary = t
                .get("is_primary")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let lang = t.get("language").and_then(|v| v.as_str()).unwrap_or("");
            if is_official && is_primary && lang == "en" {
                if let Some(title) = t.get("title").and_then(|v| v.as_str()) {
                    if !title.is_empty() {
                        return title.to_string();
                    }
                }
            }
        }
        for t in titles {
            if let Some(title) = t.get("title").and_then(|v| v.as_str()) {
                if !title.is_empty() {
                    return title.to_string();
                }
            }
        }
    }
    String::new()
}

fn slugify(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<&str>>()
        .join("-")
}

fn extract_cover_url(series: &serde_json::Value) -> Option<String> {
    let cover = series.get("cover")?;
    if let Some(raw) = cover.get("raw").and_then(|v| v.as_str()) {
        if !raw.is_empty() {
            return Some(raw.to_string());
        }
    }
    if let Some(tpl) = cover.get("url_template").and_then(|v| v.as_str()) {
        if !tpl.is_empty() {
            let url = tpl.replace("{width}", "360").replace("{format}", "jpg");
            return Some(url);
        }
    }
    None
}

fn protobuf_varint(buf: &[u8], mut pos: usize) -> Result<(u64, usize), anyhow::Error> {
    let mut result: u64 = 0;
    let mut shift = 0u32;
    while pos < buf.len() {
        let byte = buf[pos];
        pos += 1;
        result |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            return Ok((result, pos));
        }
        shift += 7;
        if shift > 63 {
            return Err(anyhow!("Protobuf varint overflow"));
        }
    }
    Err(anyhow!("Truncated protobuf varint"))
}

fn protobuf_bytes(buf: &[u8], pos: usize) -> Result<(usize, usize), anyhow::Error> {
    let (len, next) = protobuf_varint(buf, pos)?;
    let end = next
        .checked_add(len as usize)
        .ok_or_else(|| anyhow!("Protobuf length overflow"))?;
    if end > buf.len() {
        return Err(anyhow!("Truncated protobuf field"));
    }
    Ok((end, next))
}

fn protobuf_epoch_ms(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    chrono::DateTime::from_timestamp(ms.div_euclid(1000), ((ms.rem_euclid(1000)) * 1_000_000) as u32)
        .map(|value| value.to_rfc3339())
        .unwrap_or_default()
}

fn parse_backup_manga(buf: &[u8]) -> Result<Value, anyhow::Error> {
    let mut title = String::new();
    let mut url = String::new();
    let mut artist = String::new();
    let mut author = String::new();
    let mut description = String::new();
    let mut thumbnail_url = String::new();
    let mut genre: Vec<String> = Vec::new();
    let mut status = 0i64;
    let mut date_added = 0i64;
    let mut chapters: Vec<Value> = Vec::new();
    let mut history: Vec<Value> = Vec::new();
    let mut pos = 0usize;
    while pos < buf.len() {
        let (tag, next) = protobuf_varint(buf, pos)?;
        pos = next;
        let field = tag >> 3;
        let wire = tag & 0x7;
        match wire {
            0 => {
                let (value, n) = protobuf_varint(buf, pos)?;
                pos = n;
                match field {
                    8 => status = value as i64,
                    13 => date_added = value as i64,
                    _ => {}
                }
            }
            2 => {
                let (end, next) = protobuf_bytes(buf, pos)?;
                pos = next;
                let slice = &buf[pos..end];
                let text = String::from_utf8_lossy(slice).to_string();
                match field {
                    2 => url = text,
                    3 => title = text,
                    4 => artist = text,
                    5 => author = text,
                    6 => description = text,
                    7 => genre.push(text),
                    9 => thumbnail_url = text,
                    16 => chapters.push(parse_backup_chapter(slice)?),
                    104 => history.push(parse_backup_history_entry(slice)?),
                    _ => {}
                }
                pos = end;
            }
            1 => {
                if pos + 8 > buf.len() {
                    return Err(anyhow!("Truncated Mihon backup"));
                }
                pos += 8;
            }
            5 => {
                if pos + 4 > buf.len() {
                    return Err(anyhow!("Truncated Mihon backup"));
                }
                pos += 4;
            }
            _ => return Err(anyhow!("Unsupported Mihon backup wire type {}", wire)),
        }
    }
    Ok(json!({
        "title": title,
        "url": url,
        "artist": artist,
        "author": author,
        "description": description,
        "thumbnailUrl": thumbnail_url,
        "genre": genre,
        "status": status,
        "dateAdded": protobuf_epoch_ms(date_added),
        "chapters": chapters,
        "history": history,
    }))
}

fn parse_backup_category(buf: &[u8]) -> Option<Value> {
    let mut name = String::new();
    let mut order = 0i64;
    let mut pos = 0usize;
    while pos < buf.len() {
        let (tag, next) = protobuf_varint(buf, pos).ok()?;
        pos = next;
        let field = tag >> 3;
        let wire = tag & 0x7;
        match wire {
            0 => {
                let (value, n) = protobuf_varint(buf, pos).ok()?;
                pos = n;
                if field == 2 {
                    order = value as i64;
                }
            }
            2 => {
                let (end, next) = protobuf_bytes(buf, pos).ok()?;
                pos = next;
                let slice = &buf[pos..end];
                if field == 1 {
                    name = String::from_utf8_lossy(slice).to_string();
                }
                pos = end;
            }
            1 => pos += 8,
            5 => pos += 4,
            _ => return None,
        }
    }
    if name.trim().is_empty() {
        None
    } else {
        Some(json!({ "name": name, "order": order }))
    }
}

fn parse_backup_history_entry(buf: &[u8]) -> Result<Value, anyhow::Error> {
    let mut url = String::new();
    let mut last_read = 0i64;
    let mut last_page_read = 0i64;
    let mut pos = 0usize;
    while pos < buf.len() {
        let (tag, next) = protobuf_varint(buf, pos)?;
        pos = next;
        let field = tag >> 3;
        let wire = tag & 0x7;
        match wire {
            0 => {
                let (value, n) = protobuf_varint(buf, pos)?;
                pos = n;
                match field {
                    2 => last_read = value as i64,
                    3 => last_page_read = value as i64,
                    _ => {}
                }
            }
            2 => {
                let (end, next) = protobuf_bytes(buf, pos)?;
                pos = next;
                let slice = &buf[pos..end];
                if field == 1 {
                    url = String::from_utf8_lossy(slice).to_string();
                }
                pos = end;
            }
            1 => pos += 8,
            5 => pos += 4,
            _ => {}
        }
    }
    Ok(json!({
        "url": url,
        "lastRead": last_read,
        "lastPageRead": last_page_read,
    }))
}

fn parse_backup_chapter(buf: &[u8]) -> Result<Value, anyhow::Error> {
    let mut chapter_url = String::new();
    let mut name = String::new();
    let mut scanlator = String::new();
    let mut volume = String::new();
    let mut number = String::new();
    let mut read = false;
    let mut bookmark = false;
    let mut last_page_read = 0i64;
    let mut date_fetch = 0i64;
    let mut date_upload = 0i64;
    let mut chapter_number = 0f32;
    let mut source_order = 0i64;
    let mut pos = 0usize;
    while pos < buf.len() {
        let (tag, next) = protobuf_varint(buf, pos)?;
        pos = next;
        let field = tag >> 3;
        let wire = tag & 0x7;
        match wire {
            0 => {
                let (value, n) = protobuf_varint(buf, pos)?;
                pos = n;
                match field {
                    4 => read = value != 0,
                    5 => bookmark = value != 0,
                    6 => last_page_read = value as i64,
                    7 => date_fetch = value as i64,
                    8 => date_upload = value as i64,
                    10 => source_order = value as i64,
                    _ => {}
                }
            }
            2 => {
                let (end, next) = protobuf_bytes(buf, pos)?;
                pos = next;
                let slice = &buf[pos..end];
                let text = String::from_utf8_lossy(slice).to_string();
                match field {
                    1 => chapter_url = text,
                    2 => name = text,
                    3 => scanlator = text,
                    14 => volume = text,
                    15 => number = text,
                    _ => {}
                }
                pos = end;
            }
            5 => {
                if pos + 4 > buf.len() {
                    return Err(anyhow!("Truncated Mihon backup"));
                }
                let bits = u32::from_le_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]);
                if field == 9 {
                    chapter_number = f32::from_bits(bits);
                }
                pos += 4;
            }
            1 => {
                if pos + 8 > buf.len() {
                    return Err(anyhow!("Truncated Mihon backup"));
                }
                pos += 8;
            }
            _ => return Err(anyhow!("Unsupported Mihon backup wire type {}", wire)),
        }
    }
    Ok(json!({
        "url": chapter_url,
        "name": name,
        "scanlator": scanlator,
        "read": read,
        "bookmark": bookmark,
        "lastPageRead": last_page_read,
        "dateFetch": protobuf_epoch_ms(date_fetch),
        "dateUpload": protobuf_epoch_ms(date_upload),
        "chapterNumber": chapter_number,
        "sourceOrder": source_order,
        "volume": volume,
        "number": number,
    }))
}
