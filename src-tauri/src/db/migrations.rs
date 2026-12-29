use rusqlite::{Connection, OptionalExtension, Result};

pub fn run_migrations(conn: &Connection) -> Result<()> {
    for table in ["comics", "reading_history_ext", "tracked_manga"] {
        let has_book_id: i64 = conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM pragma_table_info('{}') WHERE name = 'book_id'",
                table
            ),
            [],
            |row| row.get(0),
        )?;
        let has_ext_id: i64 = conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM pragma_table_info('{}') WHERE name = 'ext_id'",
                table
            ),
            [],
            |row| row.get(0),
        )?;
        if has_book_id > 0 && has_ext_id == 0 {
            conn.execute(
                &format!("ALTER TABLE {} RENAME COLUMN book_id TO ext_id", table),
                [],
            )?;
            tracing::info!("Renamed book_id column to ext_id in {} table", table);
        }
    }

    conn.execute_batch(
        r#"
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS source (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source_name TEXT UNIQUE NOT NULL,
            source_link TEXT NOT NULL,
            source_cover TEXT,
            is_active INTEGER DEFAULT 0,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        DELETE FROM source
            WHERE id NOT IN (
                SELECT MIN(id) FROM source GROUP BY source_link
            );

        CREATE UNIQUE INDEX IF NOT EXISTS idx_source_link_unique
            ON source(source_link);

        CREATE TABLE IF NOT EXISTS loaded_extension (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source_id INTEGER NOT NULL,
            extension_name TEXT NOT NULL,
            extension_description TEXT,
            extension_id TEXT,
            is_active INTEGER DEFAULT 0,
            version TEXT,
            download_status TEXT DEFAULT 'not_downloaded',
            loaded_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (source_id) REFERENCES source(id) ON DELETE CASCADE,
            UNIQUE(source_id, extension_name)
        );

        CREATE TABLE IF NOT EXISTS comics (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            extension_id TEXT NOT NULL,
            ext_id TEXT NOT NULL,
            slug TEXT NOT NULL,
            title TEXT NOT NULL,
            alt_title TEXT,
            author TEXT,
            description TEXT,
            cover TEXT,
            status TEXT,
            type TEXT,
            favorite INTEGER DEFAULT 0,
            last_read TEXT,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(extension_id, ext_id)
        );

        CREATE TABLE IF NOT EXISTS reading_history_ext (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            extension_id TEXT NOT NULL,
            ext_id TEXT NOT NULL,
            history TEXT NOT NULL,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(extension_id, ext_id)
        );

        CREATE TABLE IF NOT EXISTS reading_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            comic_id INTEGER NOT NULL,
            history TEXT NOT NULL,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (comic_id) REFERENCES comics(id) ON DELETE CASCADE,
            UNIQUE(comic_id)
        );

        CREATE TABLE IF NOT EXISTS settings (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            key TEXT UNIQUE NOT NULL,
            value TEXT NOT NULL,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS trackers (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL DEFAULT 'MangaBaka',
            api_key TEXT,
            enabled INTEGER DEFAULT 0,
            base_url TEXT NOT NULL DEFAULT 'https://api.mangabaka.org',
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS tracked_manga (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            extension_id TEXT NOT NULL,
            ext_id TEXT NOT NULL,
            title TEXT NOT NULL,
            tracker_name TEXT NOT NULL DEFAULT 'MangaBaka',
            last_sync DATETIME,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(extension_id, ext_id)
        );

        CREATE INDEX IF NOT EXISTS idx_source_name
            ON source(source_name);

        CREATE INDEX IF NOT EXISTS idx_source_is_active
            ON source(is_active);

        CREATE INDEX IF NOT EXISTS idx_loaded_extension_source_id
            ON loaded_extension(source_id);

        CREATE INDEX IF NOT EXISTS idx_loaded_extension_extension_id
            ON loaded_extension(extension_id);

        CREATE INDEX IF NOT EXISTS idx_loaded_extension_is_active
            ON loaded_extension(is_active);

        CREATE INDEX IF NOT EXISTS idx_comics_extension_id
            ON comics(extension_id);

        CREATE INDEX IF NOT EXISTS idx_comics_favorite
            ON comics(favorite);

        CREATE INDEX IF NOT EXISTS idx_reading_history_ext_extension_id
            ON reading_history_ext(extension_id);

        CREATE INDEX IF NOT EXISTS idx_reading_history_ext_ext_id
            ON reading_history_ext(ext_id);

        CREATE INDEX IF NOT EXISTS idx_reading_history_comic_id
            ON reading_history(comic_id);

        CREATE INDEX IF NOT EXISTS idx_settings_key
            ON settings(key);

        CREATE INDEX IF NOT EXISTS idx_trackers_name
            ON trackers(name);

        CREATE INDEX IF NOT EXISTS idx_tracked_manga_extension_id
            ON tracked_manga(extension_id);

        CREATE INDEX IF NOT EXISTS idx_tracked_manga_ext_id
            ON tracked_manga(ext_id);

        CREATE TABLE IF NOT EXISTS tags (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT UNIQUE NOT NULL,
            color TEXT,
            sort_order INTEGER DEFAULT 0,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE INDEX IF NOT EXISTS idx_tags_name
            ON tags(name);

        CREATE INDEX IF NOT EXISTS idx_tags_sort_order
            ON tags(sort_order);

        INSERT OR IGNORE INTO settings (key, value)
        VALUES
            (
                'user_agent',
                '"Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36"'
            );
        "#,
    )?;

    let has_download_status = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('loaded_extension') WHERE name = 'download_status'",
        [],
        |row| row.get::<_, i64>(0),
    )?;

    if has_download_status == 0 {
        conn.execute_batch(
            r#"
            ALTER TABLE loaded_extension ADD COLUMN download_status TEXT DEFAULT 'not_downloaded';
            "#,
        )?;
        tracing::info!("Added download_status column to loaded_extension table");
    }

    let has_version = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('loaded_extension') WHERE name = 'version'",
        [],
        |row| row.get::<_, i64>(0),
    )?;

    if has_version == 0 {
        conn.execute_batch(
            r#"
            ALTER TABLE loaded_extension ADD COLUMN version TEXT;
            "#,
        )?;
        tracing::info!("Added version column to loaded_extension table");
    }

    let has_tag_id = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('comics') WHERE name = 'tag_id'",
        [],
        |row| row.get::<_, i64>(0),
    )?;

    if has_tag_id == 0 {
        conn.execute_batch(
            r#"
            ALTER TABLE comics ADD COLUMN tag_id INTEGER;
            "#,
        )?;
        tracing::info!("Added tag_id column to comics table");
    }

    let legacy_comic_tag: Option<i64> = conn
        .query_row(
            "SELECT id FROM tags WHERE name = 'Comic' AND sort_order = 0",
            [],
            |row| row.get(0),
        )
        .optional()?;

    if let Some(tag_id) = legacy_comic_tag {
        let in_use: i64 = conn.query_row(
            "SELECT COUNT(*) FROM comics WHERE tag_id = ?",
            [tag_id],
            |row| row.get(0),
        )?;
        if in_use == 0 {
            conn.execute("DELETE FROM tags WHERE id = ?", [tag_id])?;
            tracing::info!("Removed the default 'Comic' tag");
        }
    }

    for table in ["comics", "reading_history_ext", "tracked_manga"] {
        let table_exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
            [table],
            |row| row.get(0),
        )?;
        if table_exists == 0 {
            continue;
        }
        let rewritten = conn.execute(
            &format!(
                "UPDATE {} SET extension_id = 'asurascans-novel', ext_id = substr(ext_id, 8) \
                 WHERE extension_id = 'asurascans' AND ext_id LIKE 'novel__%'",
                table
            ),
            [],
        )?;
        if rewritten > 0 {
            tracing::info!(
                "Migrated {} '{}' novel row(s) to asurascans-novel",
                rewritten,
                table
            );
        }
    }

    for table in ["comics", "reading_history_ext", "tracked_manga"] {
        let table_exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
            [table],
            |row| row.get(0),
        )?;
        if table_exists == 0 {
            continue;
        }
        let _ = conn.execute(
            &format!(
                "UPDATE {} SET ext_id = substr(ext_id, 8) \
                 WHERE extension_id = 'asurascans-novel' AND ext_id LIKE 'novel__%'",
                table
            ),
            [],
        );
    }

    for (column, definition) in [
        ("latest_chapter", "INTEGER"),
        ("latest_chapter_date", "TEXT"),
        ("published_date", "TEXT"),
        ("last_checked_at", "TEXT"),
        ("next_check_at", "TEXT"),
    ] {
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('comics') WHERE name = ?",
            [column],
            |row| row.get(0),
        )?;
        if exists == 0 {
            conn.execute(
                &format!("ALTER TABLE comics ADD COLUMN {} {}", column, definition),
                [],
            )?;
            tracing::info!("Added {} column to comics table", column);
        }
    }

    for (column, definition) in [
        ("chapters_synced_at", "TEXT"),
        ("fail_count", "INTEGER DEFAULT 0"),
        ("last_check_error", "TEXT"),
    ] {
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('comics') WHERE name = ?",
            [column],
            |row| row.get(0),
        )?;
        if exists == 0 {
            conn.execute(
                &format!("ALTER TABLE comics ADD COLUMN {} {}", column, definition),
                [],
            )?;
            tracing::info!("Added {} column to comics table", column);
        }
    }

    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS library_chapters (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            comic_id INTEGER NOT NULL,
            chapter_key TEXT NOT NULL,
            slug TEXT NOT NULL,
            name TEXT,
            number REAL,
            uploaded_at INTEGER,
            fetched_at INTEGER NOT NULL,
            in_feed INTEGER NOT NULL DEFAULT 0,
            UNIQUE(comic_id, chapter_key)
        );
        CREATE INDEX IF NOT EXISTS idx_library_chapters_feed
            ON library_chapters(in_feed, fetched_at DESC);
        CREATE INDEX IF NOT EXISTS idx_library_chapters_comic_id
            ON library_chapters(comic_id);
        "#,
    )?;


    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS sync_meta (
            device_id TEXT PRIMARY KEY,
            device_name TEXT NOT NULL DEFAULT 'WZRead Device',
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            last_sync_at DATETIME
        );

        CREATE TABLE IF NOT EXISTS sync_deletions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            table_name TEXT NOT NULL,
            record_id TEXT NOT NULL,
            changed_at INTEGER NOT NULL,
            changed_by TEXT NOT NULL,
            UNIQUE(table_name, record_id)
        );

        CREATE INDEX IF NOT EXISTS idx_sync_deletions_table_record
            ON sync_deletions(table_name, record_id);
        "#,
    )?;

    for (table, column) in [
        ("comics", "changed_at"),
        ("comics", "changed_by"),
        ("reading_history_ext", "changed_at"),
        ("reading_history_ext", "changed_by"),
        ("tracked_manga", "changed_at"),
        ("tracked_manga", "changed_by"),
    ] {
        let exists: i64 = conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM pragma_table_info('{}') WHERE name = '{}'",
                table, column
            ),
            [],
            |row| row.get(0),
        )?;
        if exists == 0 {
            let def = if column == "changed_at" {
                "INTEGER DEFAULT 0"
            } else {
                "TEXT DEFAULT ''"
            };
            conn.execute(
                &format!("ALTER TABLE {} ADD COLUMN {} {}", table, column, def),
                [],
            )?;
            tracing::info!("Added {}.{} column", table, column);
        }
    }

    let has_device: i64 = conn.query_row("SELECT COUNT(*) FROM sync_meta", [], |row| row.get(0))?;
    if has_device == 0 {
        let device_id = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO sync_meta (device_id, device_name) VALUES (?, ?)",
            [&device_id, "WZRead Device"],
        )?;
        tracing::info!("Created sync device id: {}", device_id);
    }

    let migrated = conn
        .execute(
            "UPDATE loaded_extension SET extension_type = 'suwayomi' WHERE extension_type = 'keiyoushi'",
            [],
        )
        .map_err(|e| {
            tracing::warn!("Failed to migrate keiyoushi extension types: {}", e);
            e
        })
        .unwrap_or(0);
    if migrated > 0 {
        tracing::info!(
            "Migrated {} loaded_extension rows to the suwayomi extension type",
            migrated
        );
    }

    tracing::info!("Database migrations completed");

    Ok(())
}
