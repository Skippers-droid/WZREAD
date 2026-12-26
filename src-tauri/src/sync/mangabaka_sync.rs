//! Mangabaka (MangaBaka) sync operations.
//! Handles library tracking, series matching, and upserts to MangaBaka API.

use crate::tracker_api::{
    fetch_mangabaka_library, get_library_entry, get_mangabaka_series_info, match_mangabaka_series_id,
    upsert_library_entry, verify_mangabaka_key, MANGAKA_BASE_URL,
};
use serde_json::Value;

/// Verify a MangaBaka API key by fetching the user profile.
pub async fn verify_mangabaka(api_key: &str) -> Result<Value, String> {
    verify_mangabaka_key(api_key).await
}

/// Match a series title to a MangaBaka series ID.
pub async fn mangabaka_match_series(title: &str) -> Result<Option<i64>, String> {
    match_mangabaka_series_id(title).await
}

/// Get a library entry for a specific series.
pub async fn mangabaka_get_library_entry(api_key: &str, series_id: i64) -> Result<Option<Value>, String> {
    get_library_entry(api_key, series_id).await
}

/// Upsert (create or update) a library entry on MangaBaka.
pub async fn mangabaka_upsert_library_entry(
    api_key: &str,
    series_id: i64,
    payload: &Value,
) -> Result<Value, String> {
    upsert_library_entry(api_key, series_id, payload).await
}

/// Fetch the entire MangaBaka library for a user.
pub async fn mangabaka_fetch_library(api_key: &str) -> Result<Vec<Value>, String> {
    fetch_mangabaka_library(api_key).await
}

/// Get series info from MangaBaka.
pub async fn mangabaka_get_series_info(series_id: i64) -> Result<crate::tracker_api::MangabakaSeriesInfo, String> {
    get_mangabaka_series_info(series_id).await
}

/// The base URL for the MangaBaka API.
pub fn mangabaka_base_url() -> &'static str {
    MANGAKA_BASE_URL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_base_url() {
        assert!(!mangabaka_base_url().is_empty());
    }
}
