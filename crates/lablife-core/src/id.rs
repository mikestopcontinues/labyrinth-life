use crate::deck::Portal;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Compact 1-based card index (`1..=N*(N-1)/2`; 120 for the canonical 16-power deck).
pub type CardId = u16;
/// Hex edge index (`0..=5`: NN, NE, SE, SS, SW, NW).
pub type EdgeIdx = u8;
/// Zero-based player seat index (`0..=5`).
pub type PlayerId = u8;
/// String power identifier (kebab-case, e.g. `"know-how"`).
pub type PowerId = String;

/// Canonical Playmat radius (37-hex hexagram with 3 rings around origin).
pub const INFINITE_PLAYMAT_RADIUS: i16 = 3;

/// Maximum accepted trimmed length (in Unicode scalar values) for a `Seed`.
pub const MAX_SEED_LEN: usize = 128;

macro_rules! branded_string_id {
    ($(#[$meta:meta])* $name:ident) => {
        branded_string_id!(@base $(#[$meta])* $name);

        impl $name {
            pub fn new(raw: impl Into<String>) -> Result<Self, &'static str> {
                let s = raw.into();
                if s.trim().is_empty() {
                    return Err(concat!(stringify!($name), " must not be empty"));
                }
                Ok(Self(s))
            }
        }
    };
    ($(#[$meta:meta])* $name:ident, max_chars = $max:expr, too_long = $err:literal) => {
        branded_string_id!(@base $(#[$meta])* $name);

        impl $name {
            pub fn new(raw: impl Into<String>) -> Result<Self, &'static str> {
                let s = raw.into();
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    return Err(concat!(stringify!($name), " must not be empty"));
                }
                if trimmed.chars().count() > $max {
                    return Err($err);
                }
                Ok(Self(trimmed.to_owned()))
            }
        }
    };
    (@base $(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(as = "String"))]
        pub struct $name(String);

        impl Serialize for $name {
            #[inline]
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            #[inline]
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let raw = String::deserialize(deserializer)?;
                Self::new(raw).map_err(serde::de::Error::custom)
            }
        }

        impl $name {
            #[inline]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            #[inline]
            pub fn into_inner(self) -> String {
                self.0
            }

            #[allow(dead_code)]
            #[inline]
            pub(crate) const fn from_internal(s: String) -> Self {
                Self(s)
            }
        }

        impl core::ops::Deref for $name {
            type Target = str;

            #[inline]
            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl AsRef<str> for $name {
            #[inline]
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl core::borrow::Borrow<str> for $name {
            #[inline]
            fn borrow(&self) -> &str {
                &self.0
            }
        }

        impl PartialEq<str> for $name {
            #[inline]
            fn eq(&self, other: &str) -> bool {
                self.0 == other
            }
        }

        impl PartialEq<&str> for $name {
            #[inline]
            fn eq(&self, other: &&str) -> bool {
                self.0 == *other
            }
        }

        impl PartialEq<String> for $name {
            #[inline]
            fn eq(&self, other: &String) -> bool {
                self.0 == *other
            }
        }

        impl From<$name> for String {
            #[inline]
            fn from(id: $name) -> Self {
                id.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl TryFrom<String> for $name {
            type Error = &'static str;

            fn try_from(s: String) -> Result<Self, Self::Error> {
                Self::new(s)
            }
        }

        impl core::str::FromStr for $name {
            type Err = &'static str;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::new(s)
            }
        }

        impl TryFrom<&str> for $name {
            type Error = &'static str;

            fn try_from(s: &str) -> Result<Self, Self::Error> {
                Self::new(s)
            }
        }
    };
}

branded_string_id!(
    /// Deterministic RNG seed string for deck generation, match playback, or simulations.
    Seed,
    max_chars = MAX_SEED_LEN,
    too_long = "Seed must be 128 characters or fewer"
);
branded_string_id!(
    /// Semantic canonical configuration key produced by `AxisAssignment::semantic_key()`.
    ConfigKey
);
branded_string_id!(
    /// Deterministic 16-hex content hash of a `DeckSpec` (excluding seed).
    SpecHash
);

impl SpecHash {
    /// Constructs a canonical 16-hex-digit `SpecHash` directly from a 64-bit hash value.
    #[inline]
    #[must_use]
    pub fn from_u64_hex(hash: u64) -> Self {
        Self(format!("{hash:016x}"))
    }
}
branded_string_id!(
    /// Manifest key identifying a registered model artifact (e.g. `"mp.alphazero.active"`).
    ModelId
);

/// Branded 64-bit neural encoder schema fingerprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EncoderHash(pub u64);

impl EncoderHash {
    #[inline]
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    #[inline]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

impl From<u64> for EncoderHash {
    #[inline]
    fn from(raw: u64) -> Self {
        Self(raw)
    }
}

impl From<EncoderHash> for u64 {
    #[inline]
    fn from(hash: EncoderHash) -> Self {
        hash.0
    }
}

impl fmt::Display for EncoderHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[repr(u8)]
pub enum Facing {
    In = 0,
    Out = 1,
}

impl Facing {
    #[inline]
    #[must_use]
    pub const fn flip(self) -> Self {
        match self {
            Self::In => Self::Out,
            Self::Out => Self::In,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct HexCoord {
    pub q: i16,
    pub r: i16,
}

impl HexCoord {
    pub const ORIGIN: Self = Self { q: 0, r: 0 };

    #[inline]
    pub const fn new(q: i16, r: i16) -> Self {
        Self { q, r }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TilePos {
    pub coord: HexCoord,
    pub world_edge: EdgeIdx,
    pub portal: Portal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ExplorerState {
    pub pos: TilePos,
    pub facing: Facing,
}
