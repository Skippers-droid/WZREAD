use crate::db::{DbConn, DbPool};
use crate::models::{SaveComicInput, SaveTagInput};
use crate::services::ComicService;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

const COMIC_EXTS: &[&str] = &["cbz", "epub"];
const NOVEL_EXTS: &[&str] = &["epub", "txt"];
const ANIME_EXTS: &[&str] = &["mp4"];

fn folder_metadata(dir: &Path) -> Option<Value> {
    let path = dir.join("metainf").join("metadata.json");
    let contents = fs::read_to_string(path).ok()?;
    serde_json::from_str(&contents).ok()
}

fn epub_metadata(path: &Path) -> Option<(String, Option<String>)> {
    let file = fs::File::open(path).ok()?;
    let mut zip = ZipArchive::new(file).ok()?;

    let mut opf_path = String::new();
    if let Ok(mut c) = zip.by_name("META-INF/container.xml") {
        let mut contents = String::new();
        c.read_to_string(&mut contents).ok()?;
        if let Some(start) = contents.find("full-path=") {
            let after = contents[start + 10..].trim_start_matches(['"', '\'']);
            let end = after
                .find('"')
                .or_else(|| after.find('\''))
                .unwrap_or(after.len());
            opf_path = after[..end].to_string();
        }
    }
    if opf_path.is_empty() {
        for name in zip.file_names() {
            if name.to_ascii_lowercase().ends_with(".opf") && !name.starts_with("META-INF") {
                opf_path = name.to_string();
                break;
            }
        }
    }

    let mut opf_contents = String::new();
    if !opf_path.is_empty() {
        if let Ok(mut o) = zip.by_name(&opf_path) {
            let _ = o.read_to_string(&mut opf_contents);
        }
    }
    drop(zip);

    let title = extract_dc_field(&opf_contents, "title");
    let creator = extract_dc_field(&opf_contents, "creator");

    if title.is_empty() {
        return None;
    }

    Some((
        title,
        if creator.is_empty() {
            None
        } else {
            Some(creator)
        },
    ))
}

fn extract_dc_field(xml: &str, field: &str) -> String {
    let tag = format!("<dc:{}", field);
    let mut start = xml.find(&tag);
    if start.is_none() {
        start = xml.find(&format!("<{}>", field));
    }
    let Some(mut s) = start else {
        return String::new();
    };
    s = xml[s..].find('>').map(|i| s + i + 1).unwrap_or(s);
    let end = xml[s..].find('<').map(|i| s + i).unwrap_or(xml.len());
    xml[s..end].trim().to_string()
}

