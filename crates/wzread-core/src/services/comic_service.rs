use crate::db::DbConn;
use crate::models::*;
use anyhow::Result;
use rusqlite::params;

pub struct ComicService;

fn row_to_comic(row: &rusqlite::Row) -> rusqlite::Result<Comic> {
    Ok(Comic {
        id: row.get(0)?,
        extension_id: row.get(1)?,
        ext_id: row.get(2)?,
        slug: row.get(3)?,
        title: row.get(4)?,
        alt_title: row.get(5)?,
        author: row.get(6)?,
        description: row.get(7)?,
        cover: row.get(8)?,
        status: row.get(9)?,
        type_: row.get(10)?,
        favorite: row.get::<_, i64>(11)? == 1,
        last_read: row.get(12)?,
        created_at: row.get::<_, String>(13)?.parse().unwrap_or_default(),
        updated_at: row.get::<_, String>(14)?.parse().unwrap_or_default(),
        tag_id: row.get::<_, Option<i64>>(15)?,
        latest_chapter: row.get(16)?,
        latest_chapter_date: row.get(17)?,
        published_date: row.get(18)?,
        last_checked_at: row.get(19)?,
        next_check_at: row.get(20)?,
        chapters_synced_at: row.get(21)?,
        fail_count: row.get::<_, Option<i64>>(22)?,
        last_check_error: row.get(23)?,
    })
}

pub fn normalize_status(raw: Option<&str>) -> String {
    let s = raw.unwrap_or("").trim().to_lowercase();
    if s.contains("hiatus") {
        "Hiatus".to_string()
    } else if s.contains("complet") {
        "Completed".to_string()
    } else if s.contains("ongoing")
        || s.contains("releasing")
        || s.contains("active")
        || s.contains("publishing")
    {
        "Ongoing".to_string()
    } else {
        "Unknown".to_string()
    }
}

pub fn parse_comic_date(raw: &str) -> Option<chrono::NaiveDate> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    for fmt in [
        "%Y-%m-%d",
        "%B %d, %Y",
        "%b %d, %Y",
        "%Y-%m-%d %H:%M:%S",
        "%m/%d/%Y",
        "%d %B %Y",
    ] {
        if let Ok(d) = chrono::NaiveDate::parse_from_str(raw, fmt) {
            return Some(d);
        }
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) {
        return Some(dt.date_naive());
    }
    if raw.len() >= 10 {
        if let Ok(d) = chrono::NaiveDate::parse_from_str(&raw[..10], "%Y-%m-%d") {
            return Some(d);
        }
    }
    None
}

pub fn next_check_for(status: &str, latest_date: Option<chrono::NaiveDate>) -> String {
    let days: i64 = match status {
        "Completed" => 365,
        "Hiatus" => 30,
        _ => 7,
    };
    let base = latest_date.unwrap_or_else(|| chrono::Utc::now().date_naive());
    (base + chrono::Duration::days(days))
        .format("%Y-%m-%d")
        .to_string()
}

impl ComicService {
    pub fn get_all_comics(conn: &DbConn) -> Result<Vec<Comic>> {
        let mut stmt = conn
            .conn()
            .prepare("SELECT * FROM comics ORDER BY created_at DESC")?;

        let rows = stmt.query_map([], row_to_comic)?;

        let mut comics = Vec::new();
        for row in rows {
            comics.push(row?);
        }

        Ok(comics)
    }

    pub fn get_all_comics_paginated(
        conn: &DbConn,
        page: i64,
        page_size: i64,
    ) -> Result<(Vec<ComicListItem>, i64)> {
        let offset = (page - 1) * page_size;

        let mut count_stmt = conn.conn().prepare("SELECT COUNT(*) FROM comics")?;
        let total: i64 = count_stmt.query_row([], |row| row.get(0))?;

        let mut stmt = conn.conn().prepare(
            "SELECT id, extension_id, ext_id, slug, title, cover, status, tag_id, latest_chapter, latest_chapter_date, created_at FROM comics ORDER BY created_at DESC LIMIT ? OFFSET ?",
        )?;

        let rows = stmt.query_map(rusqlite::params![page_size, offset], |row| {
            Ok(ComicListItem {
                id: row.get(0)?,
                extension_id: row.get(1)?,
                ext_id: row.get(2)?,
                slug: row.get(3)?,
                title: row.get(4)?,
                cover: row.get(5)?,
                status: row.get(6)?,
                tag_id: row.get::<_, Option<i64>>(7)?,
                latest_chapter: row.get::<_, Option<i64>>(8)?,
                latest_chapter_date: row.get::<_, Option<String>>(9)?,
                created_at: row.get(10)?,
            })
        })?;

        let mut comics = Vec::new();
        for row in rows {
            comics.push(row?);
        }

        Ok((comics, total))
    }

