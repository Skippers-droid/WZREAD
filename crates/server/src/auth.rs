use rand::RngCore;
use sha2::{Digest, Sha256};
use std::net::IpAddr;
use std::sync::OnceLock;

static ALLOWED_HOSTS: OnceLock<Vec<String>> = OnceLock::new();

pub fn set_allowed_hosts(hosts: Vec<String>) {
    let normalized = hosts
        .into_iter()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>();
    let _ = ALLOWED_HOSTS.set(normalized);
}

fn host_entry_matches(entry: &str, host: &str, hostname: &str) -> bool {
    let entry = entry
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(entry);
    let entry = entry.split('/').next().unwrap_or(entry);
    if let Some(suffix) = entry.strip_prefix("*.") {
        return hostname == suffix || hostname.ends_with(&format!(".{}", suffix));
    }
    if entry == host || entry == hostname {
        return true;
    }
    entry
        .split(':')
        .next()
        .map(|entry_host| entry_host == hostname)
        .unwrap_or(false)
}

pub fn host_explicitly_allowed(host: Option<&str>) -> bool {
    let Some(host) = host else {
        return false;
    };
    let Some(list) = ALLOWED_HOSTS.get() else {
        return false;
    };
    let host = host.trim().to_ascii_lowercase();
    let hostname = hostname_of(&host);
    list.iter()
        .any(|entry| host_entry_matches(entry, &host, &hostname))
}

fn hostname_of(host: &str) -> String {
    if host.starts_with('[') {
        host.trim_start_matches('[')
            .split(']')
            .next()
            .unwrap_or_default()
            .to_string()
    } else {
        host.split(':').next().unwrap_or_default().to_string()
    }
}

pub fn new_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect()
}

pub fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().map(|v4| v4.is_loopback()).unwrap_or(false)
        }
    }
}

pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback() || v4.is_private() || v4.is_link_local()
        }
        IpAddr::V6(v6) => {
            let mapped = v6.to_ipv4_mapped();
            if let Some(v4) = mapped {
                return is_private_ip(IpAddr::V4(v4));
            }
            v6.is_loopback()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

pub fn private_peer(peer: Option<std::net::SocketAddr>) -> bool {
    match peer {
        Some(addr) => is_private_ip(addr.ip()),
        None => false,
    }
}

pub fn primary_lan_ip() -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    socket.local_addr().ok().map(|addr| addr.ip())
}

pub fn host_is_local(host: Option<&str>) -> bool {
    if host_explicitly_allowed(host) {
        return true;
    }
    let Some(host) = host else {
        return false;
    };
    let host = host.trim().to_ascii_lowercase();
    let hostname = if host.starts_with('[') {
        host.trim_start_matches('[')
            .split(']')
            .next()
            .unwrap_or_default()
            .to_string()
    } else {
        host.split(':').next().unwrap_or_default().to_string()
    };
    if hostname == "localhost" || hostname == "tauri.localhost" {
        return true;
    }
    match hostname.parse::<IpAddr>() {
        Ok(ip) => is_loopback_ip(ip) || is_private_ip(ip),
        Err(_) => false,
    }
}

pub fn origin_is_local(origin: Option<&str>) -> bool {
    let Some(origin) = origin else {
        return false;
    };
    let origin = origin.trim().to_ascii_lowercase();
    if matches!(
        origin.as_str(),
        "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
    ) {
        return true;
    }
    let Some((scheme, rest)) = origin.split_once("://") else {
        return false;
    };
    if scheme != "http" && scheme != "https" {
        return false;
    }
    let host = rest.split('/').next().unwrap_or_default();
    host_is_local(Some(host))
}

pub fn origin_allowed(origin: Option<&str>) -> bool {
    match origin {
        None => true,
        Some(origin) => origin_is_local(Some(origin)),
    }
}

pub fn host_allowed(host: Option<&str>) -> bool {
    host_is_local(host)
}

pub fn token_device_id(token: &str) -> Option<i64> {
    let pool = wzread_core::accounts::system::pool().ok()?;
    let conn = wzread_core::db::DbConn::get(&pool).ok()?;
    let hash = sha256_hex(token);
    conn.conn()
        .query_row(
            "SELECT id FROM web_devices WHERE token_hash = ?1 AND revoked = 0",
            [hash],
            |row| row.get(0),
        )
        .ok()
}