fn scan_directory(
    dir: &Path,
    root: &Path,
    tag_name: &str,
    type_name: &str,
    allowed: &[&str],
    conn: &DbConn,
) -> usize {
    let mut count = 0;
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.eq_ignore_ascii_case("metainf") {
                continue;
            }
            count += scan_directory(&path, root, tag_name, type_name, allowed, conn);
            continue;
        }
        let ext = match path.extension().and_then(|e| e.to_str()) {
            Some(e) => e.to_lowercase(),
            None => continue,
        };
        if !allowed.contains(&ext.as_str()) {
            continue;
        }

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        let parent = path.parent().unwrap_or(dir);
        let folder_name = parent
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let use_folder = !folder_name.is_empty() && parent != root;

        let meta = folder_metadata(parent);

        let (title, author) = match &meta {
            Some(m) => {
                let t = m.get("title").and_then(|v| v.as_str()).unwrap_or("");
                let a = m.get("author").and_then(|v| v.as_str());
                (
                    if t.is_empty() {
                        folder_name.clone()
                    } else {
                        t.to_string()
                    },
                    a.map(|s| s.to_string()),
                )
            }
            None => {
                if ext == "epub" {
                    match epub_metadata(&path) {
                        Some(m) => m,
                        None => (
                            if use_folder {
                                folder_name.clone()
                            } else {
                                file_name.clone()
                            },
                            None,
                        ),
                    }
                } else {
                    (
                        if use_folder {
                            folder_name.clone()
                        } else {
                            file_name.clone()
                        },
                        None,
                    )
                }
            }
        };

        let ext_id = format!(
            "lib://{}",
            if use_folder {
                folder_name.clone()
            } else {
                file_name.clone()
            }
        );
        let slug_source = if use_folder {
            folder_name.clone()
        } else {
            file_name.clone()
        };
        let slug = slug_source
            .trim_end_matches(&format!(".{}", ext))
            .replace(' ', "-")
            .to_lowercase();

        let _ = ComicService::save_comic(
            conn,
            SaveComicInput {
                extension_id: "local-library".to_string(),
                id: ext_id,
                slug,
                title,
                alt_title: None,
                author,
                description: meta
                    .as_ref()
                    .and_then(|m| m.get("description"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                cover: meta
                    .as_ref()
                    .and_then(|m| m.get("cover"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                status: Some("Completed".to_string()),
                type_: Some(type_name.to_string()),
                favorite: Some(false),
                tag_id: scan_tag_id(conn, tag_name),
                latest_chapter: meta
                    .as_ref()
                    .and_then(|m| m.get("last_chapter"))
                    .and_then(|c| c.get("number"))
                    .and_then(|v| v.as_i64()),
                latest_chapter_date: meta
                    .as_ref()
                    .and_then(|m| m.get("downloaded_at"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                published_date: None,
                chapters_synced_at: None,
                fail_count: Some(0),
                last_check_error: None,
            },
        );
        count += 1;
    }

    count
}

fn scan_tag_id(conn: &DbConn, tag_name: &str) -> Option<i64> {
    ComicService::save_tag(
        conn,
        SaveTagInput {
            id: None,
            name: tag_name.to_string(),
            color: None,
            sort_order: Some(0),
        },
    )
    .ok()
    .map(|t| t.id)
}

pub fn scan_library_at(root: &Path, conn: &DbConn) -> usize {
    if !root.exists() || !root.is_dir() {
        return 0;
    }

    let mut total = 0;
    let mapping: &[(&str, &str, &str, &[&str])] = &[
        ("library/comics", "Comics", "comic", COMIC_EXTS),
        ("library/novels", "Novels", "novel", NOVEL_EXTS),
        ("library/anime", "Anime", "anime", ANIME_EXTS),
    ];

    for (subdir, tag_name, type_name, allowed) in mapping {
        let dir = root.join(subdir);
        if dir.exists() && dir.is_dir() {
            total += scan_directory(&dir, root, tag_name, type_name, allowed, conn);
        }
    }

    total
}

pub async fn scan_library(session: Option<String>, storage_dir: String) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;

    let _ = storage_dir;
    let account_root =
        crate::db::pool::account_dir(pool.account_id()).map_err(|e| e.to_string())?;
    let total = scan_library_at(&account_root, &conn);

    Ok(serde_json::json!({ "scanned": total, "message": format!("Scanned {} items", total) }))
}

fn local_root_for_kind(account_root: &Path, kind: &str) -> std::path::PathBuf {
    match kind {
        "novel" => account_root.join("library").join("novels"),
        "anime" => account_root.join("library").join("anime"),
        _ => account_root.join("library").join("comics"),
    }
}

fn allowed_for_kind(kind: &str) -> &'static [&'static str] {
    match kind {
        "novel" => NOVEL_EXTS,
        "anime" => ANIME_EXTS,
        _ => COMIC_EXTS,
    }
}

fn resolve_local_path(root: &Path, name: &str, kind: &str) -> Option<std::path::PathBuf> {
    let allowed = allowed_for_kind(kind);
    let base = local_root_for_kind(root, kind);
    let direct_dir = base.join(name);
    if direct_dir.is_dir() {
        return Some(direct_dir);
    }
    for ext in allowed {
        let direct_file = base.join(format!("{}.{}", name, ext));
        if direct_file.is_file() {
            return Some(direct_file);
        }
    }
    let stack = vec![base.clone()];
    let mut queue = std::collections::VecDeque::from(stack);
    while let Some(dir) = queue.pop_front() {
        let entries = fs::read_dir(&dir).ok()?;
        let mut children: Vec<std::path::PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            let child_name = child.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if child.is_dir() {
                if child_name.eq_ignore_ascii_case(name) {
                    return Some(child);
                }
                if child_name.eq_ignore_ascii_case("metainf") {
                    continue;
                }
                queue.push_back(child);
            } else {
                let stem = child.file_stem().and_then(|n| n.to_str()).unwrap_or("");
                if stem.eq_ignore_ascii_case(name) {
                    return Some(child);
                }
            }
        }
    }
    None
}

fn natural_chapter_number(stem: &str, index: usize) -> f64 {
    let digits: String = stem
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || (*c == '.' && stem.len() > 1))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let trimmed = digits.trim_start_matches(['.', '0']);
    match trimmed.parse::<f64>() {
        Ok(n) if n > 0.0 => n,
        _ => (index + 1) as f64,
    }
}

