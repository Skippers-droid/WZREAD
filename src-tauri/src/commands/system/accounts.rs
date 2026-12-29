use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use hmac::{Hmac, Mac};
use once_cell::sync::Lazy;
use rand::RngCore;
use serde_json::{json, Value};
use sha2::Sha256;

use crate::db::{DbConn, DbPool};

type HmacSha256 = Hmac<Sha256>;

const KDF_ITERATIONS: u32 = 120_000;
const SESSION_TTL: Duration = Duration::from_secs(24 * 3600);

struct AccountSession {
    account_id: i64,
    expires: Instant,
}

static SESSIONS: Lazy<Mutex<HashMap<String, AccountSession>>> = Lazy::new(|| Mutex::new(HashMap::new()));
static ROOT_POOL: OnceLock<DbPool> = OnceLock::new();

pub fn set_root_pool(pool: DbPool) {
    let _ = ROOT_POOL.set(pool);
}

fn root_pool() -> Result<&'static DbPool, String> {
    ROOT_POOL
        .get()
        .ok_or_else(|| "Accounts store is unavailable".to_string())
}

fn active_pointer_path() -> Option<PathBuf> {
    crate::paths::app_data_dir().map(|dir| dir.join("active_account.txt"))
}

pub fn read_active_account_id() -> Option<i64> {
    let path = active_pointer_path()?;
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| text.trim().parse::<i64>().ok())
}

fn write_active_account_id(id: i64) {
    if let Some(path) = active_pointer_path() {
        let _ = std::fs::write(path, id.to_string());
    }
}

fn clear_active_account_id() {
    if let Some(path) = active_pointer_path() {
        let _ = std::fs::remove_file(path);
    }
}

fn activate_account_database(id: i64) {
    write_active_account_id(id);
    if let Err(err) = crate::db::switch_account_pool(id) {
        tracing::warn!("Failed to switch account database: {:#}", err);
    }
}

pub fn ensure_tables() -> Result<(), String> {
    let pool = root_pool()?;
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    conn.conn()
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS accounts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                avatar TEXT NOT NULL DEFAULT '',
                salt TEXT NOT NULL,
                verifier TEXT NOT NULL,
                encrypted_profile TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );",
        )
        .map_err(|e| e.to_string())
}

fn random_bytes(len: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; len];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
        i += 2;
    }
    Some(out)
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Option<[u8; 32]> {
    let mut mac = HmacSha256::new_from_slice(key).ok()?;
    mac.update(data);
    let out = mac.finalize().into_bytes();
    let mut result = [0u8; 32];
    result.copy_from_slice(&out);
    Some(result)
}

fn pbkdf2_sha256(password: &str, salt: &[u8], iterations: u32) -> Option<[u8; 32]> {
    let mut block = Vec::with_capacity(salt.len() + 4);
    block.extend_from_slice(salt);
    block.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha256(password.as_bytes(), &block)?;
    let mut t = u;
    for _ in 1..iterations {
        u = hmac_sha256(password.as_bytes(), &u)?;
        for i in 0..32 {
            t[i] ^= u[i];
        }
    }
    Some(t)
}

fn keystream(key: &[u8; 32], nonce: &[u8], len: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(len);
    let mut counter: u64 = 0;
    while out.len() < len {
        let mut block = Vec::with_capacity(nonce.len() + 8);
        block.extend_from_slice(nonce);
        block.extend_from_slice(&counter.to_be_bytes());
        let chunk = hmac_sha256(key, &block)?;
        out.extend_from_slice(&chunk);
        counter += 1;
    }
    out.truncate(len);
    Some(out)
}

