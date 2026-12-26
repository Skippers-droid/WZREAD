use anyhow::Result;
use std::collections::HashMap;

use crate::models::ExtensionInfo;

fn normalize_id(s: &str) -> String {
    s.trim().to_lowercase()
}

fn normalize_slug(s: &str) -> String {
    let trimmed = s.trim();
    let stripped = trimmed.trim_matches('/');
    stripped.to_lowercase()
}

fn is_valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_' || c == '.')
}

pub struct ValidatedMangaInfo {
    pub extension_id: String,
    pub id: String,
}

pub fn validate_manga_info_request(
    extension_id: &str,
    id: &str,
    extensions: &HashMap<String, ExtensionInfo>,
    active_ids: &[String],
) -> Result<ValidatedMangaInfo> {
    let ext_id = normalize_id(extension_id);
    let book = normalize_slug(id);

    if ext_id.is_empty() {
        return Err(anyhow::anyhow!("Invalid request: extension_id is empty"));
    }

    if !extensions.contains_key(&ext_id) {
        return Err(anyhow::anyhow!(
            "Invalid request: extension_id '{}' is not loaded",
            ext_id
        ));
    }

    if !active_ids.iter().any(|id| id == &ext_id) {
        return Err(anyhow::anyhow!(
            "Invalid request: extension_id '{}' is not active",
            ext_id
        ));
    }

    if book.is_empty() {
        return Err(anyhow::anyhow!("Invalid request: id is empty"));
    }

    if book == ext_id {
        return Err(anyhow::anyhow!(
            "Invalid request: id '{}' looks like an extension id, not a manga slug",
            book
        ));
    }

    if !is_valid_slug(&book) {
        return Err(anyhow::anyhow!(
            "Invalid request: id '{}' contains invalid characters for a manga slug",
            book
        ));
    }

    Ok(ValidatedMangaInfo {
        extension_id: ext_id,
        id: book,
    })
}
