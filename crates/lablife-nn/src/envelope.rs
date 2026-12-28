use crate::error::NnError;
use crate::f16::{BinaryCursor, write_u32, write_u64};

/// Self-describing Labyrinth Life Neural Network binary envelope magic.
pub const LLNN_MAGIC: &[u8; 4] = b"LLNN";
pub const LLNN_SCHEMA_VERSION: u32 = 1;

/// Self-describing Labyrinth Life Replay Buffer shard magic.
pub const LLRB_MAGIC: &[u8; 4] = b"LLRB";
pub const LLRB_SCHEMA_VERSION: u32 = 1;

/// Neural model family discriminator stored inside `LLNN` and `LLRB` headers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ModelFamily {
    /// 2P–6P Multiplayer `AlphaZero` generalist network.
    MpAz = 1,
    /// 1P Solo `AlphaZero` generalist network.
    SoloAz = 2,
}

impl ModelFamily {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MpAz => "mp-az",
            Self::SoloAz => "solo-az",
        }
    }

    pub const fn from_u32(v: u32) -> Result<Self, NnError> {
        match v {
            1 => Ok(Self::MpAz),
            2 => Ok(Self::SoloAz),
            other => Err(NnError::UnknownFamily(other)),
        }
    }
}

/// Complete layer geometry stored in an `LLNN` header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModelDims {
    pub rule_dim: usize,
    pub state_dim: usize,
    pub action_dim: usize,
    pub hidden_dim: usize,
    pub rule_hidden_dim: usize,
    pub action_hidden_dim: usize,
    pub num_blocks: usize,
}

impl ModelDims {
    fn format_tuple(&self) -> String {
        format!(
            "({},{},{},{},{},{},{})",
            self.rule_dim,
            self.state_dim,
            self.action_dim,
            self.hidden_dim,
            self.rule_hidden_dim,
            self.action_hidden_dim,
            self.num_blocks
        )
    }
}

/// Self-describing 48-byte `LLNN` binary header.
///
/// Layout (little-endian):
/// - `0..4`:   `b"LLNN"`
/// - `4..8`:   `schema_version: u32`
/// - `8..12`:  `family: u32` (`ModelFamily`)
/// - `12..40`: 7 × `u32` `ModelDims`
/// - `40..48`: `encoder_hash: u64` (FNV-1a hash of the active `FeatureSchema`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LlnnHeader {
    pub schema_version: u32,
    pub family: ModelFamily,
    pub dims: ModelDims,
    pub encoder_hash: u64,
}

impl LlnnHeader {
    pub const BYTE_LEN: usize = 48;

    pub const fn new(family: ModelFamily, dims: ModelDims, encoder_hash: u64) -> Self {
        Self {
            schema_version: LLNN_SCHEMA_VERSION,
            family,
            dims,
            encoder_hash,
        }
    }

    pub fn write(&self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(LLNN_MAGIC);
        write_u32(buf, self.schema_version);
        write_u32(buf, self.family as u32);
        write_u32(buf, self.dims.rule_dim as u32);
        write_u32(buf, self.dims.state_dim as u32);
        write_u32(buf, self.dims.action_dim as u32);
        write_u32(buf, self.dims.hidden_dim as u32);
        write_u32(buf, self.dims.rule_hidden_dim as u32);
        write_u32(buf, self.dims.action_hidden_dim as u32);
        write_u32(buf, self.dims.num_blocks as u32);
        write_u64(buf, self.encoder_hash);
    }

    pub fn read(cursor: &mut BinaryCursor<'_>) -> Result<Self, NnError> {
        let magic = cursor.read_bytes::<4>()?;
        if &magic != LLNN_MAGIC {
            return Err(NnError::InvalidMagic {
                expected: "LLNN",
                got: magic,
            });
        }
        let schema_version = cursor.read_u32()?;
        if schema_version != LLNN_SCHEMA_VERSION {
            return Err(NnError::UnsupportedVersion {
                format: "LLNN",
                found: schema_version,
                expected: LLNN_SCHEMA_VERSION,
            });
        }
        let family = ModelFamily::from_u32(cursor.read_u32()?)?;
        let dims = ModelDims {
            rule_dim: cursor.read_u32()? as usize,
            state_dim: cursor.read_u32()? as usize,
            action_dim: cursor.read_u32()? as usize,
            hidden_dim: cursor.read_u32()? as usize,
            rule_hidden_dim: cursor.read_u32()? as usize,
            action_hidden_dim: cursor.read_u32()? as usize,
            num_blocks: cursor.read_u32()? as usize,
        };
        let encoder_hash = cursor.read_u64()?;
        Ok(Self {
            schema_version,
            family,
            dims,
            encoder_hash,
        })
    }

    /// Strict validation: family, every dimension, and non-zero `encoder_hash` must match exactly.
    pub fn validate_exact(
        &self,
        expected_family: ModelFamily,
        expected_dims: ModelDims,
        expected_encoder_hash: u64,
    ) -> Result<(), NnError> {
        if self.family != expected_family {
            return Err(NnError::FamilyMismatch {
                expected: expected_family.as_str(),
                found: self.family.as_str(),
            });
        }
        if self.dims != expected_dims {
            return Err(NnError::DimensionMismatch {
                context: format!("LLNN({}) header dims", expected_family.as_str()),
                expected: expected_dims.format_tuple(),
                found: self.dims.format_tuple(),
            });
        }
        if self.encoder_hash == 0
            || expected_encoder_hash == 0
            || self.encoder_hash != expected_encoder_hash
        {
            return Err(NnError::EncoderHashMismatch {
                expected: expected_encoder_hash,
                found: self.encoder_hash,
            });
        }
        Ok(())
    }