fn encrypt_with_key(key: &[u8; 32], plaintext: &[u8]) -> Option<String> {
    let nonce = random_bytes(16);
    let stream = keystream(key, &nonce, plaintext.len())?;
    let cipher: Vec<u8> = plaintext
        .iter()
        .zip(stream.iter())
        .map(|(byte, key_byte)| byte ^ key_byte)
        .collect();
    let mut mac_data = Vec::with_capacity(nonce.len() + cipher.len());
    mac_data.extend_from_slice(&nonce);
    mac_data.extend_from_slice(&cipher);
    let tag = hmac_sha256(&derive_subkey(key, b"wzread-account-tag")?, &mac_data)?;
    let mut blob = Vec::with_capacity(nonce.len() + cipher.len() + 32);
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&cipher);
    blob.extend_from_slice(&tag);
    Some(hex_encode(&blob))
}

fn decrypt_with_key(key: &[u8; 32], blob_hex: &str) -> Option<Vec<u8>> {
    let blob = hex_decode(blob_hex)?;
    if blob.len() < 16 + 32 {
        return None;
    }
    let (mac_data, tag) = blob.split_at(blob.len() - 32);
    let expected = hmac_sha256(&derive_subkey(key, b"wzread-account-tag")?, mac_data)?;
    if !constant_time_eq(&expected, tag) {
        return None;
    }
    let nonce = &mac_data[..16];
    let cipher = &mac_data[16..];
    let stream = keystream(key, nonce, cipher.len())?;
    Some(
        cipher
            .iter()
            .zip(stream.iter())
            .map(|(byte, key_byte)| byte ^ key_byte)
            .collect(),
    )
}

fn derive_subkey(key: &[u8; 32], label: &[u8]) -> Option<[u8; 32]> {
    hmac_sha256(key, label)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn accounts_set_avatar(_pool: &DbPool, id: i64, source_path: &str) -> Result<Value, String> {
    ensure_tables()?;
    let source = std::path::Path::new(source_path);
    if !source.is_file() {
        return Err("Selected file does not exist".to_string());
    }
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
        return Err("Unsupported image type. Use PNG, JPG, WEBP or GIF".to_string());
    }
    let meta = std::fs::metadata(source).map_err(|e| e.to_string())?;
    if meta.len() > 5 * 1024 * 1024 {
        return Err("Image is larger than 5 MB".to_string());
    }
    let dir = crate::paths::app_data_dir().ok_or("Storage directory unavailable")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let conn = DbConn::get(root_pool()?).map_err(|e| e.to_string())?;
    let exists: i64 = conn
        .conn()
        .query_row("SELECT COUNT(*) FROM accounts WHERE id = ?1", [id], |row| row.get(0))
        .map_err(|e| e.to_string())?;
    if exists == 0 {
        return Err("Profile not found".to_string());
    }
    let preferred = format!("profile.{}", ext);
    let in_use: i64 = conn
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM accounts WHERE id != ?1 AND avatar = ?2",
            rusqlite::params![id, preferred],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let filename = if in_use > 0 {
        format!("profile-{}.{}", id, ext)
    } else {
        preferred
    };
    std::fs::copy(source, dir.join(&filename)).map_err(|e| e.to_string())?;
    conn.conn()
        .execute(
            "UPDATE accounts SET avatar = ?1 WHERE id = ?2",
            rusqlite::params![filename, id],
        )
        .map_err(|e| e.to_string())?;
    Ok(json!({ "avatar": filename }))
}

pub fn accounts_list(_pool: &DbPool) -> Result<Value, String> {
    ensure_tables()?;
    let conn = DbConn::get(root_pool()?).map_err(|e| e.to_string())?;
    let mut stmt = conn
        .conn()
        .prepare("SELECT id, name, avatar, created_at FROM accounts ORDER BY id ASC")
        .map_err(|e| e.to_string())?;
    let accounts: Vec<Value> = stmt
        .query_map([], |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "name": row.get::<_, String>(1)?,
                "avatar": row.get::<_, String>(2)?,
                "created_at": row.get::<_, String>(3)?,
            }))
        })
        .map_err(|e| e.to_string())?
        .filter_map(|row| row.ok())
        .collect();
    Ok(Value::Array(accounts))
}

