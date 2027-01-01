use crate::db::DbConn;
use crate::models::*;
use anyhow::Result;
use rusqlite::params;

fn native_extension_id(extension_id: &str) -> String {
    let trimmed = extension_id.trim();
    for prefix in [
        "tachiyomi:",
        "mihon:",
        "ireader:",
        "compat:",
        "aniyomi:",
        "apk:",
        "lnreader:",
        "aidoku:",
        "paperback:",
    ] {
        if trimmed
            .get(..prefix.len())
            .map(|value| value.eq_ignore_ascii_case(prefix))
            .unwrap_or(false)
        {
            return trimmed[prefix.len()..].to_string();
        }
    }
    trimmed.to_string()
}

pub struct SourceService;

impl SourceService {
    pub fn get_all_sources(conn: &DbConn) -> Result<Vec<SourceWithExtensions>> {
        let mut stmt = conn.conn().prepare(
            r#"
            SELECT 
                s.id,
                s.source_name,
                s.source_link,
                s.source_cover,
                s.is_active,
                s.created_at,
                s.updated_at,
                GROUP_CONCAT(le.extension_name) as loaded_extensions,
                GROUP_CONCAT(le.is_active) as loaded_extensions_active,
                GROUP_CONCAT(le.extension_id) as loaded_extension_ids,
                GROUP_CONCAT(le.download_status) as download_statuses
            FROM source s
            LEFT JOIN loaded_extension le ON s.id = le.source_id
            GROUP BY s.id
            ORDER BY s.created_at DESC
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            Ok(SourceWithExtensions {
                id: row.get(0)?,
                source_name: row.get(1)?,
                source_link: row.get(2)?,
                source_cover: row.get(3)?,
                is_active: row.get::<_, i64>(4)? == 1,
                created_at: row.get::<_, String>(5)?.parse().unwrap_or_default(),
                updated_at: row.get::<_, String>(6)?.parse().unwrap_or_default(),
                loaded_extensions: row.get(7)?,
                loaded_extensions_active: row.get(8)?,
                loaded_extension_ids: row.get(9)?,
                download_statuses: row.get(10)?,
            })
        })?;

        let mut sources = Vec::new();
        for row in rows {
            sources.push(row?);
        }

