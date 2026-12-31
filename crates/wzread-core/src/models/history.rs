use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChapterHistoryEntry {
    pub chapter_number: i64,
    pub chapter_slug: String,
    pub title: Option<String>,
    pub page_number: i64,
    pub read_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_duration_seconds: Option<i64>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ReadingHistoryResponse {
    pub history: HashMap<String, ChapterHistoryEntry>,
    pub last_read: Option<ChapterHistoryEntry>,
    pub total_chapters: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_history_json_without_cover_still_deserializes() {
        let old = r#"{"chapter_number":16,"chapter_slug":"16","title":"Raising a Godling","page_number":1,"read_at":"2026-12-15T17:05:07.306662400+00:00"}"#;
        let entry: ChapterHistoryEntry = serde_json::from_str(old).unwrap();
        assert_eq!(entry.cover, None);
    }

    #[test]
    fn cover_round_trips_and_is_omitted_when_absent() {
        let with_cover = ChapterHistoryEntry {
            chapter_number: 1,
            chapter_slug: "1".to_string(),
            title: None,
            page_number: 1,
            read_at: "2026-12-15T17:05:07Z".to_string(),
            cover: Some("https://cdn.example.com/cover.webp".to_string()),
            read_duration_seconds: Some(120),
        };
        let json = serde_json::to_value(&with_cover).unwrap();
        assert_eq!(json["cover"], "https://cdn.example.com/cover.webp");

        let without_cover = ChapterHistoryEntry {
            cover: None,
            ..with_cover
        };
        let json = serde_json::to_value(&without_cover).unwrap();
        assert!(json.get("cover").is_none());
    }
}