pub fn accounts_create(_pool: &DbPool, name: &str, password: &str, avatar: &str) -> Result<Value, String> {
    ensure_tables()?;
    let name = name.trim();
    if name.is_empty() || name.len() > 40 {
        return Err("Profile name must be 1-40 characters".to_string());
    }
    if password.len() < 4 {
        return Err("Password must be at least 4 characters".to_string());
    }
    let salt = random_bytes(16);
    let key = pbkdf2_sha256(password, &salt, KDF_ITERATIONS)
        .ok_or_else(|| "Failed to derive key".to_string())?;
    let verifier = hmac_sha256(&key, b"wzread-account-verify")
        .ok_or_else(|| "Failed to derive verifier".to_string())?;
    let initial_profile = json!({ "name": name, "avatar": avatar }).to_string();
    let encrypted = encrypt_with_key(&key, initial_profile.as_bytes())
        .ok_or_else(|| "Failed to encrypt profile".to_string())?;
    let conn = DbConn::get(root_pool()?).map_err(|e| e.to_string())?;
    conn.conn()
        .execute(
            "INSERT INTO accounts (name, avatar, salt, verifier, encrypted_profile, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                name,
                avatar,
                hex_encode(&salt),
                hex_encode(&verifier),
                encrypted,
                chrono::Utc::now().to_rfc3339()
            ],
        )
        .map_err(|e| e.to_string())?;
    let id = conn.conn().last_insert_rowid();
    drop(conn);
    let session = create_session(id);
    activate_account_database(id);
    Ok(json!({
        "id": id,
        "name": name,
        "avatar": avatar,
        "session": session,
    }))
}

