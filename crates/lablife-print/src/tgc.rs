//! Async The Game Crafter (TGC) REST API client (`reqwest`) and configuration.

use crate::error::{PrintError, PrintResult};
use crate::tgc_retry::{RetryPolicy, TGC_DEFAULT_RETRY_BASE_DELAY_MS, send_with_retry};
pub use crate::tgc_ship::{
    ship_deck, ship_deck_with_async_rasterizer, ship_deck_with_client, ship_deck_with_rasterizer,
};
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Once;
use std::time::Duration;

static PQ_TLS_PROVIDER_INIT: Once = Once::new();

/// Installs the hybrid post-quantum `aws-lc-rs` `rustls` crypto provider (`X25519MLKEM768`)
/// once per process before constructing `reqwest` HTTP clients.
pub fn ensure_pq_tls_provider() {
    PQ_TLS_PROVIDER_INIT.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}

pub const DEFAULT_TGC_BASE_URL: &str = "https://www.thegamecrafter.com/api";
pub const TGC_CARD_PNG_WIDTH: u32 = 1200;
pub const TGC_CARD_PNG_HEIGHT: u32 = 1050;
const TGC_HTTP_TIMEOUT: Duration = Duration::from_secs(60);
const TGC_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const TGC_MAX_PAGES: usize = 1_000;

#[derive(Debug, Clone)]
pub struct TgcConfig {
    pub base_url: String,
    pub session_id: String,
    pub username: String,
    pub deck_id: String,
    pub folder_name: String,
    pub build_dir: PathBuf,
    pub card_count: usize,
}

