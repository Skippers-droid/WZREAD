use crate::db::DbConn;
use anyhow::{anyhow, Result};
use chrono::{Utc, DateTime};
use rusqlite::params;

pub struct ChapterDiff {
    pub new: Vec<ChapterEntry>,
    pub deleted: Vec<ChapterEntry>,
    pub updated: Vec<ChapterEntry>,
}

#[derive(Debug, Clone)]
pub struct ChapterEntry {
    pub chapter_key: String,
    pub slug: String,
    pub name: Option<String>,
    pub number: Option<f64>,
    pub uploaded_at: Option<i64>,
}

pub fn diff_chapters(
    stored: &[ChapterEntry],
    fetched: &[ChapterEntry],
    first_sync: bool,
    old_latest: Option<f64>,
    _now_ms: i64,
) -> Result<ChapterDiff> {
    if fetched.is_empty() {
        return Err(anyhow!(
            "Empty fetched chapter list - refusing to delete stored chapters"
        ));
    }

    let stored_by_key: std::collections::HashMap<&str, &ChapterEntry> =
        stored.iter().map(|e| (e.chapter_key.as_str(), e)).collect();

    let stored_keys: std::collections::HashSet<&str> =
        stored.iter().map(|e| e.chapter_key.as_str()).collect();
    let fetched_keys: std::collections::HashSet<&str> =
        fetched.iter().map(|e| e.chapter_key.as_str()).collect();

    let removed_keys: std::collections::HashSet<&str> =
        stored_keys.difference(&fetched_keys).cloned().collect();

    let mut new_entries = Vec::new();
    let mut deleted_entries = Vec::new();
    let mut updated_entries = Vec::new();

    for fetched_entry in fetched {
        match stored_by_key.get(fetched_entry.chapter_key.as_str()) {
            None => {
                let is_reupload = removed_keys.iter().any(|rk| {
                    fetched_entry.number
                        == stored_by_key.get(*rk).and_then(|se| se.number)
                });

                if is_reupload {
                    new_entries.push(ChapterEntry {
                        chapter_key: fetched_entry.chapter_key.clone(),
                        slug: fetched_entry.slug.clone(),
                        name: fetched_entry.name.clone(),
                        number: fetched_entry.number,
                        uploaded_at: fetched_entry.uploaded_at,
                    });
                } else if first_sync {
                    let _in_feed = fetched_entry
                        .number
                        .map(|n| old_latest.map_or(true, |old| n > old))
                        .unwrap_or(true);
                    new_entries.push(ChapterEntry {
                        chapter_key: fetched_entry.chapter_key.clone(),
                        slug: fetched_entry.slug.clone(),
                        name: fetched_entry.name.clone(),
                        number: fetched_entry.number,
                        uploaded_at: fetched_entry.uploaded_at,
                    });
                } else {
                    new_entries.push(ChapterEntry {
                        chapter_key: fetched_entry.chapter_key.clone(),
                        slug: fetched_entry.slug.clone(),
                        name: fetched_entry.name.clone(),
                        number: fetched_entry.number,
                        uploaded_at: fetched_entry.uploaded_at,
                    });
                }
            }
            Some(stored_entry) => {
                if stored_entry.name != fetched_entry.name
                    || stored_entry.number != fetched_entry.number
                    || stored_entry.uploaded_at != fetched_entry.uploaded_at
                {
                    updated_entries.push(ChapterEntry {
                        chapter_key: fetched_entry.chapter_key.clone(),
                        slug: fetched_entry.slug.clone(),
                        name: fetched_entry.name.clone(),
                        number: fetched_entry.number,
                        uploaded_at: fetched_entry.uploaded_at,
                    });
                }
            }
        }
    }

    for stored_entry in stored {
        if removed_keys.contains(stored_entry.chapter_key.as_str()) {
            deleted_entries.push((*stored_entry).clone());
        }
    }

    Ok(ChapterDiff {
        new: new_entries,
        deleted: deleted_entries,
        updated: updated_entries,
    })
}

pub fn apply_chapter_diff(
    conn: &mut DbConn,
    comic_id: i64,
    diff: &ChapterDiff,
    now_ms: i64,
    first_sync: bool,
    old_latest: Option<f64>,
) -> Result<()> {
    let tx = conn.conn_mut().transaction()?;

    for deleted in &diff.deleted {
        tx.execute(
            "DELETE FROM library_chapters WHERE comic_id = ? AND chapter_key = ?",
            params![comic_id, deleted.chapter_key],
        )?;
    }

    for updated in &diff.updated {
        tx.execute(
            "UPDATE library_chapters SET name = ?, number = ?, uploaded_at = ?, fetched_at = ? WHERE comic_id = ? AND chapter_key = ?",
            params![
                updated.name,
                updated.number,
                updated.uploaded_at,
                now_ms,
                comic_id,
                updated.chapter_key
            ],
        )?;
    }

    for new_chapter in &diff.new {
        let in_feed = if first_sync {
            new_chapter
                .number
                .map(|n| old_latest.map_or(true, |old| n > old))
                .unwrap_or(true) as i64
        } else {
            1
        };

        tx.execute(
            "INSERT INTO library_chapters (comic_id, chapter_key, slug, name, number, uploaded_at, fetched_at, in_feed) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                comic_id,
                new_chapter.chapter_key,
                new_chapter.slug,
                new_chapter.name,
                new_chapter.number,
                new_chapter.uploaded_at,
                now_ms,
                in_feed
            ],
        )?;
    }

    tx.commit()?;
    Ok(())
}

pub fn get_stored_chapters(conn: &DbConn, comic_id: i64) -> Result<Vec<ChapterEntry>> {
    let mut stmt = conn.conn().prepare(
        "SELECT chapter_key, slug, name, number, uploaded_at FROM library_chapters WHERE comic_id = ?",
    )?;
    let rows = stmt.query_map(params![comic_id], |row| {
        Ok(ChapterEntry {
            chapter_key: row.get(0)?,
            slug: row.get(1)?,
            name: row.get(2)?,
            number: row.get(3)?,
            uploaded_at: row.get(4)?,
        })
    })?;
    let mut chapters = Vec::new();
    for row in rows {
        chapters.push(row?);
    }
    Ok(chapters)
}

pub fn clear_feed_flags(conn: &DbConn, comic_id: i64) -> Result<()> {
    conn.conn().execute(
        "UPDATE library_chapters SET in_feed = 0 WHERE comic_id = ?",
        params![comic_id],
    )?;
    Ok(())
}

pub fn compute_next_check_interval(upload_days: &[i64]) -> i64 {
    if upload_days.len() < 3 {
        return 7;
    }

    let mut gaps: Vec<i64> = upload_days
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|g| *g > 0)
        .collect();

    if gaps.is_empty() {
        return 7;
    }

    gaps.sort_unstable();
    let median = gaps[gaps.len() / 2];

    median.clamp(1, 28)
}

pub fn ms_to_iso(ms: i64) -> String {
    let dt = DateTime::from_timestamp_millis(ms).unwrap_or_else(|| Utc::now());
    dt.format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn ms_to_date(ms: i64) -> String {
    let dt = DateTime::from_timestamp_millis(ms).unwrap_or_else(|| Utc::now());
    dt.format("%Y-%m-%d").to_string()
}