pub fn accounts_unlock(_pool: &DbPool, id: i64, password: &str) -> Result<Value, String> {
    ensure_tables()?;
    let conn = DbConn::get(root_pool()?).map_err(|e| e.to_string())?;
    let row: Result<(String, String, String, String), rusqlite::Error> = conn
        .conn()
        .query_row(
            "SELECT name, avatar, salt, verifier FROM accounts WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        );
    let (name, avatar, salt_hex, verifier_hex) = row.map_err(|_| "Profile not found".to_string())?;
    let salt = hex_decode(&salt_hex).ok_or_else(|| "Corrupt salt".to_string())?;
    let expected = hex_decode(&verifier_hex).ok_or_else(|| "Corrupt verifier".to_string())?;
    let key = pbkdf2_sha256(password, &salt, KDF_ITERATIONS)
        .ok_or_else(|| "Failed to derive key".to_string())?;
    let actual = hmac_sha256(&key, b"wzread-account-verify")
        .ok_or_else(|| "Failed to derive verifier".to_string())?;
    if !constant_time_eq(&actual, &expected) {
        return Err("Wrong password".to_string());
    }
    drop(conn);
    let session = create_session(id);
    activate_account_database(id);
    Ok(json!({
        "id": id,
        "name": name,
        "avatar": avatar,
        "session": session,
    }))
}

fn create_session(account_id: i64) -> String {
    let token = hex_encode(&random_bytes(24));
    let mut sessions = SESSIONS.lock().unwrap();
    sessions.retain(|_, s| s.expires > Instant::now());
    sessions.insert(
        token.clone(),
        AccountSession {
            account_id,
            expires: Instant::now() + SESSION_TTL,
        },
    );
    token
}

fn session_account(session: &str) -> Option<i64> {
    let sessions = SESSIONS.lock().unwrap();
    sessions
        .get(session)
        .filter(|s| s.expires > Instant::now())
        .map(|s| s.account_id)
}

pub fn session_account_id(session: &str) -> Option<i64> {
    session_account(session)
}

pub fn accounts_lock(session: &str) -> Result<Value, String> {
    SESSIONS.lock().unwrap().remove(session);
    Ok(json!({ "success": true }))
}

pub fn accounts_logout() -> Result<Value, String> {
    clear_active_account_id();
    if let Err(err) = crate::db::switch_account_pool(0) {
        tracing::warn!("Failed to switch to guest database: {:#}", err);
    }
    Ok(json!({ "success": true }))
}

fn account_key(_pool: &DbPool, id: i64, password: &str) -> Result<[u8; 32], String> {
    let conn = DbConn::get(root_pool()?).map_err(|e| e.to_string())?;
    let salt_hex: String = conn
        .conn()
        .query_row("SELECT salt FROM accounts WHERE id = ?1", [id], |row| row.get(0))
        .map_err(|_| "Profile not found".to_string())?;
    let salt = hex_decode(&salt_hex).ok_or_else(|| "Corrupt salt".to_string())?;
    pbkdf2_sha256(password, &salt, KDF_ITERATIONS).ok_or_else(|| "Failed to derive key".to_string())
}

pub fn accounts_set_profile(
    pool: &DbPool,
    session: &str,
    password: &str,
    profile: &str,
) -> Result<Value, String> {
    let id = session_account(session).ok_or_else(|| "Not signed in".to_string())?;
    if password.len() < 4 {
        return Err("Password is required to encrypt profile data".to_string());
    }
    let key = account_key(pool, id, password)?;
    let encrypted = encrypt_with_key(&key, profile.as_bytes())
        .ok_or_else(|| "Failed to encrypt profile".to_string())?;
    let conn = DbConn::get(root_pool()?).map_err(|e| e.to_string())?;
    conn.conn()
        .execute(
            "UPDATE accounts SET encrypted_profile = ?1 WHERE id = ?2",
            rusqlite::params![encrypted, id],
        )
        .map_err(|e| e.to_string())?;
    Ok(json!({ "success": true }))
}

pub fn accounts_get_profile(
    pool: &DbPool,
    session: &str,
    password: &str,
) -> Result<Value, String> {
    let id = session_account(session).ok_or_else(|| "Not signed in".to_string())?;
    let key = account_key(pool, id, password)?;
    let conn = DbConn::get(root_pool()?).map_err(|e| e.to_string())?;
    let encrypted: String = conn
        .conn()
        .query_row(
            "SELECT encrypted_profile FROM accounts WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .map_err(|_| "Profile not found".to_string())?;
    if encrypted.is_empty() {
        return Ok(Value::Null);
    }
    let plain = decrypt_with_key(&key, &encrypted).ok_or_else(|| "Wrong password".to_string())?;
    Ok(Value::String(String::from_utf8_lossy(&plain).to_string()))
}

pub fn accounts_delete(pool: &DbPool, session: &str, password: &str) -> Result<Value, String> {
    let id = session_account(session).ok_or_else(|| "Not signed in".to_string())?;
    let _ = account_key(pool, id, password)?;
    let conn = DbConn::get(root_pool()?).map_err(|e| e.to_string())?;
    let salt_hex: String = conn
        .conn()
        .query_row("SELECT salt FROM accounts WHERE id = ?1", [id], |row| row.get(0))
        .map_err(|_| "Profile not found".to_string())?;
    let salt = hex_decode(&salt_hex).ok_or_else(|| "Corrupt salt".to_string())?;
    let expected_hex: String = conn
        .conn()
        .query_row("SELECT verifier FROM accounts WHERE id = ?1", [id], |row| row.get(0))
        .map_err(|_| "Profile not found".to_string())?;
    let expected = hex_decode(&expected_hex).ok_or_else(|| "Corrupt verifier".to_string())?;
    let key = pbkdf2_sha256(password, &salt, KDF_ITERATIONS)
        .ok_or_else(|| "Failed to derive key".to_string())?;
    let actual = hmac_sha256(&key, b"wzread-account-verify")
        .ok_or_else(|| "Failed to derive verifier".to_string())?;
    if !constant_time_eq(&actual, &expected) {
        return Err("Wrong password".to_string());
    }
    conn.conn()
        .execute("DELETE FROM accounts WHERE id = ?1", [id])
        .map_err(|e| e.to_string())?;
    if read_active_account_id() == Some(id) {
        let _ = accounts_logout();
    }
    SESSIONS.lock().unwrap().retain(|_, s| s.account_id != id);
    Ok(json!({ "success": true }))
}