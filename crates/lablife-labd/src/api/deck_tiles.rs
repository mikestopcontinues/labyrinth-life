//! Canonical deck tile loop generator backed directly by `lablife_core::deck::generate_deck`
//! so every sample card preview across `apps/lllab` displays a real, legal tile variation.

use crate::cache::{FileStamp, stat_file};
use crate::config::LabdConfig;
use lablife_core::deck::{
    DeckGenerationConfig, DeckSpec, RoleCandidate, TileLoop, canonical_pair, generate_deck,
};
use lablife_core::theme::HUE_PAIRED_ORDER;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};

pub const CANONICAL_PREVIEW_SEED: &str = "canonical-preview";

#[derive(Debug, Deserialize)]
struct BaseRolesFile {
    roles: Vec<RoleCandidate>,
}

/// Precomputed real-deck tile loops keyed by role ID (`base-001`) and sorted power pair (`a+b`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanonicalTileLoops {
    pub seed: &'static str,
    pub spec_hash: String,
    pub by_role_id: BTreeMap<String, TileLoop>,
    pub by_pair: BTreeMap<String, TileLoop>,
}

type CachedTiles = Option<(PathBuf, FileStamp, Arc<CanonicalTileLoops>)>;

fn tile_cache() -> &'static StdMutex<CachedTiles> {
    static CACHE: OnceLock<StdMutex<CachedTiles>> = OnceLock::new();
    CACHE.get_or_init(|| StdMutex::new(None))
}

#[must_use]
pub fn canonical_tile_loops_path(cfg: &LabdConfig) -> PathBuf {
    cfg.repo_root.join("data/roles/base.json")
}

#[must_use]
pub fn stat_canonical_tile_loops(cfg: &LabdConfig) -> Option<(PathBuf, FileStamp)> {
    let path = canonical_tile_loops_path(cfg);
    let (stamp, _) = stat_file(&path)?;
    Some((path, stamp))
}

/// Generates and caches canonical real-deck tile loops from `data/roles/base.json`.
/// Returns `None` gracefully if `data/roles/base.json` is absent or invalid in minimal fixtures.
#[must_use]
pub fn load_canonical_tile_loops_from_path(path: &Path) -> Option<Arc<CanonicalTileLoops>> {
    let (stamp, _) = stat_file(path)?;

    {
        let guard = tile_cache()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((cached_path, cached_stamp, loops)) = guard.as_ref()
            && cached_path == path
            && *cached_stamp == stamp
        {
            return Some(Arc::clone(loops));
        }
    }

    let raw = std::fs::read_to_string(path).ok()?;
    let parsed: BaseRolesFile = serde_json::from_str(&raw).ok()?;
    let powers: Vec<String> = HUE_PAIRED_ORDER.iter().map(|p| p.id().to_owned()).collect();
    let spec = DeckSpec {
        seed: CANONICAL_PREVIEW_SEED.to_owned(),
        powers,
        role_pool: parsed.roles,
        config: DeckGenerationConfig::default(),
    };
    let deck = match generate_deck(&spec) {
        Ok(d) => d,
        Err(err) => {
            tracing::warn!(error = %err, "failed to generate canonical preview deck tiles");
            return None;
        }
    };

    let mut by_role_id = BTreeMap::new();
    let mut by_pair = BTreeMap::new();
    for card in &deck.cards {
        by_role_id.insert(card.role_id.clone(), card.tiles);
        let (a, b) = canonical_pair(&card.powers[0], &card.powers[1]);
        by_pair.entry(format!("{a}+{b}")).or_insert(card.tiles);
    }

    let arc = Arc::new(CanonicalTileLoops {
        seed: CANONICAL_PREVIEW_SEED,
        spec_hash: deck.spec_hash,
        by_role_id,
        by_pair,
    });
    let mut guard = tile_cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *guard = Some((path.to_path_buf(), stamp, Arc::clone(&arc)));
    Some(arc)
}

/// Synchronous loader used by non-async helpers and unit tests.
#[must_use]
pub fn load_canonical_tile_loops(cfg: &LabdConfig) -> Option<Arc<CanonicalTileLoops>> {
    let path = canonical_tile_loops_path(cfg);
    load_canonical_tile_loops_from_path(&path)
}

/// Async loader offloading file read and `generate_deck` CPU work onto Tokio's blocking pool.
pub async fn load_canonical_tile_loops_async(cfg: &LabdConfig) -> Option<Arc<CanonicalTileLoops>> {
    let path = canonical_tile_loops_path(cfg);
    tokio::task::spawn_blocking(move || load_canonical_tile_loops_from_path(&path))
        .await
        .ok()
        .flatten()
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used)]
mod tests {
    use super::*;
    use lablife_core::deck::allowed_tile_loops;

    #[test]
    fn canonical_preview_tiles_all_belong_to_legal_deck_loops() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cfg = LabdConfig::from_env(Some(repo_root.clone()), repo_root, None);
        let Some(loops) = load_canonical_tile_loops(&cfg) else {
            panic!("canonical data/roles/base.json must generate legal preview tile loops");
        };
        assert_eq!(loops.by_role_id.len(), 120);
        assert_eq!(loops.by_pair.len(), 120);
        let legal = allowed_tile_loops();
        for tile_loop in loops.by_role_id.values() {
            let is_legal = legal.iter().any(|allowed| {
                (0..6).any(|shift| (0..6).all(|i| allowed[(i + shift) % 6] == tile_loop[i]))
            });
            assert!(
                is_legal,
                "generated tile loop must be rotation of one of the 58 canonical loops"
            );
        }
    }

    #[test]
    fn missing_or_malformed_base_roles_returns_none() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("missing.json");
        assert!(load_canonical_tile_loops_from_path(&missing).is_none());

        let corrupt = tmp.path().join("corrupt.json");
        std::fs::write(&corrupt, "{ not valid json").unwrap();
        assert!(load_canonical_tile_loops_from_path(&corrupt).is_none());
    }
}
