use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use zeroize::Zeroizing;

use crate::db::DbPool;

use super::crypto;

pub const SESSION_TTL: Duration = Duration::from_secs(24 * 3600);
const POOL_IDLE_TTL: Duration = Duration::from_secs(300);
const REAPER_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct AccountContext {
    pub account_id: i64,
    pub pool: DbPool,
}

struct SessionEntry {
    account_id: i64,
    device_id: Option<i64>,
    pool: DbPool,
    expires: Instant,
}

struct CachedPool {
    pool: DbPool,
    last_used: Instant,
}

static SESSIONS: Lazy<Mutex<HashMap<String, SessionEntry>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));
static POOLS: Lazy<Mutex<HashMap<i64, CachedPool>>> = Lazy::new(|| Mutex::new(HashMap::new()));
static SENSITIVE_KEYS: Lazy<Mutex<HashMap<i64, Zeroizing<[u8; 32]>>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));
static REAPER_STARTED: Lazy<Mutex<bool>> = Lazy::new(|| Mutex::new(false));

fn cached_pool(account_id: i64) -> Option<DbPool> {
    let mut pools = POOLS.lock().unwrap();
    pools.get_mut(&account_id).map(|entry| {
        entry.last_used = Instant::now();
        entry.pool.clone()
    })
}

pub fn account_pool(account_id: i64) -> Result<DbPool, String> {
    if let Some(pool) = cached_pool(account_id) {
        return Ok(pool);
    }
    let pool = crate::db::pool::init_account_pool(account_id)
        .map_err(|e| format!("Failed to open profile database: {}", e))?;
    if let Err(error) = crate::extension::builtin::ensure_installed(&pool) {
        tracing::warn!("Failed to provision built-in sources: {}", error);
    }
    let mut pools = POOLS.lock().unwrap();
    pools.insert(
        account_id,
        CachedPool {
            pool: pool.clone(),
            last_used: Instant::now(),
        },
    );
    Ok(pool)
}

pub fn remember_sensitive_key(account_id: i64, key: &[u8; 32]) {
    SENSITIVE_KEYS
        .lock()
        .unwrap()
        .insert(account_id, Zeroizing::new(*key));
}

pub fn sensitive_key(account_id: i64) -> Option<Zeroizing<[u8; 32]>> {
    SENSITIVE_KEYS.lock().unwrap().get(&account_id).cloned()
}

pub fn sensitive_key_copy(account_id: i64) -> Option<[u8; 32]> {
    SENSITIVE_KEYS
        .lock()
        .unwrap()
        .get(&account_id)
        .map(|key| **key)
}

fn forget_sensitive_key(account_id: i64) {
    SENSITIVE_KEYS.lock().unwrap().remove(&account_id);
}

pub fn create_session(account_id: i64, device_id: Option<i64>, pool: DbPool) -> String {
    let token = crypto::hex_encode(&crypto::random_bytes(24));
    let mut sessions = SESSIONS.lock().unwrap();
    sessions.retain(|_, entry| entry.expires > Instant::now());
    sessions.insert(
        token.clone(),
        SessionEntry {
            account_id,
            device_id,
            pool,
            expires: Instant::now() + SESSION_TTL,
        },
    );
    ensure_reaper();
    token
}

pub fn context_for_session(token: &str) -> Option<AccountContext> {
    if token.is_empty() {
        return None;
    }
    let sessions = SESSIONS.lock().unwrap();
    let entry = sessions.get(token)?;
    if entry.expires <= Instant::now() {
        return None;
    }
    let pool = cached_pool(entry.account_id).unwrap_or_else(|| entry.pool.clone());
    Some(AccountContext {
        account_id: entry.account_id,
        pool,
    })
}

pub fn session_identity(token: &str) -> Option<(i64, Option<i64>)> {
    let sessions = SESSIONS.lock().unwrap();
    let entry = sessions.get(token)?;
    if entry.expires <= Instant::now() {
        return None;
    }
    Some((entry.account_id, entry.device_id))
}

pub fn session_account_id(token: &str) -> Option<i64> {
    context_for_session(token).map(|ctx| ctx.account_id)
}

pub fn session_matches_connection(token: &str, device_id: Option<i64>) -> bool {
    match session_identity(token) {
        Some((_, session_device)) => session_device == device_id,
        None => false,
    }
}

pub fn remove_session(token: &str) -> Option<i64> {
    let removed = {
        let mut sessions = SESSIONS.lock().unwrap();
        sessions.remove(token)
    };
    if let Some(entry) = removed {
        let account_id = entry.account_id;
        crate::context::revoke_session_hook(token);
        release_account_if_unused(account_id);
        Some(account_id)
    } else {
        None
    }
}

