use serde_json::Value;
use std::path::PathBuf;
use std::sync::OnceLock;

static APP_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static STORAGE_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn set_app_data_dir(dir: PathBuf) {
    let _ = APP_DATA_DIR.set(dir);
}

pub fn set_storage_dir(dir: PathBuf) {
    let _ = STORAGE_DIR.set(dir);
}

pub fn app_data_dir() -> Option<PathBuf> {
    APP_DATA_DIR
        .get()
        .cloned()
        .or_else(|| dirs::data_local_dir().map(|base| base.join(app_folder())))
}

fn storage_dir_from_config() -> Option<PathBuf> {
    if let Some(dir) = STORAGE_DIR.get() {
        return Some(dir.clone());
    }
    let app_data = app_data_dir()?;
    let pointer = app_data.join("storage.json");
    let content = std::fs::read_to_string(&pointer).ok()?;
    let value: Value = serde_json::from_str(&content).ok()?;
    let path = value.get("storage_dir")?.as_str()?.to_string();
    let dir = PathBuf::from(path);
    let _ = STORAGE_DIR.set(dir.clone());
    Some(dir)
}

pub fn log_dir() -> Option<PathBuf> {
    storage_dir_from_config()
        .map(|p| p.join("logs"))
        .or_else(|| Some(app_data_dir()?.join("logs")))
}

pub fn extensions_dir() -> Option<PathBuf> {
    storage_dir_from_config()
        .map(|p| p.join("extension"))
        .or_else(|| Some(app_data_dir()?.join("extension")))
}

#[cfg(not(target_os = "android"))]
pub fn ensure_default_data_dir() -> Option<PathBuf> {
    if STORAGE_DIR.get().is_some() || APP_DATA_DIR.get().is_some() {
        return app_data_dir();
    }
    let profile = std::env::var("USERPROFILE").ok()?;
    let dir = PathBuf::from(profile).join("Downloads").join("data");
    let subdirs = [
        "library/comics",
        "library/novels",
        "cache",
        "thumbnails",
        "logs",
        "extension",
    ];
    for subdir in subdirs {
        if std::fs::create_dir_all(dir.join(subdir)).is_err() {
            return None;
        }
    }
    set_app_data_dir(dir.clone());
    Some(dir)
}

#[cfg(not(target_os = "linux"))]
pub fn app_folder() -> &'static str {
    "WZREAD"
}
