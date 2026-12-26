use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::pool::get_db_path;
use crate::services::ComicService;
use crate::models::SaveTagInput;

#[derive(Debug, Serialize, Deserialize)]
pub struct StorageFolderResult {
    pub uri: String,
    pub path: String,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_storage_dir() -> Result<String, String> {
    let db_path = get_db_path().map_err(|e| format!("{:#}", e))?;
    let dir = db_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok(dir)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_default_storage_dir() -> Result<String, String> {
    crate::paths::app_data_dir()
        .map(|d| d.to_string_lossy().to_string())
        .ok_or_else(|| "Could not determine default storage directory".to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn platform() -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
        return Ok("android".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        return Ok("windows".to_string());
    }
    #[cfg(target_os = "linux")]
    {
        return Ok("linux".to_string());
    }
    #[cfg(target_os = "macos")]
    {
        return Ok("macos".to_string());
    }
    #[cfg(not(any(
        target_os = "android",
        target_os = "windows",
        target_os = "linux",
        target_os = "macos"
    )))]
    {
        return Ok("unknown".to_string());
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_storage_dir(path: String) -> Result<String, String> {
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err("Storage folder path is empty".to_string());
    }
    let storage_path = std::path::PathBuf::from(&path);

    // Create the standard folder structure under the storage directory
    let subdirs = [
        "library/comics",
        "library/novels",
        "cache",
        "thumbnails",
        "logs",
    ];
    for subdir in &subdirs {
        let dir = storage_path.join(subdir);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create directory '{}': {}", dir.display(), e))?;
    }

    // Write storage pointer inside the chosen storage folder itself
    let pointer = storage_path.join("storage.json");
    let content = json!({ "storage_dir": path }).to_string();
    std::fs::write(&pointer, content).map_err(|e| e.to_string())?;

    // Create default library tags: comics, novels, anime
    let db_path = get_db_path().map_err(|e| format!("{:#}", e))?;
    if let Ok(conn) = crate::db::DbConn::open_from_path(&db_path) {
        let default_tags = vec![
            ("Comics", 0),
            ("Novels", 1),
            ("Anime", 2),
        ];
        for (name, sort_order) in default_tags {
            let _ = ComicService::save_tag(
                &conn,
                SaveTagInput {
                    id: None,
                    name: name.to_string(),
                    color: None,
                    sort_order: Some(sort_order),
                },
            );
        }
    }

    Ok(path)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_storage_folder() -> Result<Option<StorageFolderResult>, String> {
    #[cfg(not(target_os = "android"))]
    {
        use rfd::FileDialog;
        let folder = FileDialog::new()
            .set_title("Choose storage folder")
            .pick_folder();
        return Ok(folder.map(|p| StorageFolderResult {
            uri: String::new(),
            path: p.to_string_lossy().to_string(),
        }));
    }
    #[cfg(target_os = "android")]
    {
        tracing::warn!("pick_storage_folder not supported on Android");
        return Ok(None);
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn read_text_file(path: String) -> Result<String, String> {
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err("File path is empty".to_string());
    }
    let meta = std::fs::metadata(&path).map_err(|e| format!("Cannot open file: {}", e))?;
    if meta.is_dir() {
        return Err("Selected path is a folder".to_string());
    }
    if meta.len() > 64 * 1024 * 1024 {
        return Err("File is larger than 64 MB".to_string());
    }
    std::fs::read_to_string(&path).map_err(|e| format!("Cannot read file: {}", e))
}
