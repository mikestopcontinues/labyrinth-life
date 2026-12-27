//! Async The Game Crafter (TGC) REST API client (`reqwest`) and concurrent deck shipper.

use crate::error::{PrintError, PrintResult};
use crate::raster::rasterize_svg_file_to_png;
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Once;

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
        Self {
            client: reqwest::Client::new(),
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            session_id: session_id.into(),
            username: username.into(),
        }
    }

    #[must_use]
    pub fn build_url(&self, path: &str, params: &[(&str, String)]) -> String {
        let mut url = format!("{}{path}?session_id={}", self.base_url, self.session_id);
        for (k, v) in params {
            url.push('&');
            url.push_str(k);
            url.push('=');
            url.push_str(v);
        }
        url
    }

    async fn check_json<T: for<'de> Deserialize<'de>>(
        res: reqwest::Response,
    ) -> PrintResult<T> {
        let status = res.status();
        let text = res.text().await?;
        if !status.is_success() {
            return Err(PrintError::TgcApi {
                status: status.as_u16(),
                detail: text,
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
        let mut page = 1usize;
        let mut all = Vec::new();
        loop {
            let url = self.build_url(
                path,
                &[
                    ("_items_per_page", page_size.to_string()),
                    ("_page_number", page.to_string()),
                ],
            );
            let res = self.client.get(&url).send().await?;
            let payload: PagePayload<T> = Self::check_json(res).await?;
            let count = payload.items.len();
            all.extend(payload.items);
            if count < page_size {
                break;
            }
            page += 1;
        }
        Ok(all)
    }

    pub async fn get_deck_cards(&self, deck_id: &str) -> PrintResult<Vec<TgcCard>> {
        self.fetch_all_pages(&format!("/deck/{deck_id}/cards")).await
    }

    pub async fn delete_card(&self, card_id: &str) -> PrintResult<()> {
        let url = self.build_url(&format!("/card/{card_id}"), &[]);
        let res = self.client.delete(&url).send().await?;
        if !res.status().is_success() {
            let status = res.status().as_u16();
            let detail = res.text().await.unwrap_or_default();
            return Err(PrintError::TgcApi { status, detail });
        }
        Ok(())
    }

    pub async fn upsert_folder(&self, name: &str) -> PrintResult<TgcFolder> {
        let url = self.build_url(
            "/folder",
            &[
                ("name", name.to_owned()),
                ("username", self.username.clone()),
            ],
        );
        let created = self.client.post(&url).send().await?;
        if created.status().is_success() {
            return Self::check_json(created).await;
        }
        let existing = self.client.get(&url).send().await?;
        Self::check_json(existing).await
    }

    pub async fn get_folder_files(&self, folder_id: &str) -> PrintResult<Vec<TgcFile>> {
        self.fetch_all_pages(&format!("/folder/{folder_id}/files"))
            .await
    }

    pub async fn delete_file(&self, file_id: &str) -> PrintResult<()> {
        let url = self.build_url(&format!("/file/{file_id}"), &[]);
        let res = self.client.delete(&url).send().await?;
        if !res.status().is_success() {
            let status = res.status().as_u16();
            let detail = res.text().await.unwrap_or_default();
            return Err(PrintError::TgcApi { status, detail });
        }
        Ok(())
    }

    pub async fn upload_file(
        &self,
        filename: &str,
        png_bytes: Vec<u8>,
        folder_id: &str,
    ) -> PrintResult<TgcFile> {
        let url = self.build_url("/file", &[]);
        let file_part = Part::bytes(png_bytes)
            .file_name(filename.to_owned())
            .mime_str("image/png")
            .map_err(|e| PrintError::Raster(e.to_string()))?;
        let form = Form::new()
            .text("name", filename.to_owned())
            .text("folder_id", folder_id.to_owned())
            .part("file", file_part);
        let res = self.client.post(&url).multipart(form).send().await?;
        Self::check_json(res).await
    }

    pub async fn create_card(
        &self,
        name: &str,
        face_id: &str,
        back_id: &str,
        deck_id: &str,
    ) -> PrintResult<TgcCard> {
        let url = self.build_url(
            "/card",
            &[
                ("name", name.to_owned()),
                ("face_id", face_id.to_owned()),
                ("back_id", back_id.to_owned()),
                ("deck_id", deck_id.to_owned()),
                ("back_from", "Card".to_owned()),
                ("has_proofed_face", "1".to_owned()),
                ("has_proofed_back", "1".to_owned()),
            ],
        );
        let res = self.client.post(&url).send().await?;
        Self::check_json(res).await
    }

    pub async fn update_deck_back(&self, deck_id: &str, back_id: &str) -> PrintResult<TgcDeck> {
        let url = self.build_url(
            &format!("/deck/{deck_id}"),
            &[
                ("back_id", back_id.to_owned()),
                ("has_proofed_back", "1".to_owned()),
            ],
        );
        let res = self.client.put(&url).send().await?;
        Self::check_json(res).await
    }
}

/// Uploads a rendered build directory (`game/game-NNN.svg` + `maze/maze-NNN.svg`) to TGC.
pub async fn ship_deck_with_rasterizer<F>(config: &TgcConfig, mut rasterize: F) -> PrintResult<usize>
where
    F: FnMut(&Path) -> PrintResult<Vec<u8>>,
{
    let client = TgcClient::new(&config.base_url, &config.session_id, &config.username);

    for card in client.get_deck_cards(&config.deck_id).await? {
        client.delete_card(&card.id).await?;
    }
    let folder = client.upsert_folder(&config.folder_name).await?;
    for file in client.get_folder_files(&folder.id).await? {
        client.delete_file(&file.id).await?;
    }

    for idx in 1..=config.card_count {
        let id = format!("{idx:03}");
        let game_svg = config.build_dir.join(format!("game/game-{id}.svg"));
        let maze_svg = config.build_dir.join(format!("maze/maze-{id}.svg"));

        let game_png = rasterize(&game_svg)?;
        let maze_png = rasterize(&maze_svg)?;

        let game_file = client
            .upload_file(&format!("game-{id}.png"), game_png, &folder.id)
            .await?;
        let maze_file = client
            .upload_file(&format!("maze-{id}.png"), maze_png, &folder.id)
            .await?;
        client
            .create_card(&id, &game_file.id, &maze_file.id, &config.deck_id)
            .await?;
        if idx == 1 {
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
}
