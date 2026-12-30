use anyhow::Result;
use serde_json::Value;
use std::path::PathBuf;
use tokio::fs;

pub struct DownloadService;

impl DownloadService {
    fn library_root(account_id: i64, kind: &str) -> PathBuf {
        let base = crate::db::pool::account_dir(account_id)
            .unwrap_or_else(|_| PathBuf::from("."));
        base.join("library").join(kind)
    }

    pub fn get_download_dir(account_id: i64) -> PathBuf {
        Self::library_root(account_id, "comics")
    }

    pub fn get_comic_dir(account_id: i64, comic_title: &str) -> PathBuf {
        Self::library_root(account_id, "comics").join(sanitize_component(comic_title))
    }

    pub fn get_library_dir(account_id: i64, kind: &str, title: &str) -> PathBuf {
        let kind = match kind {
            "novel" => "novels",
            "anime" => "anime",
            _ => "comics",
        };
        Self::library_root(account_id, kind).join(sanitize_component(title))
    }

    pub fn get_chapter_path(account_id: i64, comic_title: &str, chapter_title: &str) -> PathBuf {
        Self::get_chapter_media_path(account_id, comic_title, chapter_title, "cbz")
    }

    pub fn get_chapter_media_path(
        account_id: i64,
        comic_title: &str,
        chapter_title: &str,
        ext: &str,
    ) -> PathBuf {
        Self::get_comic_dir(account_id, comic_title).join(format!(
            "{}.{}",
            sanitize_component(chapter_title),
            ext
        ))
    }

    pub fn get_library_media_path(
        account_id: i64,
        kind: &str,
        title: &str,
        chapter_title: &str,
        ext: &str,
    ) -> PathBuf {
        Self::get_library_dir(account_id, kind, title).join(format!(
            "{}.{}",
            sanitize_component(chapter_title),
            ext
        ))
    }

    pub fn find_downloaded_chapter(
        account_id: i64,
        comic_title: &str,
        chapter_title: &str,
    ) -> Option<PathBuf> {
        for ext in ["cbz", "mp4", "txt"] {
            let path = Self::get_chapter_media_path(account_id, comic_title, chapter_title, ext);
            if path.exists() {
                return Some(path);
            }
        }
        None
    }

    pub async fn ensure_comic_dir(account_id: i64, comic_title: &str) -> Result<()> {
        Self::ensure_library_dir(account_id, "comics", comic_title).await
    }

    pub async fn ensure_library_dir(account_id: i64, kind: &str, title: &str) -> Result<()> {
        let dir = Self::get_library_dir(account_id, kind, title);
        if !dir.exists() {
            fs::create_dir_all(&dir).await?;
        }
        Ok(())
    }

    pub async fn write_metadata(
        account_id: i64,
        kind: &str,
        title: &str,
        metadata: &Value,
    ) -> Result<()> {
        let dir = Self::get_library_dir(account_id, kind, title).join("metainf");
        if !dir.exists() {
            fs::create_dir_all(&dir).await?;
        }
        let path = dir.join("metadata.json");
        fs::write(&path, serde_json::to_string_pretty(metadata)?).await?;
        Ok(())
    }
}

pub fn sanitize_component(name: &str) -> String {
    let invalid_chars = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let sanitized: String = name
        .chars()
        .filter(|c| !invalid_chars.contains(c))
        .collect::<String>()
        .trim()
        .to_string();

    if sanitized.is_empty() {
        return "untitled".to_string();
    }

    sanitized
        .replace(' ', "_")
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}