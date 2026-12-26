use crate::db::pool::{get_db_path, wipe_database};
use crate::paths::log_dir;
use std::path::PathBuf;
use tracing::{error, info};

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
