use crate::compat::host::{HttpRequest, HttpResponse, HttpTransport, ReqwestHost};
use crate::http::proxy::{extension_fetch, FetchOpts};
use anyhow::{Context, Result};
use base64::Engine;
use std::collections::HashMap;

pub struct WzreadHttpTransport {
    extension_id: String,
}

impl WzreadHttpTransport {
    pub fn new(extension_id: impl Into<String>) -> Self {
        Self {
            extension_id: extension_id.into(),
        }
    }
}

impl HttpTransport for WzreadHttpTransport {
    fn execute(&self, request: HttpRequest) -> Result<HttpResponse> {
        let HttpRequest {
            method,
            url,
            headers,
            body,
            timeout,
        } = request;
        let body = body
            .map(|body| {
                String::from_utf8(body).context("WZRead transport requires a UTF-8 request body")
            })
            .transpose()?;
        let result = extension_fetch(
            self.extension_id.clone(),
            self.extension_id.clone(),
            url,
            Some(FetchOpts {
                method: Some(method),
                headers: Some(headers.into_iter().collect::<HashMap<_, _>>()),
                body,
                timeout_ms: timeout.map(|value| value.as_millis().min(u64::MAX as u128) as u64),
            }),
        )
        .map_err(|error| anyhow::anyhow!("WZRead extension request failed: {:?}", error))?;
        let body = base64::engine::general_purpose::STANDARD
            .decode(result.body)
            .context("WZRead returned an invalid response body")?;
        Ok(HttpResponse {
            status: result.status,
            headers: result.headers.into_iter().collect(),
            body,
            url: result.url,
        })
    }
}

pub fn wzread_host(extension_id: impl Into<String>) -> ReqwestHost {
    ReqwestHost::new().with_transport(WzreadHttpTransport::new(extension_id))
}