        Ok(sources)
    }

    pub fn get_active_source(conn: &DbConn) -> Result<Option<Source>> {
        let mut stmt = conn
            .conn()
            .prepare("SELECT * FROM source WHERE is_active = 1 LIMIT 1")?;

        let result = stmt.query_row([], |row| {
            Ok(Source {
                id: row.get(0)?,
                source_name: row.get(1)?,
                source_link: row.get(2)?,
                source_cover: row.get(3)?,
                is_active: row.get::<_, i64>(4)? == 1,
                created_at: row.get::<_, String>(5)?.parse().unwrap_or_default(),
                updated_at: row.get::<_, String>(6)?.parse().unwrap_or_default(),
            })
        });

        match result {
            Ok(source) => Ok(Some(source)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save_source(
        conn: &DbConn,
        source_name: &str,
        source_link: &str,
        is_active: bool,
    ) -> Result<Source> {
        let existing: Option<(String, String)> = conn
            .conn()
            .query_row(
                "SELECT source_name, source_link FROM source \
                 WHERE lower(trim(source_name)) = lower(trim(?1)) OR trim(source_link) = trim(?2) \
                 LIMIT 1",
                params![source_name, source_link],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .ok();

        if let Some((existing_name, _)) = existing {
            if existing_name.trim().eq_ignore_ascii_case(source_name.trim()) {
                anyhow::bail!("A source named \"{}\" already exists", existing_name);
            }
            anyhow::bail!(
                "A source with this link already exists (\"{}\")",
                existing_name
            );
        }

        conn.conn().execute(
            "INSERT INTO source (source_name, source_link, is_active) VALUES (?, ?, ?)",
            params![source_name, source_link, if is_active { 1 } else { 0 }],
        )?;
        let source_id = conn.conn().last_insert_rowid();

        let source = SourceService::stmt_query_source_by_id(conn, source_id)?;

        Ok(source)
    }

    fn stmt_query_source_by_id(conn: &DbConn, source_id: i64) -> Result<Source> {
        let mut stmt = conn.conn().prepare("SELECT * FROM source WHERE id = ?")?;

        let source = stmt.query_row([source_id], |row| {
            Ok(Source {
                id: row.get(0)?,
                source_name: row.get(1)?,
                source_link: row.get(2)?,
                source_cover: row.get(3)?,
                is_active: row.get::<_, i64>(4)? == 1,
                created_at: row.get::<_, String>(5)?.parse().unwrap_or_default(),
                updated_at: row.get::<_, String>(6)?.parse().unwrap_or_default(),
            })
        })?;

        Ok(source)
    }

    pub fn set_active_source(conn: &DbConn, source_id: i64, is_active: bool) -> Result<()> {
        conn.conn().execute(
            "UPDATE source SET is_active = ? WHERE id = ?",
            params![if is_active { 1 } else { 0 }, source_id],
        )?;

        Ok(())
    }

    pub fn delete_source(conn: &DbConn, id: i64) -> Result<()> {
        conn.conn()
            .execute("DELETE FROM loaded_extension WHERE source_id = ?", [id])?;

        conn.conn()
            .execute("DELETE FROM source WHERE id = ?", [id])?;

        Ok(())
    }

    pub fn get_active_extensions(conn: &DbConn) -> Result<Vec<LoadedExtension>> {
        let mut stmt = conn.conn().prepare(
            r#"
            SELECT le.*
            FROM loaded_extension le
            JOIN source s ON le.source_id = s.id
            WHERE le.is_active = 1 AND s.is_active = 1
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            Ok(LoadedExtension {
                id: row.get(0)?,
                source_id: row.get(1)?,
                extension_name: row.get(2)?,
                extension_description: row.get(3)?,
                extension_id: row.get(4)?,
                is_active: row.get::<_, i64>(5)? == 1,
                version: row.get(6)?,
                download_status: row.get(7)?,
                loaded_at: row.get::<_, String>(8)?.parse().unwrap_or_default(),
            })
        })?;

        let mut extensions = Vec::new();
        for row in rows {
            extensions.push(row?);
        }
        Ok(extensions)
    }

    pub fn get_running_extensions(conn: &DbConn) -> Result<Vec<String>> {
        let mut stmt = conn.conn().prepare(
            r#"
            SELECT le.extension_id
            FROM loaded_extension le
            JOIN source s ON le.source_id = s.id
            WHERE le.is_active = 1 AND s.is_active = 1 AND le.extension_id IS NOT NULL
            "#,
        )?;

        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;

        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
    }

    pub fn get_loaded_extensions(conn: &DbConn, source_id: i64) -> Result<Vec<LoadedExtension>> {
        let mut stmt = conn.conn().prepare(
            "SELECT * FROM loaded_extension WHERE source_id = ? ORDER BY extension_name",
        )?;
        let rows = stmt.query_map([source_id], |row| {
            Ok(LoadedExtension {
                id: row.get(0)?,
                source_id: row.get(1)?,
                extension_name: row.get(2)?,
                extension_description: row.get(3)?,
                extension_id: row.get(4)?,
                is_active: row.get::<_, i64>(5)? == 1,
                version: row.get(6)?,
                download_status: row.get(7)?,
                loaded_at: row.get::<_, String>(8)?.parse().unwrap_or_default(),
            })
        })?;
        let mut extensions = Vec::new();
        for row in rows {
            extensions.push(row?);
        }
        Ok(extensions)
    }

    pub fn update_extension_metadata(
        conn: &DbConn,
        source_id: i64,
        extension_id: &str,
        name: &str,
        description: &str,
        version: &str,
    ) -> Result<()> {
        conn.conn().execute(
            "UPDATE loaded_extension SET extension_name = ?, extension_description = ?, version = ?, download_status = 'completed' \
             WHERE source_id = ? AND extension_id = ?",
            params![name, description, version, source_id, extension_id],
        )?;
        Ok(())
    }

    pub fn get_installed_extension_versions(
        conn: &DbConn,
    ) -> Result<std::collections::HashMap<String, String>> {
        let mut stmt = conn.conn().prepare(
            "SELECT extension_id, version FROM loaded_extension WHERE version IS NOT NULL AND extension_id IS NOT NULL"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map = std::collections::HashMap::new();
        for row in rows {
            let (id, version) = row?;
            map.insert(id, version);
        }
        Ok(map)
    }

    pub fn set_active_extension(
        conn: &mut DbConn,
        extension_id: &str,
        is_active: bool,
    ) -> Result<()> {
        let bare = native_extension_id(extension_id);
        conn.conn().execute(
            "UPDATE loaded_extension SET is_active = ? WHERE extension_id IN (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                if is_active { 1 } else { 0 },
                extension_id,
                bare,
                format!("compat:{}", bare),
                format!("tachiyomi:{}", bare),
                format!("mihon:{}", bare),
                format!("ireader:{}", bare),
                format!("aniyomi:{}", bare),
                format!("apk:{}", bare),
                format!("lnreader:{}", bare),
                format!("aidoku:{}", bare),
                format!("paperback:{}", bare)
            ],
        )?;

        Ok(())
    }

    pub fn uninstall_extension(conn: &mut DbConn, extension_id: &str) -> Result<()> {
        let bare = native_extension_id(extension_id);
        conn.conn().execute(
            "DELETE FROM loaded_extension WHERE extension_id IN (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            rusqlite::params![
                extension_id,
                bare,
                format!("compat:{}", bare),
                format!("tachiyomi:{}", bare),
                format!("mihon:{}", bare),
                format!("ireader:{}", bare),
                format!("aniyomi:{}", bare),
                format!("apk:{}", bare),
                format!("lnreader:{}", bare),
                format!("aidoku:{}", bare),
                format!("paperback:{}", bare)
            ],
        )?;

        Ok(())
    }

    pub fn save_loaded_extensions(
        conn: &mut DbConn,
        source_id: i64,
        extensions: &[ExtensionListItem],
    ) -> Result<()> {
        let tx = conn.conn_mut().transaction()?;

        {
            let mut stmt = tx.prepare(
                r#"
                INSERT OR REPLACE INTO loaded_extension (source_id, extension_name, extension_description, extension_id, is_active, download_status, version)
                VALUES (?, ?, ?, ?, ?, ?, ?)
                "#,
            )?;

            let mut seen = std::collections::HashSet::new();
            for ext in extensions {
                if !seen.insert(ext.id.clone()) {
                    continue;
                }
                stmt.execute(params![
                    source_id,
                    ext.name,
                    ext.description,
                    ext.id,
                    if ext.is_active { 1 } else { 0 },
                    ext.download_status,
                    ext.version,
                ])?;
            }
        }

        tx.commit()?;
        Ok(())
    }
}
