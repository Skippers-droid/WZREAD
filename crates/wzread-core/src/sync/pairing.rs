use anyhow::{anyhow, Result};
use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use x25519_dalek::{EphemeralSecret, PublicKey};

use super::framing;

type HmacSha256 = Hmac<Sha256>;

const PAIRING_TTL_SECS: u64 = 120;
const CODE_LEN: usize = 6;

pub struct PairingSession {
    _role: PairingRole,
    code: String,
    created_at: u64,
    attempts: u32,
    secret: Option<EphemeralSecret>,
    my_public: PublicKey,
    shared_key: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy)]
pub enum PairingRole {
    Host,
    Joiner,
}

impl PairingSession {
    pub fn new_joiner(code: String) -> Result<Self> {
        Self::new(PairingRole::Joiner, code)
    }

    pub fn from_code(code: String) -> Result<Self> {
        Self::new(PairingRole::Host, code)
    }

    fn new(role: PairingRole, code: String) -> Result<Self> {
        if code.len() != CODE_LEN || !code.chars().all(|c| c.is_ascii_digit()) {
            return Err(anyhow!("pairing code must be {} digits", CODE_LEN));
        }
        let secret = Some(EphemeralSecret::random());
        let my_public = PublicKey::from(secret.as_ref().unwrap());
        Ok(Self {
            _role: role,
            code,
            created_at: now_secs(),
            attempts: 0,
            secret,
            my_public,
            shared_key: None,
        })
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn expired(&self) -> bool {
        now_secs() - self.created_at > PAIRING_TTL_SECS
    }

    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    pub fn max_attempts_exceeded(&self) -> bool {
        self.attempts >= 3
    }

    pub fn my_share_bytes(&self) -> Vec<u8> {
        self.my_public.to_bytes().to_vec()
    }

    pub fn complete(&mut self, peer_share: &[u8]) -> Result<Vec<u8>> {
        if self.expired() {
            return Err(anyhow!("pairing code expired"));
        }
        self.attempts += 1;
        if self.attempts > 3 {
            return Err(anyhow!("too many pairing attempts"));
        }

        let peer_array: [u8; 32] = peer_share
            .try_into()
            .map_err(|_| anyhow!("peer share must be 32 bytes"))?;
        let peer_public = PublicKey::from(peer_array);
        let secret = self
            .secret
            .take()
            .ok_or_else(|| anyhow!("session already completed"))?;
        let shared_secret = secret.diffie_hellman(&peer_public);

        let key = derive_shared_key(
            &self.code,
            &self.my_public,
            peer_share,
            shared_secret.as_bytes(),
        );
        self.shared_key = Some(key.clone());
        Ok(key)
    }

    pub fn shared_key(&self) -> Option<&[u8]> {
        self.shared_key.as_deref()
    }
}

pub fn generate_code() -> String {
    let mut out = String::with_capacity(CODE_LEN);
    for _ in 0..CODE_LEN {
        out.push(char::from_digit(rand::random::<u32>() % 10, 10).unwrap_or('0'));
    }
    out
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn derive_shared_key(code: &str, my_pub: &PublicKey, peer_bytes: &[u8], dh: &[u8]) -> Vec<u8> {
    let mut h = Sha256::new();
    h.update(b"WZRead-PAKE-v1");
    h.update(code.as_bytes());
    h.update(my_pub.as_bytes());
    h.update(peer_bytes);
    h.update(dh);
    h.finalize().to_vec()
}

pub fn mac(key: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC key length");
    mac.update(msg);
    mac.finalize().into_bytes().to_vec()
}

pub fn verify_mac(key: &[u8], _msg: &[u8], tag: &[u8]) -> bool {
    let mac = HmacSha256::new_from_slice(key).expect("HMAC key length");
    mac.verify_slice(tag).is_ok()
}

#[derive(serde::Serialize, serde::Deserialize)]
pub enum PairMsg {
    Share { share: Vec<u8> },
}

#[derive(serde::Serialize, serde::Deserialize)]
pub enum SyncMsg {
    Payload { encrypted: String },
    Close,
    Ping,
}

pub async fn exchange_shares_host<S>(stream: &mut S, code: &str) -> Result<Vec<u8>, anyhow::Error>
where
    S: AsyncReadExt + AsyncWriteExt + Unpin,
{
    let mut session = PairingSession::from_code(code.to_string())?;
    let joiner: PairMsg = framing::recv_json(stream).await?;
    let joiner_share = match joiner {
        PairMsg::Share { share } => share,
    };

    framing::send_json(stream, &PairMsg::Share {
        share: session.my_share_bytes(),
    })
    .await?;

    let key = session.complete(&joiner_share)?;
    Ok(key)
}

pub async fn exchange_shares_joiner<S>(
    stream: &mut S,
    code: &str,
) -> Result<Vec<u8>, anyhow::Error>
where
    S: AsyncReadExt + AsyncWriteExt + Unpin,
{
    let mut session = PairingSession::new_joiner(code.to_string())?;
    framing::send_json(stream, &PairMsg::Share {
        share: session.my_share_bytes(),
    })
    .await?;

    let peer: PairMsg = framing::recv_json(stream).await?;
    let peer_share = match peer {
        PairMsg::Share { share } => share,
    };

    let key = session.complete(&peer_share)?;
    Ok(key)
}

pub async fn read_sync_payload<S>(stream: &mut S) -> Result<SyncMsg, anyhow::Error>
where
    S: AsyncReadExt + Unpin,
{
    framing::recv_json(stream).await
}

pub async fn write_sync_payload<S>(stream: &mut S, msg: &SyncMsg) -> Result<(), anyhow::Error>
where
    S: AsyncWriteExt + Unpin,
{
    framing::send_json(stream, msg).await
}

pub fn encrypt_payload(key: &[u8], payload: &serde_json::Value) -> Result<String, anyhow::Error> {
    use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
    use getrandom;
    let cipher =
        Aes256Gcm::new_from_slice(key).map_err(|e| anyhow::anyhow!("invalid key: {}", e))?;
    let mut nonce_bytes = [0u8; 12];
    getrandom::getrandom(&mut nonce_bytes)?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let plaintext = serde_json::to_vec(payload)?;
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_slice())
        .map_err(|e| anyhow::anyhow!("encrypt failed: {}", e))?;
    let mut out = Vec::with_capacity(12 + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(base64::engine::general_purpose::STANDARD.encode(&out))
}

pub fn decrypt_payload(key: &[u8], payload: &str) -> Result<serde_json::Value, anyhow::Error> {
    use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
    let cipher =
        Aes256Gcm::new_from_slice(key).map_err(|e| anyhow::anyhow!("invalid key: {}", e))?;
    let data = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|e| anyhow::anyhow!("invalid base64: {}", e))?;
    if data.len() < 12 {
        return Err(anyhow::anyhow!("payload too short"));
    }
    let (nonce_bytes, ciphertext) = data.split_at(12);
    let nonce = Nonce::from_slice(nonce_bytes);
    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|e| anyhow::anyhow!("decrypt failed: {}", e))?;
    serde_json::from_slice(&plaintext).map_err(|e| anyhow::anyhow!("invalid json: {}", e))
}
