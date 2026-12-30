pub mod change;
pub mod db;
pub mod device;
pub mod exchange;
pub mod framing;
pub mod hlc;
pub mod merge;
pub mod pairing;
pub mod sessions;
pub mod tracker;

pub use change::{
    change_id, deletion, tombstone, upsert, ChangeOp, ChangeRecord, DeletionTombstone,
};
pub use device::{device_id, generate_device_id, nonce_suffix, set_device_id};
pub use exchange::{
    apply_sync_payload, build_sync_payload, host_exchange, joiner_session,
};
pub use framing::{recv_json, send_json, MAX_SYNC_PAYLOAD_BYTES};
pub use hlc::{is_newer, next_changed_at};
pub use merge::{merge_changes, MergeResult, RecordKey, SyncState};
pub use pairing::{
    exchange_shares_host, exchange_shares_joiner, generate_code, mac, read_sync_payload,
    verify_mac, write_sync_payload, PairMsg, PairingRole, PairingSession, SyncMsg,
};
pub use sessions::{
    accept_loop, get_session, next_session_id, register_session, remove_session,
    start_mdns_advertiser, HostState, JsonService, SyncSession, SyncSessionState,
};

pub const PROTOCOL_VERSION: u32 = 1;
pub const DNS_SD_SERVICE: &str = "_wzread-sync._tcp.local.";
pub const MAX_PAIRING_ATTEMPTS: u32 = 3;
pub const PAIRING_TTL_SECS: u64 = 120;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("pairing code expired")]
    PairingExpired,
    #[error("too many pairing attempts")]
    PairingAttemptsExceeded,
    #[error("invalid pairing code")]
    InvalidPairingCode,
    #[error("protocol mismatch: local {local}, remote {remote}")]
    ProtocolMismatch { local: u32, remote: u32 },
    #[error("transport error: {0}")]
    Transport(String),
    #[error("encryption error: {0}")]
    Encryption(String),
    #[error("merge error: {0}")]
    Merge(String),
}
