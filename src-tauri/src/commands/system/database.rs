use crate::db::pool::{get_db_path, wipe_database};
use crate::paths::log_dir;
use chrono::Local;
use std::path::PathBuf;
use tracing::{error, info};

fn collect_logs_text() -> Result<String, String> {
    let dir = log_dir().ok_or_else(|| "Could not determine log directory".to_string())?;
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map_err(|e| format!("Cannot read log directory '{}': {}", dir.display(), e))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".log"))
        .collect();
    names.sort();
    let mut parts: Vec<String> = Vec::new();
    for name in &names {
        match std::fs::read_to_string(dir.join(name)) {
            Ok(content) => parts.push(format!("===== {} =====\n{}", name, content)),
            Err(e) => parts.push(format!("===== {} =====\n<unreadable: {}>", name, e)),
        }
    }
    if parts.is_empty() {
        parts.push("No application logs available".to_string());
    }
    Ok(parts.join("\n\n"))
}

#[cfg(not(target_os = "android"))]
fn save_logs(filename: &str, text: &str) -> Result<String, String> {
    let dir = dirs::download_dir()
        .or_else(|| dirs::document_dir())
        .ok_or_else(|| "Could not determine the Downloads folder".to_string())?;
    let path = dir.join(filename);
    std::fs::write(&path, text).map_err(|e| format!("Failed to write '{}': {}", path.display(), e))?;
    Ok(path.display().to_string())
}

#[cfg(target_os = "android")]
fn save_logs(filename: &str, text: &str) -> Result<String, String> {
    crate::android_jni::save_to_downloads(filename, text)
        .ok_or_else(|| "LogSaver failed: StorageSaver class or call unavailable".to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_logs_to_downloads() -> Result<String, String> {
    let text = tauri::async_runtime::spawn_blocking(collect_logs_text)
        .await
        .map_err(|e| format!("Log collection failed: {e}"))??;
    let filename = format!("wzread-logs-{}.txt", Local::now().format("%Y%m%d-%H%M%S"));
    save_logs(&filename, &text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn save_text_to_downloads(filename: String, text: String) -> Result<String, String> {
    let safe = filename
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect::<String>();
    let name = if safe.is_empty() {
        "wzread-export.txt".to_string()
    } else {
        safe
    };
    save_logs(&name, &text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn wipe_database_command() -> Result<String, String> {
    let db_path = get_db_path().map_err(|e| format!("{:#}", e))?;
    info!("Wiping database at '{}'", db_path.display());

    match wipe_database(&db_path) {
        Ok(()) => {
            info!("Database wiped successfully at '{}'", db_path.display());
            Ok(format!(
                "Database at '{}' has been wiped. Restart the app to recreate it with an empty database.",
                db_path.display()
            ))
        }
        Err(e) => {
            error!("Failed to wipe database: {:#}", e);
            Err(format!(
                "Failed to wipe database at '{}': {}. On Windows, close WZREAD completely first, or restart with WZREAD_WIPE_DB=1 to wipe on next launch.",
                db_path.display(), e
            ))
        }
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_log_dir() -> Result<String, String> {
    log_dir()
        .map(|p| p.to_string_lossy().to_string())
        .ok_or_else(|| "Could not determine log directory".to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_log_files(directory: String) -> Result<Vec<String>, String> {
    let dir = PathBuf::from(directory.trim());
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map_err(|e| format!("Cannot read log directory '{}': {}", dir.display(), e))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".log"))
        .collect();
    names.sort();
    Ok(names)
}
