use crate::id::Seed;
use crate::rng::fnv1a_64_bytes;
use crate::ruleset::{
    RULESET_SCHEMA_VERSION, RawRulesetSpec, RulesetError, RulesetSpec, WireRulesetConfig,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

/// Maximum accepted serialized replay JSON payload size (256 KiB).
pub const MAX_REPLAY_BYTES: usize = 256 * 1024;
/// Minimum accepted replay target score.
pub const MIN_REPLAY_TARGET_POINTS: i16 = 3;
/// Maximum accepted replay target score.
pub const MAX_REPLAY_TARGET_POINTS: i16 = 200;

/// Typed errors validating a serialized `GameReplay` before deterministic playback.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ReplayError {
    #[error(
        "replay ruleset schema version {found} is incompatible with engine schema version {expected}"
    )]
    SchemaVersionMismatch { found: u32, expected: u32 },

    #[error("replay player count {0} out of valid range 2..=6")]
    InvalidPlayerCount(u8),

    #[error(
        "replay target points {0} out of valid range {MIN_REPLAY_TARGET_POINTS}..={MAX_REPLAY_TARGET_POINTS}"
    )]
    InvalidTargetPoints(i16),
}

/// Typed errors produced when parsing, validating, and canonicalizing raw replay JSON.
#[derive(Debug, Error)]
pub enum ReplayValidationError {
    #[error("replay exceeds maximum size of {max_bytes} bytes (got {actual_bytes})")]
    PayloadTooLarge {
        max_bytes: usize,
        actual_bytes: usize,
    },

    #[error("invalid GameReplay JSON: {0}")]
    InvalidJson(String),

    #[error("invalid replay seed: {0}")]
    InvalidSeed(&'static str),

    #[error("{0}")]
    InvalidRuleset(#[from] RulesetError),

    #[error("{0}")]
    InvalidReplay(#[from] ReplayError),

    #[error("failed to serialize canonical replay: {0}")]
    Serialization(#[from] serde_json::Error),
}

/// Compact event-sourced match log (`seed + schema_version + ruleset + Vec<Action>`, ~1–2 KB).
/// Powers 1-click reproducible bug reports, `everystate conform` traces, and human calibration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GameReplay<A> {
    pub ruleset_schema_version: u32,
    pub seed: Seed,
    pub player_count: u8,
    pub target_points: i16,
    pub ruleset: RulesetSpec,
    pub actions: Vec<A>,
}

impl<'de, A: Deserialize<'de>> Deserialize<'de> for GameReplay<A> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawGameReplay<A> {
            ruleset_schema_version: u32,
            seed: Seed,
            player_count: u8,
            target_points: i16,
            ruleset: RulesetSpec,
            actions: Vec<A>,
        }
        let raw = RawGameReplay::<A>::deserialize(deserializer)?;
        let replay = Self {
            ruleset_schema_version: raw.ruleset_schema_version,
            seed: raw.seed,
            player_count: raw.player_count,
            target_points: raw.target_points,
            ruleset: raw.ruleset,
            actions: raw.actions,
        };
        replay.validate().map_err(serde::de::Error::custom)?;
        Ok(replay)
    }
}

impl<A> GameReplay<A> {
    pub fn new(
        seed: Seed,
        player_count: u8,
        target_points: i16,
        ruleset: RulesetSpec,
        actions: Vec<A>,
    ) -> Self {
        Self {
            ruleset_schema_version: RULESET_SCHEMA_VERSION,
            seed,
            player_count,
            target_points,
            ruleset,
            actions,
        }
    }

    pub fn validate(&self) -> Result<(), ReplayError> {
        if self.ruleset_schema_version != RULESET_SCHEMA_VERSION {
            return Err(ReplayError::SchemaVersionMismatch {
                found: self.ruleset_schema_version,
                expected: RULESET_SCHEMA_VERSION,
            });
        }
        if !(2..=6).contains(&self.player_count) {
            return Err(ReplayError::InvalidPlayerCount(self.player_count));
        }
        if !(MIN_REPLAY_TARGET_POINTS..=MAX_REPLAY_TARGET_POINTS).contains(&self.target_points) {
            return Err(ReplayError::InvalidTargetPoints(self.target_points));
        }
        Ok(())
    }
}