impl TgcConfig {
    pub fn from_env(build_dir: PathBuf) -> PrintResult<Self> {
        let env_req = |key: &str| -> PrintResult<String> {
            std::env::var(key)
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| PrintError::InvalidConfig(format!("{key} is required")))
        };
        Ok(Self {
            base_url: std::env::var("TGC_BASE_URL")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_TGC_BASE_URL.to_owned()),
            session_id: env_req("TGC_SESSION_ID")?,
            username: env_req("TGC_USERNAME")?,
            deck_id: env_req("TGC_DECK_ID")?,
            folder_name: "labyrinth-life-cards".to_owned(),
            build_dir,
            card_count: 120,
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
struct ResultEnvelope<T> {
    result: T,
}

#[derive(Debug, Clone, Deserialize)]
struct PagePayload<T> {
    items: Vec<T>,
}

#[derive(Debug, Clone, Deserialize)]
struct TgcSession {
    user_id: String,
}

#[derive(Debug, Clone, Deserialize)]
struct TgcUser {
    id: String,
    root_folder_id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgcCard {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgcFolder {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgcFile {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgcDeck {
    pub id: String,
    pub name: String,
}

/// Typed async HTTP client for The Game Crafter API.
pub struct TgcClient {
    client: reqwest::Client,
    base_url: String,
    session_id: String,
    retry_base_delay: Duration,
}

impl TgcClient {
    #[must_use]
    #[allow(clippy::needless_pass_by_value)]
    pub fn new(
        base_url: impl Into<String>,
        session_id: impl Into<String>,
        username: impl Into<String>,
    ) -> Self {
        let _ = username;
        ensure_pq_tls_provider();
        let client = reqwest::Client::builder()
            .timeout(TGC_HTTP_TIMEOUT)
            .connect_timeout(TGC_CONNECT_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            session_id: session_id.into(),
            retry_base_delay: Duration::from_millis(TGC_DEFAULT_RETRY_BASE_DELAY_MS),
        }
    }

    #[must_use]
    pub fn with_retry_base_delay_ms(mut self, delay_ms: u64) -> Self {
        self.retry_base_delay = Duration::from_millis(delay_ms);
        self
    }

    async fn send_retryable<F>(
        &self,
        policy: RetryPolicy,
        build_request: F,
    ) -> PrintResult<reqwest::Response>
    where
        F: FnMut() -> PrintResult<reqwest::RequestBuilder>,
    {
        send_with_retry(self.retry_base_delay, policy, build_request, |e| {
            self.map_http_err(e)
        })
        .await
    }

    fn endpoint_with_query(
        &self,
        path: &str,
        params: &[(&str, &str)],
    ) -> PrintResult<reqwest::Url> {
        let mut query = Vec::with_capacity(params.len() + 1);
        query.push(("session_id", self.session_id.as_str()));
        query.extend_from_slice(params);
        let base = format!("{}{path}", self.base_url);
        reqwest::Url::parse_with_params(&base, &query)
            .map_err(|e| PrintError::InvalidConfig(self.redact_session_id(&e.to_string())))
    }

    fn redact_session_id(&self, text: &str) -> String {
        if self.session_id.is_empty() {
            return text.to_owned();
        }
        let mut out = text.replace(&self.session_id, "[REDACTED]");
        if let Ok(encoded_url) = reqwest::Url::parse_with_params(
            "https://redact.invalid/",
            &[("s", self.session_id.as_str())],
        ) && let Some(encoded) = encoded_url.query().and_then(|q| q.strip_prefix("s="))
            && !encoded.is_empty()
            && encoded != self.session_id
        {
            out = out.replace(encoded, "[REDACTED]");
        }
        out
    }

    fn map_http_err(&self, err: &reqwest::Error) -> PrintError {
        PrintError::Http(self.redact_session_id(&err.to_string()))
    }

    async fn check_json<T: for<'de> Deserialize<'de>>(
        &self,
        res: reqwest::Response,
    ) -> PrintResult<T> {
        let status = res.status();
        let text = res.text().await.map_err(|e| self.map_http_err(&e))?;
        if !status.is_success() {
            return Err(PrintError::TgcApi {
                status: status.as_u16(),
                detail: self.redact_session_id(&text),
            });
        }
        let env: ResultEnvelope<T> = serde_json::from_str(&text)?;
        Ok(env.result)
    }

    async fn fetch_all_pages<T: for<'de> Deserialize<'de>>(
        &self,
        path: &str,
    ) -> PrintResult<Vec<T>> {
        self.fetch_all_pages_with_limit(path, TGC_MAX_PAGES).await
    }

    async fn fetch_all_pages_with_limit<T: for<'de> Deserialize<'de>>(
        &self,
        path: &str,
        max_pages: usize,
    ) -> PrintResult<Vec<T>> {
        let page_size = 100usize;
        let page_size_s = page_size.to_string();
        let mut page = 1usize;
        let mut all = Vec::new();
        loop {
            if page > max_pages {
                return Err(PrintError::Http(format!(
                    "TGC pagination for {path} exceeded safety cap of {max_pages} pages"
                )));
            }
            let page_s = page.to_string();
            let url = self.endpoint_with_query(
                path,
                &[
                    ("_items_per_page", page_size_s.as_str()),
                    ("_page_number", page_s.as_str()),
                ],
            )?;
            let res = self
                .send_retryable(RetryPolicy::Idempotent, || Ok(self.client.get(url.clone())))
                .await?;
            let payload: PagePayload<T> = self.check_json(res).await?;
            let count = payload.items.len();
            all.extend(payload.items);
            if count < page_size {
                break;
            }
            page += 1;
        }
        Ok(all)
    }

    async fn resolve_user_root_folder(&self) -> PrintResult<(String, String)> {
        let sess_url = self.endpoint_with_query(&format!("/session/{}", self.session_id), &[])?;
        let sess_res = self
            .send_retryable(RetryPolicy::Idempotent, || {
                Ok(self.client.get(sess_url.clone()))
            })
            .await?;
        let sess: TgcSession = self.check_json(sess_res).await?;

        let user_url = self.endpoint_with_query(&format!("/user/{}", sess.user_id), &[])?;
        let user_res = self
            .send_retryable(RetryPolicy::Idempotent, || {
                Ok(self.client.get(user_url.clone()))
            })
            .await?;
        let user: TgcUser = self.check_json(user_res).await?;
        Ok((user.id, user.root_folder_id))
    }

    async fn delete_resource(&self, path: &str) -> PrintResult<()> {
        let url = self.endpoint_with_query(path, &[])?;
        let res = self
            .send_retryable(RetryPolicy::Idempotent, || {
                Ok(self.client.delete(url.clone()))
            })
            .await?;
        if !res.status().is_success() {
            let status = res.status().as_u16();
            // Idempotent DELETE: if a retry after 502/503/504 sees 404, the resource is already gone.
            if status == 404 {
                return Ok(());
            }
            let detail = res.text().await.unwrap_or_default();
            return Err(PrintError::TgcApi {
                status,
                detail: self.redact_session_id(&detail),
            });
        }
        Ok(())
    }

    pub async fn get_deck_cards(&self, deck_id: &str) -> PrintResult<Vec<TgcCard>> {
        self.fetch_all_pages(&format!("/deck/{deck_id}/cards"))
            .await
    }

    pub async fn delete_card(&self, card_id: &str) -> PrintResult<()> {
        self.delete_resource(&format!("/card/{card_id}")).await
    }

    pub async fn upsert_folder(&self, name: &str) -> PrintResult<TgcFolder> {
        let (user_id, parent_id) = self.resolve_user_root_folder().await?;
        let existing: Vec<TgcFolder> = self
            .fetch_all_pages(&format!("/folder/{parent_id}/folders"))
            .await?;
        if let Some(folder) = existing.into_iter().find(|f| f.name == name) {
            return Ok(folder);
        }

        let url = self.endpoint_with_query(
            "/folder",
            &[
                ("name", name),
                ("user_id", user_id.as_str()),
                ("parent_id", parent_id.as_str()),
            ],
        )?;
        let created = self
            .send_retryable(RetryPolicy::RateLimitOnly, || {
                Ok(self.client.post(url.clone()))
            })
            .await?;
        self.check_json(created).await
    }

    pub async fn get_folder_files(&self, folder_id: &str) -> PrintResult<Vec<TgcFile>> {
        self.fetch_all_pages(&format!("/folder/{folder_id}/files"))
            .await
    }

    pub async fn delete_file(&self, file_id: &str) -> PrintResult<()> {
        self.delete_resource(&format!("/file/{file_id}")).await
    }

    pub async fn upload_file(
        &self,
        filename: &str,
        png_bytes: Vec<u8>,
        folder_id: &str,
    ) -> PrintResult<TgcFile> {
        let url = self.endpoint_with_query("/file", &[])?;
        let res = self
            .send_retryable(RetryPolicy::RateLimitOnly, || {
                let file_part = Part::bytes(png_bytes.clone())
                    .file_name(filename.to_owned())
                    .mime_str("image/png")
                    .map_err(|e| PrintError::Raster(e.to_string()))?;
                let form = Form::new()
                    .text("name", filename.to_owned())
                    .text("folder_id", folder_id.to_owned())
                    .part("file", file_part);
                Ok(self.client.post(url.clone()).multipart(form))
            })
            .await?;
        self.check_json(res).await
    }

    pub async fn create_card(
        &self,
        name: &str,
        face_id: &str,
        back_id: &str,
        deck_id: &str,
    ) -> PrintResult<TgcCard> {
        let url = self.endpoint_with_query(
            "/card",
            &[
                ("name", name),
                ("face_id", face_id),
                ("back_id", back_id),
                ("deck_id", deck_id),
                ("back_from", "Card"),
                ("has_proofed_face", "1"),
                ("has_proofed_back", "1"),
            ],
        )?;
        let res = self
            .send_retryable(RetryPolicy::RateLimitOnly, || {
                Ok(self.client.post(url.clone()))
            })
            .await?;
        self.check_json(res).await
    }

    pub async fn update_deck_back(&self, deck_id: &str, back_id: &str) -> PrintResult<TgcDeck> {
        let url = self.endpoint_with_query(
            &format!("/deck/{deck_id}"),
            &[("back_id", back_id), ("has_proofed_back", "1")],
        )?;
        let res = self
            .send_retryable(RetryPolicy::Idempotent, || Ok(self.client.put(url.clone())))
            .await?;
        self.check_json(res).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn pq_tls_provider_prefers_x25519_mlkem768() {
        ensure_pq_tls_provider();
        let provider = rustls::crypto::CryptoProvider::get_default().unwrap();
        assert_eq!(
            provider.kx_groups[0].name(),
            rustls::NamedGroup::X25519MLKEM768
        );
    }

    #[test]
    fn redacts_session_id_from_error_details() {
        let client = TgcClient::new(
            "https://example.invalid/api",
            "super-secret-sess-99",
            "mike",
        );
        let leaked =
            "GET https://example.invalid/api/folder?session_id=super-secret-sess-99 failed";
        let clean = client.redact_session_id(leaked);
        assert!(!clean.contains("super-secret-sess-99"));
        assert!(clean.contains("[REDACTED]"));
    }

    #[tokio::test]
    #[allow(clippy::unwrap_used)]
    async fn fetch_all_pages_enforces_max_pages_safety_cap() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let items: Vec<String> = (0..100).map(|i| format!(r#"{{"id":"c{i}"}}"#)).collect();
            let body = format!(r#"{{"result":{{"items":[{}]}}}}"#, items.join(","));
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf).await;
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let client = TgcClient::new(format!("http://{addr}/api"), "sess", "mike");
        let err = client
            .fetch_all_pages_with_limit::<TgcCard>("/deck/d1/cards", 3)
            .await
            .unwrap_err();
        server.abort();
        assert!(
            err.to_string().contains("exceeded safety cap of 3 pages"),
            "unexpected pagination error: {err}"
        );
    }
}