    pub fn get_comic_by_id(conn: &DbConn, comic_id: i64) -> Result<Option<Comic>> {
        let mut stmt = conn
            .conn()
            .prepare("SELECT * FROM comics WHERE id = ?")?;
        let result = stmt.query_row([comic_id], row_to_comic);
        match result {
            Ok(comic) => Ok(Some(comic)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn get_comic(conn: &DbConn, extension_id: &str, id: &str) -> Result<Option<Comic>> {
        let mut stmt = conn
            .conn()
            .prepare("SELECT * FROM comics WHERE extension_id = ? AND ext_id = ?")?;

        let result = stmt.query_row([extension_id, id], row_to_comic);

        match result {
            Ok(comic) => Ok(Some(comic)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save_comic(conn: &DbConn, input: SaveComicInput) -> Result<Comic> {
        let favorite = input.favorite.unwrap_or(false);
        let status = normalize_status(input.status.as_deref());
        let latest_date = input
            .latest_chapter_date
            .as_deref()
            .and_then(parse_comic_date);
        let latest_date_str = latest_date
            .map(|d| d.format("%Y-%m-%d").to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| input.latest_chapter_date.clone().filter(|s| !s.is_empty()));
        let published_date = input
            .published_date
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(|| latest_date_str.clone())
            .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());
        let next_check = next_check_for(&status, latest_date);
        conn.conn().execute(
            r#"
            INSERT INTO comics (
                extension_id, ext_id, slug, title, alt_title, author,
                description, cover, status, type, favorite, tag_id,
                latest_chapter, latest_chapter_date, published_date, next_check_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(extension_id, ext_id) DO UPDATE SET
                slug = excluded.slug,
                title = excluded.title,
                alt_title = excluded.alt_title,
                author = excluded.author,
                description = excluded.description,
                cover = excluded.cover,
                status = excluded.status,
                type = excluded.type,
                favorite = excluded.favorite,
                tag_id = excluded.tag_id,
                latest_chapter = COALESCE(excluded.latest_chapter, comics.latest_chapter),
                latest_chapter_date = COALESCE(excluded.latest_chapter_date, comics.latest_chapter_date),
                published_date = COALESCE(comics.published_date, excluded.published_date),
                next_check_at = excluded.next_check_at,
                updated_at = CURRENT_TIMESTAMP
            "#,
            params![
                input.extension_id,
                input.id,
                input.slug,
                input.title,
                input.alt_title,
                input.author,
                input.description,
                input.cover,
                status,
                input.type_,
                if favorite { 1 } else { 0 },
                input.tag_id,
                input.latest_chapter,
                latest_date_str,
                published_date,
                next_check
            ]
        )?;

        let comic = Self::get_comic(conn, &input.extension_id, &input.id)?
            .ok_or_else(|| anyhow::anyhow!("Failed to retrieve saved comic"))?;

        Ok(comic)
    }

    pub fn record_check(
        conn: &DbConn,
        comic: &Comic,
        status: String,
        latest_chapter: Option<i64>,
        latest_date: Option<chrono::NaiveDate>,
        interval_days: i64,
    ) -> Result<Comic> {
        let merged_chapter = match (comic.latest_chapter, latest_chapter) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        let new_date_str = latest_date.map(|d| d.format("%Y-%m-%d").to_string());
        let merged_date = match (&comic.latest_chapter_date, &new_date_str) {
            (Some(a), Some(b)) => Some(if b > a { b.clone() } else { a.clone() }),
            (Some(a), None) => Some(a.clone()),
            (None, Some(b)) => Some(b.clone()),
            (None, None) => None,
        };
        let merged_date_parsed = merged_date
            .as_deref()
            .and_then(parse_comic_date)
            .or(latest_date);
        let published = comic
            .published_date
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(|| merged_date.clone())
            .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());
        let base = merged_date_parsed.unwrap_or_else(|| chrono::Utc::now().date_naive());
        let next_check = (base + chrono::Duration::days(interval_days.max(1)))
            .format("%Y-%m-%d")
            .to_string();
        let now = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();

        conn.conn().execute(
            "UPDATE comics SET status = ?, latest_chapter = ?, latest_chapter_date = ?, published_date = ?, last_checked_at = ?, next_check_at = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
            params![status, merged_chapter, merged_date, published, now, next_check, comic.id],
        )?;

        Self::get_comic(conn, &comic.extension_id, &comic.ext_id)?
            .ok_or_else(|| anyhow::anyhow!("Failed to retrieve checked comic"))
    }

    pub fn get_due_for_check(conn: &DbConn) -> Result<Vec<Comic>> {
        let mut stmt = conn.conn().prepare(
            "SELECT * FROM comics WHERE COALESCE(status, '') != 'Completed' AND (next_check_at IS NULL OR next_check_at <= date('now')) ORDER BY next_check_at ASC LIMIT 50",
        )?;
        let rows = stmt.query_map([], row_to_comic)?;
        let mut comics = Vec::new();
        for row in rows {
            comics.push(row?);
        }
        Ok(comics)
    }

    pub fn get_latest_updates(conn: &DbConn) -> Result<Vec<Comic>> {
        let mut stmt = conn.conn().prepare(
            "SELECT * FROM comics
             WHERE favorite = 1
               AND latest_chapter IS NOT NULL
               AND latest_chapter_date IS NOT NULL
               AND latest_chapter_date != ''",
        )?;

        let rows = stmt.query_map([], row_to_comic)?;

        let mut comics = Vec::new();
        for row in rows {
            comics.push(row?);
        }

        comics.sort_by(|a, b| {
            let key = |c: &Comic| {
                c.latest_chapter_date
                    .clone()
                    .filter(|s| !s.is_empty())
                    .or_else(|| c.published_date.clone().filter(|s| !s.is_empty()))
                    .unwrap_or_default()
            };
            key(b)
                .cmp(&key(a))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        Ok(comics)
    }

    pub fn toggle_favorite(conn: &DbConn, comic_id: i64) -> Result<bool> {
        let current: i64 = conn.conn().query_row(
            "SELECT favorite FROM comics WHERE id = ?",
            [comic_id],
            |row| row.get(0),
        )?;

        let new_favorite = if current == 1 { 0 } else { 1 };
        conn.conn().execute(
            "UPDATE comics SET favorite = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
            params![new_favorite, comic_id],
        )?;

        Ok(new_favorite == 1)
    }

    pub fn delete_comic(conn: &DbConn, comic_id: i64) -> Result<()> {
        conn.conn()
            .execute("DELETE FROM reading_history WHERE comic_id = ?", [comic_id])?;
        conn.conn()
            .execute("DELETE FROM comics WHERE id = ?", [comic_id])?;
        Ok(())
    }

    pub fn get_all_tags(conn: &DbConn) -> Result<Vec<Tag>> {
        let mut stmt = conn
            .conn()
            .prepare("SELECT * FROM tags ORDER BY sort_order ASC, name ASC")?;

        let rows = stmt.query_map([], |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
                sort_order: row.get(3)?,
                created_at: row.get::<_, String>(4)?.parse().unwrap_or_default(),
            })
        })?;

        let mut tags = Vec::new();
        for row in rows {
            tags.push(row?);
        }

        Ok(tags)
    }

    pub fn save_tag(conn: &DbConn, input: SaveTagInput) -> Result<Tag> {
        let sort_order = input.sort_order.unwrap_or(0);

        if let Some(tag_id) = input.id {
            conn.conn().execute(
                r#"
                UPDATE tags
                SET name = ?,
                    color = COALESCE(?, color),
                    sort_order = COALESCE(?, sort_order)
                WHERE id = ?
                "#,
                params![input.name, input.color, input.sort_order, tag_id],
            )?;
        } else {
            conn.conn().execute(
                r#"
                INSERT INTO tags (name, color, sort_order)
                VALUES (?, ?, ?)
                ON CONFLICT(name) DO UPDATE SET
                    color = excluded.color,
                    sort_order = excluded.sort_order
                "#,
                params![input.name, Option::<String>::None, sort_order],
            )?;
        }

        let tag =
            conn.conn()
                .query_row("SELECT * FROM tags WHERE name = ?", [input.name], |row| {
                    Ok(Tag {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        color: row.get(2)?,
                        sort_order: row.get(3)?,
                        created_at: row.get::<_, String>(4)?.parse().unwrap_or_default(),
                    })
                })?;

        Ok(tag)
    }

    pub fn delete_tag(conn: &DbConn, tag_id: i64) -> Result<()> {
        conn.conn()
            .execute("UPDATE comics SET tag_id = NULL WHERE tag_id = ?", [tag_id])?;
        conn.conn()
            .execute("DELETE FROM tags WHERE id = ?", [tag_id])?;
        Ok(())
    }

    pub fn reorder_tags(conn: &mut DbConn, input: ReorderTagsInput) -> Result<()> {
        let tx = conn.conn_mut().transaction()?;
        for (index, tag_id) in input.tag_ids.iter().enumerate() {
            tx.execute(
                "UPDATE tags SET sort_order = ? WHERE id = ?",
                params![index as i64, tag_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}