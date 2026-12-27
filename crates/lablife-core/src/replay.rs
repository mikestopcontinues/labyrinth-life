use crate::id::Seed;
use crate::ruleset::{RULESET_SCHEMA_VERSION, RulesetSpec};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Typed errors validating a serialized `GameReplay` before deterministic playback.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ReplayError {
    #[error(
        "replay ruleset schema version {found} is incompatible with engine schema version {expected}"
    )]
    SchemaVersionMismatch { found: u32, expected: u32 },

    #[error("replay player count {0} out of valid range 2..=6")]
    InvalidPlayerCount(u8),
}

/// Compact event-sourced match log (`seed + schema_version + ruleset + Vec<Action>`, ~1–2 KB).
/// Powers 1-click reproducible bug reports, `everystate conform` traces, and human calibration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
        Ok(())
    }
}
