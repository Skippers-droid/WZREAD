use crate::db::DbConn;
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

    Some((title, if creator.is_empty() { None } else { Some(creator) }))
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
    let end = xml[s..]
        .find('<')
        .map(|i| s + i)
        .unwrap_or(xml.len());
    xml[s..end].trim().to_string()
}

fn scan_directory(dir: &Path, root: &Path, tag_name: &str, type_name: &str, allowed: &[&str], conn: &DbConn) -> usize {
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

        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();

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
                    if t.is_empty() { folder_name.clone() } else { t.to_string() },
                    a.map(|s| s.to_string()),
                )
            }
            None => {
                if ext == "epub" {
                    match epub_metadata(&path) {
                        Some(m) => m,
                        None => (
                            if use_folder { folder_name.clone() } else { file_name.clone() },
                            None,
                        ),
                    }
                } else {
                    (
                        if use_folder { folder_name.clone() } else { file_name.clone() },
                        None,
                    )
                }
            }
        };

        let ext_id = format!("lib://{}", if use_folder { folder_name.clone() } else { file_name.clone() });
        let slug_source = if use_folder { folder_name.clone() } else { file_name.clone() };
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

pub(crate) fn scan_library_at(root: &Path, conn: &DbConn) -> usize {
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

pub async fn scan_library(
    session: Option<String>,
    storage_dir: String,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;

    let _ = storage_dir;
    let account_root = crate::db::pool::account_dir(pool.account_id()).map_err(|e| e.to_string())?;
    let total = scan_library_at(&account_root, &conn);

    Ok(serde_json::json!({ "scanned": total, "message": format!("Scanned {} items", total) }))
}