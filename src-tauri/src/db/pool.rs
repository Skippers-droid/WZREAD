use anyhow::{Context, Result};
use r2d2::{Pool, PooledConnection};
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::Connection;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

use super::migrations::run_migrations;

type RawPool = Pool<SqliteConnectionManager>;

#[derive(Clone)]
pub struct DbPool {
    current: Arc<RwLock<Arc<RawPool>>>,
}

impl DbPool {
    fn from_raw(pool: RawPool) -> Self {
        Self {
            current: Arc::new(RwLock::new(Arc::new(pool))),
        }
    }

    pub fn get(&self) -> std::result::Result<PooledConnection<SqliteConnectionManager>, r2d2::Error> {
        let pool = match self.current.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        pool.get()
    }

    pub fn replace_from(&self, other: &DbPool) {
        let next = match other.current.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        match self.current.write() {
            Ok(mut guard) => *guard = next,
            Err(poisoned) => *poisoned.into_inner() = next,
        }
    }
}

static ACTIVE: OnceLock<DbPool> = OnceLock::new();

pub fn set_active_pool(pool: DbPool) {
    let _ = ACTIVE.set(pool);
}

pub fn active_pool() -> Option<&'static DbPool> {
    ACTIVE.get()
}

pub fn switch_account_pool(account_id: i64) -> Result<()> {
    let next = init_account_pool(account_id)?;
    let active = ACTIVE
        .get()
        .context("Database not initialized")?;
    active.replace_from(&next);
    Ok(())
}

pub struct DbConn(pub PooledConnection<SqliteConnectionManager>);

impl DbConn {
    pub fn get(pool: &DbPool) -> Result<Self> {
        Ok(Self(pool.get()?))
    }

    pub fn open_from_path(db_path: &Path) -> Result<Self> {
        let manager = SqliteConnectionManager::file(db_path);
        let pool = Pool::builder()
            .max_size(if cfg!(target_os = "android") { 4 } else { 24 })
            .build(manager)?;
        let conn = pool.get()?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "cache_size", -1000)?;
        conn.pragma_update(None, "temp_store", "FILE")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Ok(Self(conn))
    }

    pub fn conn(&self) -> &Connection {
        &self.0
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.0
    }
}

pub fn is_readonly_error(e: &anyhow::Error) -> bool {
    e.chain().any(|cause| {
        let msg = cause.to_string().to_lowercase();
        msg.contains("readonly") || msg.contains("read-only") || msg.contains("read only")
    })
}

fn try_init_pool(db_path: &Path) -> Result<RawPool> {
    let manager = SqliteConnectionManager::file(db_path);
    let pool = Pool::builder()
        .max_size(if cfg!(target_os = "android") { 4 } else { 24 })
        .build(manager)
        .with_context(|| {
            format!(
                "Failed to open SQLite connection pool for database at '{}'",
                db_path.display()
            )
        })?;

    let conn = pool.get().with_context(|| {
        format!(
            "Failed to get a connection to database at '{}'",
            db_path.display()
        )
    })?;

    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "cache_size", -1000)?;
    conn.pragma_update(None, "temp_store", "FILE")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;

    run_migrations(&conn).with_context(|| {
        format!(
            "Failed to run database migrations on '{}'",
            db_path.display()
        )
    })?;

    let mut stmt = conn
        .prepare("SELECT key, value FROM settings")
        .with_context(|| {
            format!(
                "Failed to read settings from database at '{}'",
                db_path.display()
            )
        })?;
    let rows = stmt.query_map([], |row| {
        let key: String = row.get(0)?;
        let value: String = row.get(1)?;
        Ok((key, value))
    })?;

    for row in rows {
        let (key, value) = row?;
        tracing::info!("Setting: {} = {}", key, value);
    }

    Ok(pool)
}

pub fn account_db_path(account_id: i64) -> Result<PathBuf> {
    let base = crate::paths::app_data_dir().context(
        "Could not determine a local data directory for WZREAD \
         (LOCALAPPDATA / HOME is not set).",
    )?;
    let dir = base.join("accounts").join(account_id.to_string());
    fs::create_dir_all(&dir).with_context(|| {
        format!(
            "Failed to create account data directory '{}'",
            dir.display()
        )
    })?;
    Ok(dir.join("data.db"))
}

pub fn init_account_pool(account_id: i64) -> Result<DbPool> {
    let db_path = account_db_path(account_id)?;
    try_init_pool(&db_path).map(DbPool::from_raw)
}