fn local_chapter_entry(path: &Path, index: usize, root: &Path) -> Value {
    let stem = path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    let number = natural_chapter_number(&stem, index);
    serde_json::json!({
        "number": number,
        "slug": stem,
        "title": stem,
        "date": "",
        "url": path.strip_prefix(root).map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
        "is_locked": false,
        "id": Value::Null,
        "read": false,
    })
}

pub async fn local_manga_info(
    pool: &DbPool,
    comic: &crate::models::Comic,
) -> Result<Value, String> {
    let account_root =
        crate::db::pool::account_dir(pool.account_id()).map_err(|e| e.to_string())?;
    let name = comic.ext_id.trim_start_matches("lib://").to_string();
    let kind = comic.type_.clone().unwrap_or_else(|| "comic".to_string());
    let path = resolve_local_path(&account_root, &name, &kind)
        .ok_or_else(|| format!("Local library item not found: {}", name))?;

    let mut chapters: Vec<Value> = Vec::new();
    if path.is_dir() {
        let allowed = allowed_for_kind(&kind);
        let mut files: Vec<std::path::PathBuf> = fs::read_dir(&path)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| allowed.contains(&e.to_ascii_lowercase().as_str()))
                        .unwrap_or(false)
            })
            .collect();
        files.sort();
        for (index, file) in files.iter().enumerate() {
            chapters.push(local_chapter_entry(file, index, &account_root));
        }
    } else {
        chapters.push(local_chapter_entry(&path, 0, &account_root));
    }

    Ok(serde_json::json!({
        "id": comic.ext_id,
        "slug": comic.slug,
        "title": comic.title,
        "alt_title": comic.alt_title,
        "description": comic.description,
        "cover": comic.cover,
        "author": comic.author,
        "artist": Option::<String>::None,
        "status": comic.status,
        "type": kind,
        "genres": [],
        "chapters": chapters,
    }))
}

fn extract_cbz_chapter(path: &Path, cache_dir: &Path) -> Result<Vec<String>, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut names: Vec<(String, usize)> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| (f.name().to_string(), i)))
        .filter(|(name, _)| {
            let lower = name.to_ascii_lowercase();
            ["jpg", "jpeg", "png", "webp", "gif", "avif"]
                .iter()
                .any(|ext| lower.ends_with(ext))
        })
        .collect();
    names.sort_by(|a, b| a.0.cmp(&b.0));
    if names.is_empty() {
        return Err("This chapter archive contains no images".to_string());
    }
    fs::create_dir_all(cache_dir).map_err(|e| e.to_string())?;
    let mut urls: Vec<String> = Vec::with_capacity(names.len());
    for (_name, index) in names {
        let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
        let out_name = format!(
            "{:04}-{}",
            index,
            entry
                .name()
                .rsplit('/')
                .next()
                .unwrap_or("page")
                .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_")
        );
        let out_path = cache_dir.join(out_name);
        if !out_path.exists() {
            let mut out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
        urls.push(out_path.to_string_lossy().to_string());
    }
    Ok(urls)
}

fn epub_html(path: &Path) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            (lower.ends_with(".xhtml") || lower.ends_with(".html") || lower.ends_with(".htm"))
                && !lower.ends_with("cover.html")
        })
        .collect();
    names.sort();
    let mut body = String::new();
    for name in names {
        if let Ok(mut entry) = zip.by_name(&name) {
            let mut contents = String::new();
            if entry.read_to_string(&mut contents).is_ok() {
                body.push_str(&contents);
            }
        }
    }
    if body.is_empty() {
        return Err("This epub contains no readable pages".to_string());
    }
    Ok(body)
}

