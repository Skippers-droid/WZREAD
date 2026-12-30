use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::Sha256;
use zeroize::Zeroizing;

type HmacSha256 = Hmac<Sha256>;

pub const KDF_PBKDF2: &str = "pbkdf2-sha256";
pub const KDF_ARGON2: &str = "argon2id";

const PBKDF2_ITERATIONS: u32 = 120_000;
const ARGON2_MEMORY_KIB: u32 = 19_456;
const ARGON2_ITERATIONS: u32 = 2;
const ARGON2_PARALLELISM: u32 = 1;
const NONCE_LEN: usize = 12;
const SALT_LEN: usize = 16;

pub fn random_bytes(len: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; len];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes
}

pub fn random_key() -> [u8; 32] {
    let mut key = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut key);
    key
}

pub fn random_salt() -> Vec<u8> {
    random_bytes(SALT_LEN)
}

pub fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

pub fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut index = 0;
    while index < bytes.len() {
        let hi = (bytes[index] as char).to_digit(16)?;
        let lo = (bytes[index + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
        index += 2;
    }
    Some(out)
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Option<[u8; 32]> {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(key).ok()?;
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
        for index in 0..32 {
            t[index] ^= u[index];
        }
    }
    Some(t)
}

fn argon2id_sha256(password: &str, salt: &[u8]) -> Option<[u8; 32]> {
    let params = Params::new(
        ARGON2_MEMORY_KIB,
        ARGON2_ITERATIONS,
        ARGON2_PARALLELISM,
        Some(32),
    )
    .ok()?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(password.as_bytes(), salt, out.as_mut())
        .ok()?;
    Some(*out)
}

pub fn derive_password_key(kdf: &str, password: &str, salt: &[u8]) -> Option<[u8; 32]> {
    match kdf {
        KDF_ARGON2 => argon2id_sha256(password, salt),
        KDF_PBKDF2 => pbkdf2_sha256(password, salt, PBKDF2_ITERATIONS),
        _ => None,
    }
}

pub fn verifier(key: &[u8; 32]) -> Option<[u8; 32]> {
    hmac_sha256(key, b"wzread-account-verify")
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn verify_key(key: &[u8; 32], expected_hex: &str) -> bool {
    let Some(expected) = hex_decode(expected_hex) else {
        return false;
    };
    match verifier(key) {
        Some(actual) => constant_time_eq(&actual, &expected),
        None => false,
    }
}

pub fn encrypt_bytes(key: &[u8; 32], plaintext: &[u8]) -> Option<String> {
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    let nonce_bytes = random_bytes(NONCE_LEN);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher.encrypt(nonce, plaintext).ok()?;
    let mut blob = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    blob.extend_from_slice(&nonce_bytes);
    blob.extend_from_slice(&ciphertext);
    Some(hex_encode(&blob))
}

pub fn decrypt_bytes(key: &[u8; 32], blob_hex: &str) -> Option<Vec<u8>> {
    let blob = hex_decode(blob_hex)?;
    if blob.len() < NONCE_LEN + 16 {
        return None;
    }
    let (nonce_bytes, ciphertext) = blob.split_at(NONCE_LEN);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    let nonce = Nonce::from_slice(nonce_bytes);
    cipher.decrypt(nonce, ciphertext).ok()
}

pub fn wrap_key(wrapping_key: &[u8; 32], key: &[u8; 32]) -> Option<String> {
    encrypt_bytes(wrapping_key, key)
}

pub fn unwrap_key(wrapping_key: &[u8; 32], wrapped_hex: &str) -> Option<Zeroizing<[u8; 32]>> {
    let bytes = Zeroizing::new(decrypt_bytes(wrapping_key, wrapped_hex)?);
    if bytes.len() != 32 {
        return None;
    }
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(&bytes);
    Some(out)
}

fn legacy_keystream(key: &[u8; 32], nonce: &[u8], len: usize) -> Option<Vec<u8>> {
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

pub fn decrypt_legacy_blob(key: &[u8; 32], blob_hex: &str) -> Option<Vec<u8>> {
    let blob = hex_decode(blob_hex)?;
    if blob.len() < 16 + 32 {
        return None;
    }
    let (mac_data, tag) = blob.split_at(blob.len() - 32);
    let subkey = hmac_sha256(key, b"wzread-account-tag")?;
    let expected = hmac_sha256(&subkey, mac_data)?;
    if !constant_time_eq(&expected, tag) {
        return None;
    }
    let nonce = &mac_data[..16];
    let cipher = &mac_data[16..];
    let stream = legacy_keystream(key, nonce, cipher.len())?;
    Some(
        cipher
            .iter()
            .zip(stream.iter())
            .map(|(byte, key_byte)| byte ^ key_byte)
            .collect(),
    )
}