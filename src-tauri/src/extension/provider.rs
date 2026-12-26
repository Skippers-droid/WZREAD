use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use crate::models::{ChapterImagesResult, ExtensionInfo, ExtensionListItem};
use crate::suwayomi;
use crate::suwayomi::client::SuwayomiClient;

pub const TACHIYOMI_PREFIX: &str = "tachiyomi:";

pub fn is_tachiyomi(id: &str) -> bool {
    let trimmed = id.trim();
    trimmed.to_ascii_lowercase().starts_with(TACHIYOMI_PREFIX)
        || trimmed.to_ascii_lowercase().starts_with("eu.kanade.tachiyomi.extension.")
}

pub fn keiyoushi_package(id: &str) -> Option<String> {
    let trimmed = id.trim();
    if trimmed.to_ascii_lowercase().starts_with(TACHIYOMI_PREFIX) {
        return Some(trimmed[TACHIYOMI_PREFIX.len()..].trim().to_string());
    }
    if trimmed.to_ascii_lowercase().starts_with("eu.kanade.tachiyomi.extension.") {
        return Some(trimmed.to_string());
    }
    None
}

async fn client_async() -> Result<SuwayomiClient> {
    suwayomi::client()
        .await
        .ok_or_else(|| anyhow!("Keiyoushi sidecar is not running — start it from Settings"))
}

async fn image_base() -> String {
    suwayomi::image_base()
        .await
        .unwrap_or_else(|| format!("http://127.0.0.1:{}", suwayomi::config::IMAGE_PROXY_PORT))
}

fn map_status(raw: &str) -> String {
    match raw {
        "ONGOING" => "Ongoing",
        "COMPLETED" | "PUBLISHING_FINISHED" | "LICENSED" => "Completed",
        "CANCELLED" => "Cancelled",
        "ON_HIATUS" => "On Hiatus",
        _ => "",
    }
    .to_string()
}

fn str_of(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}

fn map_search_item(manga: &Value, base: &str) -> Value {
    let id = manga.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
    json!({
        "id": id.to_string(),
        "slug": id.to_string(),
        "title": str_of(manga, "title"),
        "cover": format!("{}/api/v1/manga/{}/thumbnail", base, id),
        "status": map_status(&str_of(manga, "status")),
        "type": "manga",
        "kind": "comic",
        "description": str_of(manga, "description"),
        "author": str_of(manga, "author"),
    })
}

fn page_result(items: Vec<Value>, page: i64, has_more: bool) -> Value {
    let total = items.len() as i64;
    json!({
        "data": items,
        "total": total,
        "page": page,
        "per_page": total,
        "has_more": has_more,
    })
}

async fn chapters_for(c: &SuwayomiClient, manga_id: i64) -> Result<Vec<Value>> {
    c.chapters(manga_id).await
}

fn map_chapter(ch: &Value) -> Value {
    let number = ch
        .get("chapterNumber")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let source_order = ch.get("sourceOrder").and_then(|v| v.as_i64()).unwrap_or(0);
    let number = if number > 0.0 {
        number
    } else {
        source_order as f64
    };

    let uploaded = str_of(ch, "uploadDate")
        .parse::<i64>()
        .ok()
        .filter(|ms| *ms > 0)
        .map(|ms| {
            chrono::DateTime::from_timestamp_millis(ms)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default()
        })
        .unwrap_or_default();

    json!({
        "number": number,
        "slug": format_number(number),
        "title": str_of(ch, "name"),
        "date": uploaded,
        "url": str_of(ch, "realUrl"),
        "is_locked": false,
        "id": ch.get("id").cloned().unwrap_or(Value::Null),
        "read": ch.get("isRead").and_then(|v| v.as_bool()).unwrap_or(false),
    })
}

fn format_number(n: f64) -> String {
    if n.fract().abs() < f64::EPSILON {
        format!("{}", n as i64)
    } else {
        format!("{}", n)
    }
}

fn resolve_chapter<'a>(chapters: &'a [Value], key: &str) -> Result<&'a Value> {
    let trimmed = key.trim();

    if let Ok(wanted) = trimmed.parse::<f64>() {
        if let Some(ch) = chapters.iter().find(|c| {
            let n = c
                .get("chapterNumber")
                .and_then(|v| v.as_f64())
                .unwrap_or(f64::NAN);
            (n - wanted).abs() < 1e-4
        }) {
            return Ok(ch);
        }

        if wanted.fract().abs() < f64::EPSILON {
            let order = wanted as i64;
            if let Some(ch) = chapters
                .iter()
                .find(|c| c.get("sourceOrder").and_then(|v| v.as_i64()) == Some(order))
            {
                return Ok(ch);
            }
            if order >= 1 && (order as usize) <= chapters.len() {
                return Ok(&chapters[order as usize - 1]);
            }
        }
    } else if let Some(ch) = chapters
        .iter()
        .find(|c| str_of(c, "name") == trimmed || str_of(c, "url") == trimmed)
    {
        return Ok(ch);
    }

    Err(anyhow!("chapter '{}' not found", trimmed))
}

fn parse_manga_id(book_id: &str) -> Result<i64> {
    book_id
        .trim()
        .parse::<i64>()
        .map_err(|_| anyhow!("invalid Keiyoushi manga id: {}", book_id))
}

