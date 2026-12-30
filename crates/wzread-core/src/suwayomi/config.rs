use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

use crate::paths;

pub const IMAGE_PROXY_PORT: u16 = 45671;
pub const IMAGE_PROXY_PORTS: [u16; 8] = [45671, 45672, 45673, 45674, 45675, 45676, 45677, 45678];

pub fn suwayomi_dir() -> Result<PathBuf> {
    let dir = paths::app_data_dir()
        .context("app data directory unavailable")?
        .join("suwayomi");
    fs::create_dir_all(&dir).ok();
    Ok(dir)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

pub fn load_or_create_credentials(root: &Path) -> Result<Credentials> {
    let path = root.join("credentials.json");
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(creds) = serde_json::from_str::<Credentials>(&raw) {
            if !creds.username.is_empty() && !creds.password.is_empty() {
                return Ok(creds);
            }
        }
    }

    let creds = Credentials {
        username: "wzread".to_string(),
        password: format!("wz-{}", uuid::Uuid::new_v4().simple()),
    };
    fs::write(&path, serde_json::to_string_pretty(&creds)?)
        .context("failed to persist sidecar credentials")?;
    Ok(creds)
}

pub fn write_server_conf(root: &Path, port: u16, creds: &Credentials) -> Result<PathBuf> {
    let conf = format!(
        "server {{\n  ip = \"127.0.0.1\"\n  port = {port}\n  authMode = \"BASIC_AUTH\"\n  authUsername = \"{user}\"\n  authPassword = \"{pass}\"\n  webUIEnabled = false\n  systemTrayEnabled = false\n  initialOpenInBrowserEnabled = false\n  kcefEnabled = false\n}}\n",
        port = port,
        user = creds.username,
        pass = creds.password,
    );

    let path = root.join("server.conf");
    fs::write(&path, conf).context("failed to write server.conf")?;
    Ok(path)
}

pub fn basic_auth_header(creds: &Credentials) -> String {
    use base64::Engine;
    let raw = format!("{}:{}", creds.username, creds.password);
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(raw)
    )
}