    /// Validation allowing controlled action-dim widening (e.g., `112 -> 128` warm-start)
    /// while strictly validating family and all trunk dimensions.
    pub fn validate_with_action_dims(
        &self,
        expected_family: ModelFamily,
        expected_dims: ModelDims,
        allowed_action_dims: &[usize],
        expected_encoder_hash: u64,
    ) -> Result<(), NnError> {
        if self.family != expected_family {
            return Err(NnError::FamilyMismatch {
                expected: expected_family.as_str(),
                found: self.family.as_str(),
            });
        }
        let action_ok = self.dims.action_dim == expected_dims.action_dim
            || allowed_action_dims.contains(&self.dims.action_dim);
        let trunk_ok = self.dims.rule_dim == expected_dims.rule_dim
            && self.dims.state_dim == expected_dims.state_dim
            && self.dims.hidden_dim == expected_dims.hidden_dim
            && self.dims.rule_hidden_dim == expected_dims.rule_hidden_dim
            && self.dims.action_hidden_dim == expected_dims.action_hidden_dim
            && self.dims.num_blocks == expected_dims.num_blocks;
        if !trunk_ok || !action_ok {
            return Err(NnError::DimensionMismatch {
                context: format!("LLNN({}) header dims", expected_family.as_str()),
                expected: expected_dims.format_tuple(),
                found: self.dims.format_tuple(),
            });
        }
        // Reject zeroed header hashes unconditionally; enforce exact encoder_hash when action_dim
        // matches (widening upgrades intentionally carry a different schema hash).
        if self.encoder_hash == 0
            || (self.dims.action_dim == expected_dims.action_dim
                && (expected_encoder_hash == 0 || self.encoder_hash != expected_encoder_hash))
        {
            return Err(NnError::EncoderHashMismatch {
                expected: expected_encoder_hash,
                found: self.encoder_hash,
            });
        }
        Ok(())
    }
}

/// Self-describing 32-byte `LLRB` replay-shard header so stale shards fail loudly before training.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplayShardHeader {
    pub schema_version: u32,
    pub family: ModelFamily,
    pub state_dim: usize,
    pub action_dim: usize,
    pub encoder_hash: u64,
    pub sample_count: u32,
}

impl ReplayShardHeader {
    pub const BYTE_LEN: usize = 32;

    pub const fn new(
        family: ModelFamily,
        state_dim: usize,
        action_dim: usize,
        encoder_hash: u64,
        sample_count: u32,
    ) -> Self {
        Self {
            schema_version: LLRB_SCHEMA_VERSION,
            family,
            state_dim,
            action_dim,
            encoder_hash,
            sample_count,
        }
    }

    pub fn write(&self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(LLRB_MAGIC);
        write_u32(buf, self.schema_version);
        write_u32(buf, self.family as u32);
        write_u32(buf, self.state_dim as u32);
        write_u32(buf, self.action_dim as u32);
        write_u64(buf, self.encoder_hash);
        write_u32(buf, self.sample_count);
    }

    pub fn read(cursor: &mut BinaryCursor<'_>) -> Result<Self, NnError> {
        let magic = cursor.read_bytes::<4>()?;
        if &magic != LLRB_MAGIC {
            return Err(NnError::InvalidMagic {
                expected: "LLRB",
                got: magic,
            });
        }
        let schema_version = cursor.read_u32()?;
        if schema_version != LLRB_SCHEMA_VERSION {
            return Err(NnError::UnsupportedVersion {
                format: "LLRB",
                found: schema_version,
                expected: LLRB_SCHEMA_VERSION,
            });
        }
        let family = ModelFamily::from_u32(cursor.read_u32()?)?;
        let state_dim = cursor.read_u32()? as usize;
        let action_dim = cursor.read_u32()? as usize;
        let encoder_hash = cursor.read_u64()?;
        let sample_count = cursor.read_u32()?;
        Ok(Self {
            schema_version,
            family,
            state_dim,
            action_dim,
            encoder_hash,
            sample_count,
        })
    }

    pub fn validate(
        &self,
        expected_family: ModelFamily,
        expected_state_dim: usize,
        expected_action_dim: usize,
        expected_encoder_hash: u64,
    ) -> Result<(), NnError> {
        if self.family != expected_family {
            return Err(NnError::FamilyMismatch {
                expected: expected_family.as_str(),
                found: self.family.as_str(),
            });
        }
        if self.state_dim != expected_state_dim || self.action_dim != expected_action_dim {
            return Err(NnError::DimensionMismatch {
                context: format!("LLRB({}) dims", expected_family.as_str()),
                expected: format!("({expected_state_dim}, {expected_action_dim})"),
                found: format!("({}, {})", self.state_dim, self.action_dim),
            });
        }
        if self.encoder_hash == 0
            || expected_encoder_hash == 0
            || self.encoder_hash != expected_encoder_hash
        {
            return Err(NnError::EncoderHashMismatch {
                expected: expected_encoder_hash,
                found: self.encoder_hash,
            });
        }
        Ok(())
    }
}
