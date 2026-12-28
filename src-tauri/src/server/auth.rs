use rand::RngCore;

pub fn new_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

pub fn origin_allowed(origin: Option<&str>) -> bool {
    let Some(origin) = origin else {
        return true;
    };
    let origin = origin.trim().to_ascii_lowercase();
    matches!(
        origin.as_str(),
        "http://localhost:1420"
            | "http://127.0.0.1:1420"
            | "tauri://localhost"
            | "https://tauri.localhost"
    )
}

pub fn host_allowed(host: Option<&str>) -> bool {
    match host {
        Some(host) => host
            .trim()
            .to_ascii_lowercase()
            .starts_with("127.0.0.1:"),
        None => false,
    }
}
