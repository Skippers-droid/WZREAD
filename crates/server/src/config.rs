use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Parser;

#[derive(Clone, Debug, Parser)]
#[command(name = "wzread-server", version, about = "WZRead server without a screen")]
pub struct ServerConfig {
    #[arg(long, env = "WZREAD_DATA")]
    pub data: Option<PathBuf>,
    #[arg(long, env = "WZREAD_BIND", default_value = "127.0.0.1:8787")]
    pub bind: SocketAddr,
    #[arg(long, env = "WZREAD_ADMIN_TOKEN")]
    pub admin_token: Option<String>,
    #[arg(long, env = "WZREAD_ALLOWED_HOSTS", default_value = "localhost")]
    pub allowed_hosts: String,
}

impl ServerConfig {
    pub fn allowed_host_list(&self) -> Vec<String> {
        self.allowed_hosts
            .split(',')
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty())
            .collect()
    }
}
