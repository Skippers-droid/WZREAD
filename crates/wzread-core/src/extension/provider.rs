use anyhow::{anyhow, Result};
use serde_json::Value;
use wzsource::compat::{EngineKind, SourceId, SourceRuntime};

use crate::models::ChapterImagesResult;

pub const TACHIYOMI_PREFIX: &str = "tachiyomi:";

pub fn is_compat(id: &str) -> bool {
    let trimmed = id.trim();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with(TACHIYOMI_PREFIX)
        || lower.starts_with("mihon:")
        || lower.starts_with("ireader:")
        || lower.starts_with("compat:")
        || lower.starts_with("aniyomi:")
        || lower.starts_with("apk:")
        || lower.starts_with("eu.kanade.tachiyomi.extension.")
}

pub fn compat_package(extension_id: &str) -> Option<String> {
    if !is_compat(extension_id) {
        return None;
    }
    let trimmed = extension_id.trim();
    for prefix in [
        "tachiyomi:",
        "mihon:",
        "ireader:",
        "compat:",
        "aniyomi:",
        "apk:",
    ] {
        if trimmed
            .get(..prefix.len())
            .map(|value| value.eq_ignore_ascii_case(prefix))
            .unwrap_or(false)
        {
            return Some(trimmed[prefix.len()..].trim().to_string());
        }
    }
    Some(trimmed.to_string())
}

fn source_id(extension_id: &str) -> SourceId {
    if is_compat(extension_id) {
        SourceId::new(extension_id)
    } else {
        SourceId::canonical(EngineKind::Compat, extension_id)
    }
}

pub fn invalidate_provider_cache() {
    wzsource::core::cache::invalidate_all();
}

pub async fn browse(source: &str, kind: &str, page: i64, query: Option<&str>) -> Result<Value> {
    let src = source_id(source);
    let registry = wzsource::compat::registry();
    let result = match kind {
        "search" => registry.search(&src, query.unwrap_or_default()).await,
        "latest" => registry.latest(&src, page).await,
        _ => registry.popular(&src, page).await,
    }
    .map_err(|error| anyhow!(error.to_string()))?;
    Ok(serde_json::to_value(result)?)
}

pub async fn manga_info(extension_id: &str, book_id: &str) -> Result<Value> {
    let src = source_id(extension_id);
    let result = wzsource::compat::registry()
        .manga_info(&src, book_id)
        .await
        .map_err(|error| anyhow!(error.to_string()))?;
    Ok(serde_json::to_value(result)?)
}

pub async fn chapter_images(
    extension_id: &str,
    book_id: &str,
    chapter: &str,
    page: i64,
    per_page: i64,
) -> Result<ChapterImagesResult> {
    let src = source_id(extension_id);
    wzsource::compat::registry()
        .chapter_images(&src, book_id, chapter, page, per_page)
        .await
        .map_err(|error| anyhow!(error.to_string()))
}