pub fn init_pool() -> Result<DbPool> {
    let primary_path = get_db_path()?;

    if should_wipe_on_startup() {
        tracing::warn!("WZREAD_WIPE_DB is set — wiping database before initialization");
        if let Err(e) = wipe_database(&primary_path) {
            tracing::error!("Failed to wipe database before init: {:#}", e);
        } else {
            tracing::info!(
                "Database wiped successfully at '{}'",
                primary_path.display()
            );
        }
    }

    match try_init_pool(&primary_path) {
        Ok(pool) => return Ok(DbPool::from_raw(pool)),
        Err(e) if is_readonly_error(&e) => {
            tracing::warn!(
                "Primary database path '{}' is not writable, trying fallbacks: {:#}",
                primary_path.display(),
                e
            );
        }
        Err(e) => return Err(e),
    }

    let base = crate::paths::app_data_dir().context("Could not determine LOCALAPPDATA")?;

    let folder = crate::paths::app_folder();

    let mut fallback_dirs: Vec<PathBuf> = Vec::new();
    fallback_dirs.push(base.join(format!("{}\\db", folder)));
    fallback_dirs.push(base.join(format!("{}\\data", folder)));

    #[cfg(target_os = "windows")]
    {
        if let Some(parent) = base.parent() {
            fallback_dirs.push(parent.join("LocalLow").join(folder));
        }
    }

    if let Some(cache) = dirs::cache_dir() {
        fallback_dirs.push(cache.join(folder));
    }

    fallback_dirs.push(std::env::temp_dir().join(folder));

    let mut last_error = None;
    for dir in &fallback_dirs {
        if fs::create_dir_all(dir).is_err() {
            continue;
        }

        let db_path = dir.join("data.db");
        match try_init_pool(&db_path) {
            Ok(pool) => {
                tracing::info!("Using fallback database directory: '{}'", dir.display());
                return Ok(DbPool::from_raw(pool));
            }
            Err(e) => {
                last_error = Some(e);
                if let Some(ref last) = last_error {
                    tracing::warn!(
                        "Fallback database path '{}' is not writable: {:#}",
                        db_path.display(),
                        last
                    );
                }
            }
        }
    }

    Err(last_error.unwrap_or_else(|| {
        anyhow::anyhow!(
            "Could not open or create a writable database. Tried primary path '{}' \
             and {} fallback locations. SQLite needs a writable directory to create \
             journal/WAL sidecar files (*-journal, *-wal, *-shm). \
             Check permissions, free disk space, and antivirus blocking. \
             No data was deleted.",
            primary_path.display(),
            fallback_dirs.len()
        )
    }))
}

pub fn wipe_database(db_path: &Path) -> Result<()> {
    let dir = db_path
        .parent()
        .context("Database path has no parent directory")?;

    let mut files_to_remove: Vec<PathBuf> = Vec::new();
    files_to_remove.push(db_path.to_path_buf());

    for suffix in ["-journal", "-wal", "-shm"] {
        let sidecar = db_path.with_extension(format!("db{}", suffix));
        files_to_remove.push(sidecar);
    }

    for suffix in ["journal", "wal", "shm"] {
        let sidecar = dir.join(format!("data.db-{}", suffix));
        if !files_to_remove.contains(&sidecar) {
            files_to_remove.push(sidecar);
        }
    }

    let mut removed = 0;
    let mut errors = Vec::new();
    for path in &files_to_remove {
        if path.exists() {
            match fs::remove_file(path) {
                Ok(()) => {
                    removed += 1;
                    tracing::info!("Wiped database file: {}", path.display());
                }
                Err(e) => {
                    errors.push(format!("{}: {}", path.display(), e));
                    tracing::warn!("Failed to wipe {}: {}", path.display(), e);
                }
            }
        }
    }

    if !errors.is_empty() {
        return Err(anyhow::anyhow!(
            "Partially wiped database ({} files removed). Errors: {}",
            removed,
            errors.join("; ")
        ));
    }

    tracing::info!(
        "Database wipe complete: {} files removed from '{}'",
        removed,
        dir.display()
    );
    Ok(())
}

pub fn should_wipe_on_startup() -> bool {
    std::env::var("WZREAD_WIPE_DB")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false)
}

pub(crate) fn get_db_path() -> Result<PathBuf> {
    let app_data_dir = crate::paths::app_data_dir().context(
        "Could not determine a local data directory for WZREAD \
         (LOCALAPPDATA / HOME is not set). Set it and restart WZREAD.",
    )?;

    fs::create_dir_all(&app_data_dir).with_context(|| {
        format!(
            "Failed to create database directory '{}'. Check that you have \
             permission to create it, then restart WZREAD.",
            app_data_dir.display()
        )
    })?;

    Ok(app_data_dir.join("data.db"))
}