pub async fn browse(source: &str, kind: &str, page: i64, query: Option<&str>) -> Result<Value> {
    let c = client_async().await?;
    let base = image_base().await;

    let gql_kind = match kind {
        "search" => "SEARCH",
        "latest" => "LATEST",
        _ => "POPULAR",
    };
    let (mangas, has_next) = c.fetch_source_manga(source, gql_kind, page, query).await?;
    let items = mangas
        .iter()
        .map(|m| map_search_item(m, &base))
        .collect::<Vec<_>>();
    Ok(page_result(items, page, has_next))
}

pub async fn filtered(source: &str, filter: &str, page: i64) -> Result<Value> {
    let query = filter
        .split('&')
        .find_map(|kv| kv.strip_prefix("search="))
        .map(|v| {
            urlencoding::decode(v)
                .map(|d| d.into_owned())
                .unwrap_or_default()
        })
        .filter(|s| !s.trim().is_empty());

    if let Some(q) = query.as_deref() {
        browse(source, "search", page, Some(q)).await
    } else {
        browse(source, "popular", page, None).await
    }
}

pub async fn manga_info(_ext_id: &str, book_id: &str) -> Result<Value> {
    let manga_id = parse_manga_id(book_id)?;
    let c = client_async().await?;
    let base = image_base().await;

    let manga = c
        .manga(manga_id)
        .await?
        .ok_or_else(|| anyhow!("manga {} not found in the sidecar", manga_id))?;

    let chapters = chapters_for(&c, manga_id).await.unwrap_or_default();
    let chapters: Vec<Value> = chapters.iter().map(map_chapter).collect();

    let genres = manga
        .get("genre")
        .and_then(|g| g.as_array())
        .cloned()
        .unwrap_or_default();

    Ok(json!({
        "id": manga_id.to_string(),
        "slug": manga_id.to_string(),
        "title": str_of(&manga, "title"),
        "alt_title": "",
        "description": str_of(&manga, "description"),
        "cover": format!("{}/api/v1/manga/{}/thumbnail", base, manga_id),
        "author": str_of(&manga, "author"),
        "artist": str_of(&manga, "artist"),
        "status": map_status(&str_of(&manga, "status")),
        "type": "manga",
        "genres": genres,
        "chapters": chapters,
    }))
}

pub async fn chapter_images(
    _ext_id: &str,
    book_id: &str,
    chapter: &str,
    page: i64,
    per_page: i64,
) -> Result<ChapterImagesResult> {
    let manga_id = parse_manga_id(book_id)?;
    let c = client_async().await?;
    let base = image_base().await;

    let chapters = chapters_for(&c, manga_id).await?;
    if chapters.is_empty() {
        return Err(anyhow!("no chapters available for manga {}", manga_id));
    }
    let target = resolve_chapter(&chapters, chapter)?;
    let chapter_id = target
        .get("id")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| anyhow!("chapter has no id"))?;

    let pages = c.fetch_chapter_pages(chapter_id).await?;
    if pages.is_empty() {
        return Err(anyhow!("chapter {} has no pages", chapter_id));
    }

    let images: Vec<String> = pages
        .iter()
        .map(|p| {
            if p.starts_with("http") {
                p.clone()
            } else {
                format!("{}{}", base, p)
            }
        })
        .collect();

    let total = images.len() as i64;
    let per_page = if per_page <= 0 { total } else { per_page };
    let page = if page <= 0 { 1 } else { page };
    let start = ((page - 1) * per_page).max(0) as usize;
    let end = (start + per_page as usize).min(images.len());

    Ok(ChapterImagesResult {
        images: images[start..end].to_vec(),
        total,
        page,
        per_page,
        has_more: end < images.len(),
    })
}

pub async fn source_list_items() -> Vec<ExtensionListItem> {
    let Ok(sources) = suwayomi::installed_sources().await else {
        return Vec::new();
    };

    sources
        .into_iter()
        .map(|s| {
            let name = if s.display_name.is_empty() {
                s.name.clone()
            } else {
                s.display_name.clone()
            };
            let mut description = if s.lang.is_empty() {
                String::new()
            } else {
                format!("Keiyoushi · {}", s.lang)
            };
            if let Some(pkg) = &s.pkg_name {
                if !description.is_empty() {
                    description.push_str(" · ");
                }
                description.push_str(pkg);
            }
            ExtensionListItem {
                name,
                id: format!("{}{}", TACHIYOMI_PREFIX, s.id),
                version: s.version.clone().unwrap_or_else(|| "1.0.0".to_string()),
                description,
                author: s.extension_name.clone().unwrap_or_default(),
                cover: s.icon_url.clone(),
                is_active: true,
                is_loaded: true,
                download_status: "completed".to_string(),
                source_name: String::new(),
                source_id: None,
                kind: "comic".to_string(),
                extension_type: "keiyoushi".to_string(),
            }
        })
        .collect()
}

pub async fn active_infos(kind_filter: Option<&str>) -> Vec<(String, ExtensionInfo)> {
    let wanted = kind_filter
        .map(|k| k.trim().to_lowercase())
        .filter(|k| !k.is_empty() && k != "all");
    if let Some(w) = &wanted {
        if w != "comic" {
            return Vec::new();
        }
    }

    source_list_items()
        .await
        .into_iter()
        .map(|item| {
            let info = ExtensionInfo {
                name: item.name.clone(),
                version: item.version.clone(),
                description: item.description.clone(),
                author: item.author.clone(),
                kind: item.kind.clone(),
                site: None,
                sites: None,
            };
            (item.id, info)
        })
        .collect()
}
