//! Async The Game Crafter (TGC) REST API client (`reqwest`) and concurrent deck shipper.

use crate::error::{PrintError, PrintResult};
use crate::raster::rasterize_svg_file_to_png;
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use std::path::{Path, PathBuf};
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
    username: String,
}

impl TgcClient {
    #[must_use]
    pub fn new(
        base_url: impl Into<String>,
        session_id: impl Into<String>,
        username: impl Into<String>,
    ) -> Self {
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
            username: username.into(),
        }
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
        if let Ok(encoded_url) =
            reqwest::Url::parse_with_params("https://redact.invalid/", &[("s", self.session_id.as_str())])
            && let Some(encoded) = encoded_url.query().and_then(|q| q.strip_prefix("s="))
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
        let page_size = 100usize;
        let page_size_s = page_size.to_string();
        let mut page = 1usize;
        let mut all = Vec::new();
        loop {
            let page_s = page.to_string();
            let url = self.endpoint_with_query(
                path,
                &[
                    ("_items_per_page", page_size_s.as_str()),
                    ("_page_number", page_s.as_str()),
                ],
            )?;
            let res = self
                .client
                .get(url)
                .timeout(TGC_HTTP_TIMEOUT)
                .send()
                .await
                .map_err(|e| self.map_http_err(&e))?;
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
            .client
            .get(sess_url)
            .timeout(TGC_HTTP_TIMEOUT)
            .send()
            .await
            .map_err(|e| self.map_http_err(&e))?;
        let sess: TgcSession = self.check_json(sess_res).await?;

        let user_url = self.endpoint_with_query(&format!("/user/{}", sess.user_id), &[])?;
        let user_res = self
            .client
            .get(user_url)
            .timeout(TGC_HTTP_TIMEOUT)
            .send()
            .await
            .map_err(|e| self.map_http_err(&e))?;
        let user: TgcUser = self.check_json(user_res).await?;
        let _ = &self.username;
        Ok((user.id, user.root_folder_id))
    }

    pub async fn get_deck_cards(&self, deck_id: &str) -> PrintResult<Vec<TgcCard>> {
        self.fetch_all_pages(&format!("/deck/{deck_id}/cards")).await
    }

    pub async fn delete_card(&self, card_id: &str) -> PrintResult<()> {
        let url = self.endpoint_with_query(&format!("/card/{card_id}"), &[])?;
        let res = self
            .client
            .delete(url)
            .timeout(TGC_HTTP_TIMEOUT)
            .send()
            .await
            .map_err(|e| self.map_http_err(&e))?;
        if !res.status().is_success() {
            let status = res.status().as_u16();
            let detail = res.text().await.unwrap_or_default();
            return Err(PrintError::TgcApi {
                status,
                detail: self.redact_session_id(&detail),
            });
        }
        Ok(())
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
            .client
            .post(url)
            .timeout(TGC_HTTP_TIMEOUT)
            .send()
            .await
            .map_err(|e| self.map_http_err(&e))?;
        self.check_json(created).await
    }

    pub async fn get_folder_files(&self, folder_id: &str) -> PrintResult<Vec<TgcFile>> {
        self.fetch_all_pages(&format!("/folder/{folder_id}/files"))
            .await
    }

    pub async fn delete_file(&self, file_id: &str) -> PrintResult<()> {
        let url = self.endpoint_with_query(&format!("/file/{file_id}"), &[])?;
        let res = self
            .client
            .delete(url)
            .timeout(TGC_HTTP_TIMEOUT)
            .send()
            .await
            .map_err(|e| self.map_http_err(&e))?;
        if !res.status().is_success() {
            let status = res.status().as_u16();
            let detail = res.text().await.unwrap_or_default();
            return Err(PrintError::TgcApi {
                status,
                detail: self.redact_session_id(&detail),
            });
        }
        Ok(())
    }

    pub async fn upload_file(
        &self,
        filename: &str,
        png_bytes: Vec<u8>,
        folder_id: &str,
    ) -> PrintResult<TgcFile> {
        let file_part = Part::bytes(png_bytes)
            .file_name(filename.to_owned())
            .mime_str("image/png")
            .map_err(|e| PrintError::Raster(e.to_string()))?;
        let form = Form::new()
            .text("name", filename.to_owned())
            .text("folder_id", folder_id.to_owned())
            .part("file", file_part);
        let url = self.endpoint_with_query("/file", &[])?;
        let res = self
            .client
            .post(url)
            .timeout(TGC_HTTP_TIMEOUT)
            .multipart(form)
            .send()
            .await
            .map_err(|e| self.map_http_err(&e))?;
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
            .client
            .post(url)
            .timeout(TGC_HTTP_TIMEOUT)
            .send()
            .await
            .map_err(|e| self.map_http_err(&e))?;
        self.check_json(res).await
    }

