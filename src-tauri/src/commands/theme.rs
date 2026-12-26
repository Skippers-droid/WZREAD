use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn prettify_folder(folder: &str) -> String {
    folder
        .replace(['-', '_'], " ")
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn normalize_theme(value: Value, fallback_folder: &str) -> Option<Value> {
    let mut obj: Map<String, Value> = match value {
        Value::Object(map) => map,
        _ => return None,
    };

    let has_theme_fields = [
        "colors",
        "shadows",
        "typography",
        "components",
        "dark_mode",
        "darkMode",
    ]
    .iter()
    .any(|key| obj.contains_key(*key));
    if !has_theme_fields {
        return None;
    }

    for key in ["colors", "shadows", "typography", "components"] {
        if let Some(v) = obj.get(key) {
            if !v.is_object() {
                return None;
            }
        }
    }

    let folder = obj
        .get("folder")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| fallback_folder.trim().to_string());
    if folder.is_empty() {
        return None;
    }

    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| prettify_folder(&folder));

    let dark_mode = obj
        .get("dark_mode")
        .and_then(Value::as_bool)
        .or_else(|| obj.get("darkMode").and_then(Value::as_bool))
        .unwrap_or(false);

    obj.remove("darkMode");
    obj.insert("name".to_string(), Value::String(name));
    obj.insert("folder".to_string(), Value::String(folder));
    obj.insert("dark_mode".to_string(), Value::Bool(dark_mode));

    Some(Value::Object(obj))
}

fn parse_theme_file(path: &Path, fallback_folder: &str) -> Option<Value> {
    let content = fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&content).ok()?;
    normalize_theme(value, fallback_folder)
}

fn is_json_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("json"))
        .unwrap_or(false)
}

fn collect_json_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_json_file(path))
        .collect();
    files.sort();
    files
}

fn collect_themes(root: &Path) -> Vec<Value> {
    let mut by_folder: std::collections::BTreeMap<String, Value> =
        std::collections::BTreeMap::new();

    let mut entries: Vec<PathBuf> = fs::read_dir(root)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .collect();
    entries.sort();

    for path in entries {
        if path.is_file() {
            if !is_json_file(&path) {
                continue;
            }
            let fallback = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            if let Some(theme) = parse_theme_file(&path, &fallback) {
                if let Some(folder) = theme.get("folder").and_then(Value::as_str) {
                    by_folder.insert(folder.to_string(), theme);
                }
            }
        } else if path.is_dir() {
            let dir_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let preferred = [
                path.join("theme.json"),
                path.join(format!("{}.json", dir_name)),
            ];
            let mut parsed = None;
            for candidate in &preferred {
                if candidate.is_file() {
                    parsed = parse_theme_file(candidate, &dir_name);
                    if parsed.is_some() {
                        break;
                    }
                }
            }
            if parsed.is_none() {
                for candidate in collect_json_files(&path) {
                    parsed = parse_theme_file(&candidate, &dir_name);
                    if parsed.is_some() {
                        break;
                    }
                }
            }
            if let Some(theme) = parsed {
                if let Some(folder) = theme.get("folder").and_then(Value::as_str) {
                    by_folder.insert(folder.to_string(), theme);
                }
            }
        }
    }

    by_folder.into_values().collect()
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_theme_folder() -> Result<Option<String>, String> {
    #[cfg(not(target_os = "android"))]
    {
        use rfd::FileDialog;
        let folder = FileDialog::new()
            .set_title("Choose custom theme folder")
            .pick_folder();
        return Ok(folder.map(|p| p.to_string_lossy().to_string()));
    }
    #[cfg(target_os = "android")]
    {
        tracing::warn!("pick_theme_folder not supported on Android");
        return Ok(None);
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_custom_themes(dir: String) -> Result<Value, String> {
    let trimmed = dir.trim();
    if trimmed.is_empty() {
        return Ok(json!({ "directory": "", "themes": [] }));
    }

    let root = Path::new(trimmed);
    if !root.exists() {
        return Err(format!("Theme folder does not exist: {}", trimmed));
    }
    if !root.is_dir() {
        return Err(format!("Theme path is not a folder: {}", trimmed));
    }

    let themes = collect_themes(root);
    Ok(json!({
        "directory": trimmed,
        "themes": themes,
    }))
}