pub async fn local_chapter_data(pool: &DbPool, id: &str, chapter: &str) -> Result<Value, String> {
    let account_root =
        crate::db::pool::account_dir(pool.account_id()).map_err(|e| e.to_string())?;
    let name = id.trim_start_matches("lib://").to_string();

    let info = local_item_info(&account_root, &name)?;
    let kind = info.0;
    let path = info.1;

    let file_path: std::path::PathBuf = if path.is_dir() {
        let allowed = allowed_for_kind(&kind);
        let mut files: Vec<std::path::PathBuf> = fs::read_dir(&path)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| allowed.contains(&e.to_ascii_lowercase().as_str()))
                        .unwrap_or(false)
            })
            .collect();
        files.sort();
        let stem = chapter.trim().to_string();
        let wanted_number = stem.parse::<f64>().ok();
        files
            .into_iter()
            .enumerate()
            .find(|(index, p)| {
                let file_stem = p
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                if file_stem.eq_ignore_ascii_case(&stem) {
                    return true;
                }
                if let Some(wanted) = wanted_number {
                    let file_number = natural_chapter_number(&file_stem, *index);
                    if (file_number - wanted).abs() < f64::EPSILON {
                        return true;
                    }
                    if wanted > 0.0 && *index + 1 == wanted as usize {
                        return true;
                    }
                }
                false
            })
            .map(|(_, p)| p)
            .ok_or_else(|| format!("Local chapter not found: {}", chapter))?
    } else {
        path.clone()
    };

    let ext = file_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "mp4" {
        return Ok(serde_json::json!({
            "success": true,
            "cached": false,
            "media_type": "video",
            "stream_url": file_path.to_string_lossy(),
            "path": file_path.to_string_lossy(),
            "streams": [{
                "url": file_path.to_string_lossy(),
                "label": "Local",
                "type": "mp4"
            }],
            "images": [file_path.to_string_lossy()],
            "total": 1,
            "page": 1,
            "per_page": 1,
            "has_more": false,
            "title": chapter,
            "comic_title": name,
            "chapter_number": 1,
        }));
    }

    if ext == "txt" {
        let content = fs::read_to_string(&file_path).map_err(|e| e.to_string())?;
        return Ok(serde_json::json!({
            "success": true,
            "cached": false,
            "media_type": "text",
            "images": [],
            "text": content,
            "total": 1,
            "page": 1,
            "per_page": 1,
            "has_more": false,
            "title": chapter,
            "comic_title": name,
            "chapter_number": 1,
        }));
    }

    if ext == "epub" {
        let body = epub_html(&file_path)?;
        return Ok(serde_json::json!({
            "success": true,
            "cached": false,
            "media_type": "html",
            "images": [],
            "text": body,
            "total": 1,
            "page": 1,
            "per_page": 1,
            "has_more": false,
            "title": chapter,
            "comic_title": name,
            "chapter_number": 1,
        }));
    }

    let comic_slug = path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("comic")
        .to_string();
    let cache_dir = account_root
        .join("library")
        .join(".cache")
        .join(&comic_slug)
        .join(chapter.trim());
    let urls = extract_cbz_chapter(&file_path, &cache_dir)?;

    Ok(serde_json::json!({
        "success": true,
        "cached": false,
        "media_type": "image",
        "images": urls,
        "total": urls.len(),
        "page": 1,
        "per_page": urls.len().max(1),
        "has_more": false,
        "title": chapter,
        "comic_title": name,
        "chapter_number": 1,
    }))
}

fn local_item_info(
    account_root: &Path,
    name: &str,
) -> Result<(String, std::path::PathBuf), String> {
    for kind in ["comic", "novel", "anime"] {
        if let Some(path) = resolve_local_path(account_root, name, kind) {
            return Ok((kind.to_string(), path));
        }
    }
    Err(format!("Local library item not found: {}", name))
}

pub async fn local_novel_chapter(pool: &DbPool, id: &str, chapter: &str) -> Result<Value, String> {
    let data = local_chapter_data(pool, id, chapter).await?;
    let text = data
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if text.trim().is_empty() {
        return Err("Local chapter contains no readable text".to_string());
    }
    let number = chapter
        .trim()
        .parse::<f64>()
        .ok()
        .map(|n| n as i64)
        .unwrap_or(1);
    Ok(serde_json::json!({
        "slug": chapter,
        "number": number,
        "title": chapter,
        "text": text,
        "paragraphs": [],
        "is_locked": false,
    }))
}

pub async fn local_episode_streams(
    pool: &DbPool,
    id: &str,
    chapter: &str,
) -> Result<Value, String> {
    let data = local_chapter_data(pool, id, chapter).await?;
    let media_type = data
        .get("media_type")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if media_type != "video" {
        return Err("This local item is not a video".to_string());
    }
    let url = data
        .get("images")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if url.is_empty() {
        return Err("Local episode has no playable file".to_string());
    }
    Ok(serde_json::json!({
        "streams": [{
            "url": url,
            "label": "Local",
            "type": "mp4"
        }],
        "total": 1,
    }))
}
