use anyhow::{anyhow, Result};
use bytes::BufMut;
use serde::{de::DeserializeOwned, Serialize};

pub const FRAME_VERSION: u32 = 1;
pub const HEADER_LEN: usize = 8;

pub fn frame<T: Serialize>(msg: &T) -> Result<Vec<u8>> {
    let json = serde_json::to_vec(msg)?;
    let mut buf = Vec::with_capacity(HEADER_LEN + json.len());
    buf.put_u32((json.len() as u32) + 4);
    buf.put_u32(FRAME_VERSION);
    buf.extend_from_slice(&json);
    Ok(buf)
}

pub fn unframe<T: DeserializeOwned>(data: &[u8]) -> Result<T> {
    if data.len() < HEADER_LEN {
        return Err(anyhow!("frame too short"));
    }
    let version = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    if version != FRAME_VERSION {
        return Err(anyhow!(
            "protocol version mismatch: local {}, remote {}",
            FRAME_VERSION,
            version
        ));
    }
    let json = &data[HEADER_LEN..];
    serde_json::from_slice(json).map_err(|e| anyhow!("invalid JSON: {}", e))
}

pub fn split_frames(buf: &[u8]) -> (Vec<Vec<u8>>, Vec<u8>) {
    let mut frames = Vec::new();
    let mut remaining = buf.to_vec();
    while remaining.len() >= HEADER_LEN {
        let len =
            u32::from_be_bytes([remaining[0], remaining[1], remaining[2], remaining[3]]) as usize;
        if len < 4 {
            break;
        }
        if remaining.len() < HEADER_LEN + len - 4 {
            break;
        }
        let frame = remaining[HEADER_LEN..HEADER_LEN + len - 4].to_vec();
        frames.push(frame);
        remaining = remaining[HEADER_LEN + len - 4..].to_vec();
    }
    (frames, remaining)
}