    pub async fn update_deck_back(&self, deck_id: &str, back_id: &str) -> PrintResult<TgcDeck> {
        let url = self.endpoint_with_query(
            &format!("/deck/{deck_id}"),
            &[("back_id", back_id), ("has_proofed_back", "1")],
        )?;
        let res = self
            .client
            .put(url)
            .timeout(TGC_HTTP_TIMEOUT)
            .send()
            .await
            .map_err(|e| self.map_http_err(&e))?;
        self.check_json(res).await
    }
}

/// Uploads a rendered build directory (`game/game-NNN.svg` + `maze/maze-NNN.svg`) to TGC.
///
/// Preflight-checks ALL local SVG files and verifies the rasterizer succeeds on card 1 BEFORE
/// deleting any remote TGC cards or files so broken local inputs never wipe a remote deck.
pub async fn ship_deck_with_rasterizer<F>(config: &TgcConfig, mut rasterize: F) -> PrintResult<usize>
where
    F: FnMut(&Path) -> PrintResult<Vec<u8>>,
{
    if config.card_count == 0 {
        return Ok(0);
    }

    // 1. Preflight check: every expected local SVG must exist on disk before touching remote state.
    let mut svg_pairs: Vec<(String, PathBuf, PathBuf)> = Vec::with_capacity(config.card_count);
    for idx in 1..=config.card_count {
        let id = format!("{idx:03}");
        let game_svg = config.build_dir.join(format!("game/game-{id}.svg"));
        let maze_svg = config.build_dir.join(format!("maze/maze-{id}.svg"));
        if !game_svg.is_file() {
            return Err(PrintError::Raster(format!(
                "preflight failed: missing local game SVG {}",
                game_svg.display()
            )));
        }
        if !maze_svg.is_file() {
            return Err(PrintError::Raster(format!(
                "preflight failed: missing local maze SVG {}",
                maze_svg.display()
            )));
        }
        svg_pairs.push((id, game_svg, maze_svg));
    }

    // 2. Preflight rasterizer availability on card 1 before any destructive remote calls.
    let first_game_png = rasterize(&svg_pairs[0].1)?;
    let first_maze_png = rasterize(&svg_pairs[0].2)?;

    let client = TgcClient::new(&config.base_url, &config.session_id, &config.username);

    for card in client.get_deck_cards(&config.deck_id).await? {
        client.delete_card(&card.id).await?;
    }
    let folder = client.upsert_folder(&config.folder_name).await?;
    for file in client.get_folder_files(&folder.id).await? {
        client.delete_file(&file.id).await?;
    }

    let mut cached_first = Some((first_game_png, first_maze_png));
    for (idx, (id, game_svg, maze_svg)) in svg_pairs.iter().enumerate() {
        let (game_png, maze_png) = if idx == 0
            && let Some(pair) = cached_first.take()
        {
            pair
        } else {
            (rasterize(game_svg)?, rasterize(maze_svg)?)
        };

        let game_file = client
            .upload_file(&format!("game-{id}.png"), game_png, &folder.id)
            .await?;
        let maze_file = client
            .upload_file(&format!("maze-{id}.png"), maze_png, &folder.id)
            .await?;
        client
            .create_card(id, &game_file.id, &maze_file.id, &config.deck_id)
            .await?;
        if idx == 0 {
            client
                .update_deck_back(&config.deck_id, &maze_file.id)
                .await?;
        }
    }
    Ok(config.card_count)
}

/// Default deck shipper using `rasterize_svg_file_to_png` at `1200x1050` TGC print resolution.
pub async fn ship_deck(config: &TgcConfig) -> PrintResult<usize> {
    ship_deck_with_rasterizer(config, |svg_path| {
        rasterize_svg_file_to_png(svg_path, TGC_CARD_PNG_WIDTH, TGC_CARD_PNG_HEIGHT)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let client = TgcClient::new("https://example.invalid/api", "super-secret-sess-99", "mike");
        let leaked = "GET https://example.invalid/api/folder?session_id=super-secret-sess-99 failed";
        let clean = client.redact_session_id(leaked);
        assert!(!clean.contains("super-secret-sess-99"));
        assert!(clean.contains("[REDACTED]"));
    }
}
