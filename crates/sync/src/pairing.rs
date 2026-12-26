use anyhow::{anyhow, Result};
use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use x25519_dalek::{EphemeralSecret, PublicKey};

use crate::framing;
use crate::sessions::next_session_id;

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
    pub fn new_host() -> Result<(Self, String)> {
        let code = generate_code();
        let s = Self::new(PairingRole::Host, code.clone())?;
        Ok((s, code))
    }

    pub fn new_joiner(code: String) -> Result<Self> {
        Self::new(PairingRole::Joiner, code)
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

fn generate_code() -> String {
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

pub async fn run_pairing_host(addr: std::net::SocketAddr) -> Result<(u64, String), anyhow::Error> {
    let (mut session, code) = PairingSession::new_host()?;
    let my_share = session.my_share_bytes();

    let mut stream = TcpStream::connect(addr).await?;
    let framed = framing::frame(&PairMsg::Share { share: my_share })?;
    stream.write_all(&framed).await?;
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).await?;
    let peer: PairMsg =
        serde_json::from_slice(&body).map_err(|e| anyhow::anyhow!("invalid peer msg: {}", e))?;
    let peer_share = match peer {
        PairMsg::Share { share } => share,
    };

    let _shared_key = session.complete(&peer_share)?;
    let sid = next_session_id();
    Ok((sid, code))
}

pub async fn run_pairing_joiner(
    addr: std::net::SocketAddr,
    code: &str,
) -> Result<(u64, Vec<u8>), anyhow::Error> {
    let mut session = PairingSession::new_joiner(code.to_string())?;
    let my_share = session.my_share_bytes();

    let mut stream = TcpStream::connect(addr).await?;
    let framed = framing::frame(&PairMsg::Share { share: my_share })?;
    stream.write_all(&framed).await?;
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).await?;
    let peer: PairMsg =
        serde_json::from_slice(&body).map_err(|e| anyhow::anyhow!("invalid peer msg: {}", e))?;
    let peer_share = match peer {
        PairMsg::Share { share } => share,
    };

    let _shared_key = session.complete(&peer_share)?;
    let sid = next_session_id();
    Ok((sid, session.shared_key().unwrap().to_vec()))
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
