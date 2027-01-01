use clap::Parser;

use wzread_core::server::config::ServerConfig;

#[actix_web::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let config = ServerConfig::parse();
    if let Err(error) = wzread_core::server::run(config) {
        eprintln!("wzread-server failed to start: {}", error);
        std::process::exit(1);
    }

    let _ = tokio::signal::ctrl_c().await;
    wzread_core::server::shutdown();
}
