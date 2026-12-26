use crate::db::DbPool;
use reqwest::{Client, Response};
use std::sync::{Arc, OnceLock};

static HTTP_CLIENT: OnceLock<Arc<Client>> = OnceLock::new();

fn build_client() -> Client {
    Client::builder()
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36"
        )
        .build()
        .unwrap_or_else(|_| Client::new())
}

pub fn get_client(_pool: &DbPool) -> Arc<Client> {
    HTTP_CLIENT.get_or_init(|| Arc::new(build_client())).clone()
}

pub async fn get(url: &str, pool: &DbPool) -> Result<Response, reqwest::Error> {
    let client = get_client(pool);
    client.get(url).send().await
}