fn release_account_if_unused(account_id: i64) {
    let in_use = SESSIONS
        .lock()
        .unwrap()
        .values()
        .any(|entry| entry.account_id == account_id);
    if in_use {
        return;
    }
    crate::context::account_unused_hook(Some(account_id));
    forget_sensitive_key(account_id);
    POOLS.lock().unwrap().remove(&account_id);
}

pub fn close_account_sessions(account_id: i64) {
    let tokens: Vec<String> = {
        let mut sessions = SESSIONS.lock().unwrap();
        let tokens = sessions
            .iter()
            .filter(|(_, entry)| entry.account_id == account_id)
            .map(|(token, _)| token.clone())
            .collect();
        for token in &tokens {
            sessions.remove(token);
        }
        tokens
    };
    for token in tokens {
        crate::context::revoke_session_hook(&token);
    }
    crate::context::account_unused_hook(Some(account_id));
    forget_sensitive_key(account_id);
    POOLS.lock().unwrap().remove(&account_id);
}

pub fn close_device_sessions(device_id: i64) {
    let (tokens, accounts): (Vec<String>, Vec<i64>) = {
        let mut sessions = SESSIONS.lock().unwrap();
        let tokens: Vec<String> = sessions
            .iter()
            .filter(|(_, entry)| entry.device_id == Some(device_id))
            .map(|(token, _)| token.clone())
            .collect();
        let mut accounts = Vec::new();
        for token in &tokens {
            if let Some(entry) = sessions.remove(token) {
                if !accounts.contains(&entry.account_id) {
                    accounts.push(entry.account_id);
                }
            }
        }
        (tokens, accounts)
    };
    for token in tokens {
        crate::context::revoke_session_hook(&token);
    }
    for account_id in accounts {
        release_account_if_unused(account_id);
    }
}

pub fn close_all_sessions() {
    let tokens: Vec<String> = {
        let mut sessions = SESSIONS.lock().unwrap();
        sessions.drain().map(|(token, _)| token).collect()
    };
    for token in tokens {
        crate::context::revoke_session_hook(&token);
    }
    crate::context::account_unused_hook(None);
    POOLS.lock().unwrap().clear();
    SENSITIVE_KEYS.lock().unwrap().clear();
}

fn expire_sessions() {
    let expired: Vec<String> = {
        let mut sessions = SESSIONS.lock().unwrap();
        let expired: Vec<String> = sessions
            .iter()
            .filter(|(_, entry)| entry.expires <= Instant::now())
            .map(|(token, _)| token.clone())
            .collect();
        for token in &expired {
            sessions.remove(token);
        }
        expired
    };
    for token in expired {
        crate::context::revoke_session_hook(&token);
    }
    let active: Vec<i64> = {
        let sessions = SESSIONS.lock().unwrap();
        sessions.values().map(|entry| entry.account_id).collect()
    };
    let orphaned: Vec<i64> = {
        let pools = POOLS.lock().unwrap();
        pools
            .keys()
            .copied()
            .filter(|id| !active.contains(id))
            .collect()
    };
    drop(active);
    for account_id in orphaned {
        release_account_if_unused(account_id);
    }
}

fn reap_idle_pools() {
    let active_accounts: Vec<i64> = SESSIONS
        .lock()
        .unwrap()
        .values()
        .map(|entry| entry.account_id)
        .collect();
    let mut pools = POOLS.lock().unwrap();
    let stale: Vec<i64> = pools
        .iter()
        .filter(|(account_id, entry)| {
            entry.last_used.elapsed() >= POOL_IDLE_TTL && !active_accounts.contains(account_id)
        })
        .map(|(account_id, _)| *account_id)
        .collect();
    for account_id in stale {
        pools.remove(&account_id);
    }
}

fn ensure_reaper() {
    let mut started = REAPER_STARTED.lock().unwrap();
    if *started {
        return;
    }
    *started = true;
    let _ = std::thread::Builder::new()
        .name("account-reaper".to_string())
        .spawn(move || loop {
            std::thread::sleep(REAPER_INTERVAL);
            expire_sessions();
            reap_idle_pools();
        });
}

pub fn pool_count() -> usize {
    POOLS.lock().unwrap().len()
}

pub fn session_for_account(account_id: i64) -> Option<String> {
    let now = Instant::now();
    let sessions = SESSIONS.lock().unwrap();
    sessions
        .iter()
        .find(|(_, entry)| entry.account_id == account_id && entry.expires > now)
        .map(|(token, _)| token.clone())
}

pub fn active_contexts() -> Vec<AccountContext> {
    let now = Instant::now();
    let sessions = SESSIONS.lock().unwrap();
    let mut seen = std::collections::HashSet::new();
    let mut contexts = Vec::new();
    for entry in sessions.values() {
        if entry.expires > now && seen.insert(entry.account_id) {
            contexts.push(AccountContext {
                account_id: entry.account_id,
                pool: entry.pool.clone(),
            });
        }
    }
    contexts
}