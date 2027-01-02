use crate::db::DbConn;
use anyhow::Result;
use rusqlite::{params, OptionalExtension};

/// A persisted compatibility package record (system.db → compat_packages).
/// SQL is the persistent source of truth for installed compat packages;
/// the compat engine's in-memory maps are only a runtime cache of
/// already-loaded packages.
#[derive(Debug, Clone)]
pub struct CompatPackageRecord {
    pub id: String,
    pub path: String,
}

pub struct CompatPackageService;

impl CompatPackageService {
    /// Insert or update the artifact path for a compat package id.
    pub fn save(conn: &DbConn, id: &str, path: &str) -> Result<()> {
        conn.conn().execute(
            r#"
            INSERT INTO compat_packages (id, path)
            VALUES (?1, ?2)
            ON CONFLICT(id) DO UPDATE SET
                path = excluded.path,
                updated_at = CURRENT_TIMESTAMP
            "#,
            params![id, path],
        )?;
        Ok(())
    }

    pub fn remove(conn: &DbConn, id: &str) -> Result<()> {
        conn.conn()
            .execute("DELETE FROM compat_packages WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn path_for(conn: &DbConn, id: &str) -> Result<Option<String>> {
        let path = conn
            .conn()
            .query_row(
                "SELECT path FROM compat_packages WHERE id = ?1",
                params![id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(path)
    }

    pub fn all(conn: &DbConn) -> Result<Vec<CompatPackageRecord>> {
        let mut stmt = conn
            .conn()
            .prepare("SELECT id, path FROM compat_packages")?;
        let rows = stmt.query_map([], |row| {
            Ok(CompatPackageRecord {
                id: row.get(0)?,
                path: row.get(1)?,
            })
        })?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }
}
