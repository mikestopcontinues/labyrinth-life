use crate::id::{CardId, PowerId, SpecHash};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[repr(u8)]
pub enum TileType {
    Wall = 0,
    Loop = 1,
    East = 2,
    West = 3,
    Fork = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[repr(u8)]
pub enum Portal {
    Outer = 0,
    Ccw = 1,
    Cw = 2,
}

impl TileType {
    #[inline]
    pub const fn has_outer_portal(self) -> bool {
        matches!(self, Self::East | Self::West | Self::Fork)
    }

    #[inline]
    pub const fn portals(self) -> &'static [Portal] {
        match self {
            Self::Wall => &[],
            Self::Loop => &[Portal::Ccw, Portal::Cw],
            Self::West => &[Portal::Outer, Portal::Ccw],
            Self::East => &[Portal::Outer, Portal::Cw],
            Self::Fork => &[Portal::Outer, Portal::Ccw, Portal::Cw],
        }
    }

    #[inline]
    pub const fn has_white_region(self) -> bool {
        !matches!(self, Self::Fork)
    }

    #[inline]
    pub const fn white_touches_outer(self) -> bool {
        matches!(self, Self::Wall | Self::Loop)
    }

    #[inline]
    pub const fn white_touches_ccw(self) -> bool {
        matches!(self, Self::Wall | Self::East)
    }

    #[inline]
    pub const fn white_touches_cw(self) -> bool {
        matches!(self, Self::Wall | Self::West)
    }
}

pub type TileLoop = [TileType; 6];

/// Canonicalize an unordered pair of power IDs lexicographically.
#[inline]
pub fn canonical_pair<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    if a <= b { (a, b) } else { (b, a) }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DeckGenerationConfig {
    pub max_delta: f64,
    pub max_tries: usize,
    pub span_value: f64,
    pub exit_value: f64,
}

impl Default for DeckGenerationConfig {
    fn default() -> Self {
        Self {
            max_delta: 1.0,
            max_tries: 10,
            span_value: 1.0,
            exit_value: 1.5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RoleCandidate {
    pub id: String,
    pub powers: [PowerId; 2],
    /// Role name, preserving optional `\n` print line breaks.
    pub name: String,
    #[serde(default = "default_canon")]
    pub canon: bool,
}

const fn default_canon() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DeckSpec {
    pub seed: String,
    /// Arbitrary list of distinct power IDs (e.g., 16 canonical powers or custom subsets).
    pub powers: Vec<PowerId>,
    /// Candidate role pool containing >= 1 role for every unordered pair of powers in `powers`.
    pub role_pool: Vec<RoleCandidate>,
    #[serde(default)]
    pub config: DeckGenerationConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DeckCard {
    pub id: CardId,
    pub powers: [PowerId; 2],
    pub role_id: String,
    /// Single-line display name (print `\n` collapsed to single spaces).
    pub role_name: String,
    /// Raw name with original print `\n` line breaks preserved.
    pub role_print_name: String,
    pub tiles: TileLoop,
    pub role_spin: u8,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GeneratedDeck {
    pub seed: String,
    pub spec_hash: String,
    pub powers: Vec<PowerId>,
    pub config: DeckGenerationConfig,
    pub cards: Vec<DeckCard>,
    pub power_value_delta: f64,
}

impl GeneratedDeck {
    /// Returns the validated branded [`SpecHash`] for this deck.
    pub fn typed_spec_hash(&self) -> Result<SpecHash, &'static str> {
        SpecHash::new(self.spec_hash.as_str())
    }
}