/// Canonicalized replay metadata, deterministic FNV-1a ID (`rpl-<16-hex>`), and canonical JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanonicalizedReplay {
    pub id: String,
    pub seed: String,
    pub ruleset_schema_version: u32,
    pub player_count: u8,
    pub target_points: i16,
    pub action_count: usize,
    pub canonical_json: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IncomingGameReplay {
    ruleset_schema_version: u32,
    seed: String,
    player_count: u8,
    target_points: i16,
    ruleset: Value,
    actions: Vec<Value>,
}

/// Parses a JSON ruleset payload accepting either the canonical nested `RulesetSpec` layout
/// or the flat camelCase Playtest `WireRulesetConfig` layout, returning a validated `RulesetSpec`.
pub fn parse_ruleset_value(raw: Value) -> Result<RulesetSpec, ReplayValidationError> {
    let is_nested_spec = raw.as_object().is_some_and(|obj| {
        obj.contains_key("turn")
            || obj.contains_key("scoring")
            || obj.contains_key("hazards")
            || obj.contains_key("powers")
            || obj.contains_key("deck")
            || obj.contains_key("avatar")
    });
    if is_nested_spec {
        let raw_spec: RawRulesetSpec = serde_json::from_value(raw)
            .map_err(|e| ReplayValidationError::InvalidJson(e.to_string()))?;
        Ok(RulesetSpec::try_from(raw_spec)?)
    } else {
        let wire: WireRulesetConfig = serde_json::from_value(raw)
            .map_err(|e| ReplayValidationError::InvalidJson(e.to_string()))?;
        Ok(RulesetSpec::try_from_config(&wire.to_core())?)
    }
}

fn canonicalize_replay_with_model(
    raw_json: &str,
) -> Result<(CanonicalizedReplay, GameReplay<Value>), ReplayValidationError> {
    if raw_json.len() > MAX_REPLAY_BYTES {
        return Err(ReplayValidationError::PayloadTooLarge {
            max_bytes: MAX_REPLAY_BYTES,
            actual_bytes: raw_json.len(),
        });
    }
    let incoming: IncomingGameReplay = serde_json::from_str(raw_json)
        .map_err(|e| ReplayValidationError::InvalidJson(e.to_string()))?;
    let seed = Seed::new(incoming.seed).map_err(ReplayValidationError::InvalidSeed)?;
    let ruleset = parse_ruleset_value(incoming.ruleset)?;
    let replay = GameReplay {
        ruleset_schema_version: incoming.ruleset_schema_version,
        seed,
        player_count: incoming.player_count,
        target_points: incoming.target_points,
        ruleset,
        actions: incoming.actions,
    };
    replay.validate()?;
    let canonical_json = serde_json::to_string(&replay)?;
    let hash = fnv1a_64_bytes(canonical_json.as_bytes());
    let id = format!("rpl-{hash:016x}");
    let summary = CanonicalizedReplay {
        id,
        seed: replay.seed.as_str().to_owned(),
        ruleset_schema_version: replay.ruleset_schema_version,
        player_count: replay.player_count,
        target_points: replay.target_points,
        action_count: replay.actions.len(),
        canonical_json,
    };
    Ok((summary, replay))
}

/// Validates and canonicalizes raw UTF-8 replay bytes, returning both `CanonicalizedReplay` and
/// the typed `GameReplay<Value>` without double-parsing.
pub fn canonicalize_replay_bytes(
    body: &[u8],
) -> Result<(CanonicalizedReplay, GameReplay<Value>), ReplayValidationError> {
    if body.len() > MAX_REPLAY_BYTES {
        return Err(ReplayValidationError::PayloadTooLarge {
            max_bytes: MAX_REPLAY_BYTES,
            actual_bytes: body.len(),
        });
    }
    let raw_json = std::str::from_utf8(body)
        .map_err(|e| ReplayValidationError::InvalidJson(format!("invalid UTF-8: {e}")))?;
    canonicalize_replay_with_model(raw_json)
}

/// Validates, normalizes, and hashes a serialized `GameReplay` JSON string (accepting either full
/// nested `RulesetSpec` or Playtest flat `WireRulesetConfig`) into a deterministic
/// `CanonicalizedReplay` (`rpl-<fnv1a-64-hex>`).
pub fn canonicalize_replay_json(
    raw_json: &str,
) -> Result<CanonicalizedReplay, ReplayValidationError> {
    let (summary, _replay) = canonicalize_replay_with_model(raw_json)?;
    Ok(summary)
}
