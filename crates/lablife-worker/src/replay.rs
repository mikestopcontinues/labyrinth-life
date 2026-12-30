use crate::error::{WorkerError, WorkerResult};
use lablife_core::{
    DeckGenerationConfig, GameReplay, MAX_REPLAY_BYTES, Seed, canonicalize_replay_bytes,
    default_canonical_deck, fnv1a_64_bytes,
};
use lablife_solo::{SoloReplay, SoloSession};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Content-addressed ID prefix for validated 1P solo replays (`srpl-<16-hex-fnv1a>`).
pub const SOLO_REPLAY_ID_PREFIX: &str = "srpl-";

/// Discriminated replay payload persisted in `game_replay` and returned by `GET /api/replays/:id`.
/// Serializes untagged so the wire JSON matches the exact `GameReplay` or `SoloReplay` schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ValidatedReplay {
    Multiplayer(GameReplay<Value>),
    Solo(SoloReplay),
}

impl ValidatedReplay {
    #[must_use]
    pub fn seed(&self) -> &Seed {
        match self {
            Self::Multiplayer(r) => &r.seed,
            Self::Solo(r) => &r.seed,
        }
    }

    #[must_use]
    pub const fn ruleset_schema_version(&self) -> u32 {
        match self {
            Self::Multiplayer(r) => r.ruleset_schema_version,
            Self::Solo(r) => r.ruleset_schema_version,
        }
    }

    #[must_use]
    pub const fn player_count(&self) -> u8 {
        match self {
            Self::Multiplayer(r) => r.player_count,
            Self::Solo(_) => 1,
        }
    }

    #[must_use]
    pub fn action_count(&self) -> usize {
        match self {
            Self::Multiplayer(r) => r.actions.len(),
            Self::Solo(r) => r.actions.len(),
        }
    }
}

/// Validated and canonicalized MP or Solo replay summary plus canonical JSON string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedReplaySummary {
    pub id: String,
    pub seed: String,
    pub ruleset_schema_version: u32,
    pub player_count: u8,
    pub action_count: usize,
    pub canonical_json: String,
    pub replay: ValidatedReplay,
}

fn canonicalize_solo_replay_value(value: Value) -> WorkerResult<ValidatedReplaySummary> {
    let replay: SoloReplay = serde_json::from_value(value)
        .map_err(|e| WorkerError::BadRequest(format!("invalid SoloReplay JSON: {e}")))?;
    // Re-simulate against the canonical deck for `replay.seed` so forged or illegal actions
    // are rejected with HTTP 400 before persisting to D1.
    let (deck, _) =
        default_canonical_deck(replay.seed.as_str(), DeckGenerationConfig::default())
            .map_err(|e| WorkerError::BadRequest(format!("failed to generate solo deck: {e}")))?;
    SoloSession::replay_from(&replay, deck)?;
    let canonical_json = serde_json::to_string(&replay)?;
    let hash = fnv1a_64_bytes(canonical_json.as_bytes());
    let id = format!("{SOLO_REPLAY_ID_PREFIX}{hash:016x}");
    Ok(ValidatedReplaySummary {
        id,
        seed: replay.seed.as_str().to_owned(),
        ruleset_schema_version: replay.ruleset_schema_version,
        player_count: 1,
        action_count: replay.actions.len(),
        canonical_json,
        replay: ValidatedReplay::Solo(replay),
    })
}

/// Validates and canonicalizes raw UTF-8 replay bytes, structurally discriminating between
/// multiplayer `GameReplay` (`ruleset`/`playerCount`, `rpl-<16-hex>`) and 1P `SoloReplay`
/// (`config`, `srpl-<16-hex>`).
pub fn validate_replay_bytes(body: &[u8]) -> WorkerResult<ValidatedReplaySummary> {
    if body.len() > MAX_REPLAY_BYTES {
        return Err(WorkerError::PayloadTooLarge(format!(
            "replay exceeds maximum size of {MAX_REPLAY_BYTES} bytes (got {})",
            body.len()
        )));
    }
    let raw_json = std::str::from_utf8(body)
        .map_err(|e| WorkerError::BadRequest(format!("invalid UTF-8: {e}")))?;
    let value: Value = serde_json::from_str(raw_json)
        .map_err(|e| WorkerError::BadRequest(format!("invalid replay JSON: {e}")))?;
    let Some(obj) = value.as_object() else {
        return Err(WorkerError::BadRequest(
            "replay payload must be a JSON object".to_owned(),
        ));
    };
    let has_solo_key = obj.contains_key("config");
    let has_mp_key = obj.contains_key("ruleset") || obj.contains_key("playerCount");
    if has_solo_key && has_mp_key {
        return Err(WorkerError::BadRequest(
            "replay must be either multiplayer (ruleset/playerCount) or solo (config), not both"
                .to_owned(),
        ));
    }
    if has_solo_key {
        return canonicalize_solo_replay_value(value);
    }
    let (canonical, replay) = canonicalize_replay_bytes(body)?;
    Ok(ValidatedReplaySummary {
        id: canonical.id,
        seed: canonical.seed,
        ruleset_schema_version: canonical.ruleset_schema_version,
        player_count: canonical.player_count,
        action_count: canonical.action_count,
        canonical_json: canonical.canonical_json,
        replay: ValidatedReplay::Multiplayer(replay),
    })
}
