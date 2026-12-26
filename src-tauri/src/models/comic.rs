use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Comic {
    pub id: i64,
    pub extension_id: String,
    pub ext_id: String,
    pub slug: String,
    pub title: String,
    pub alt_title: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub cover: Option<String>,
    pub status: Option<String>,
    pub type_: Option<String>,
    pub favorite: bool,
    pub tag_id: Option<i64>,
    pub last_read: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub latest_chapter: Option<i64>,
    pub latest_chapter_date: Option<String>,
    pub published_date: Option<String>,
    pub last_checked_at: Option<String>,
    pub next_check_at: Option<String>,
    pub chapters_synced_at: Option<String>,
    pub fail_count: Option<i64>,
    pub last_check_error: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub color: Option<String>,
    pub sort_order: i64,
    pub created_at: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct SaveComicInput {
    pub extension_id: String,
    pub id: String,
    pub slug: String,
    pub title: String,
    pub alt_title: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub cover: Option<String>,
    pub status: Option<String>,
    pub type_: Option<String>,
    pub favorite: Option<bool>,
    pub tag_id: Option<i64>,
    #[serde(default)]
    pub latest_chapter: Option<i64>,
    #[serde(default)]
    pub latest_chapter_date: Option<String>,
    #[serde(default)]
    pub published_date: Option<String>,
    #[serde(default)]
    pub chapters_synced_at: Option<String>,
    #[serde(default)]
    pub fail_count: Option<i64>,
    #[serde(default)]
    pub last_check_error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SaveTagInput {
    pub id: Option<i64>,
    pub name: String,
    pub color: Option<String>,
    pub sort_order: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct ReorderTagsInput {
    pub tag_ids: Vec<i64>,
}

/// Lightweight comic entry for library grid listing.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ComicListItem {
    pub id: i64,
    pub extension_id: String,
    pub ext_id: String,
    pub slug: String,
    pub title: String,
    pub cover: Option<String>,
    pub status: Option<String>,
    pub tag_id: Option<i64>,
    pub latest_chapter: Option<i64>,
    pub latest_chapter_date: Option<String>,
    pub created_at: String,
}
