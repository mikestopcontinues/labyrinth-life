//! Centralized, order-independent action RNG seed derivation for `lablife-solo-train`.
//!
//! Replaces linear `0x9e37_79b9_7f4a_7c15` Weyl stepping (which collided with `SplitMix64::next_u64`
//! so adjacent replicates shared `127/128` draws!) with a length-delimited `FNV-1a` hash passed
//! through the `SplitMix64` Murmur3 finalizer.
//!
//! Deliberately omits `config_id` so paired base vs. ablation arms on the same
//! `(namespace, replicate_idx, purpose, tier)` share identical action randomness (true CRN),
//! while distinct replicates, tiers, purposes, or namespaces receive independent streams.

use lablife_core::fnv1a_64_bytes;

/// Semantic role of a derived solo RNG stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoloRngPurpose {
    /// CPU agent action selection (`Random`, `Greedy`, `Ismcts32`, `Ismcts128`, `Oracle128`).
    GameAction,
    /// Neural `SoloFastNet` evaluation / Gumbel search action stream.
    NeuralEval,
}

impl SoloRngPurpose {
    #[must_use]
    pub const fn as_tag(self) -> &'static str {
        match self {
            Self::GameAction => "game-action",
            Self::NeuralEval => "neural-eval",
        }
    }
}

#[inline]
const fn splitmix64_finalize(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Derives a deterministic, independent `u64` seed for `(namespace, replicate_idx, purpose, tier)`.
///
/// Paired CRN base and ablation runs intentionally pass identical arguments so both arms draw
/// matching stochastic sequences, whereas changing any single input produces a fully uncorrelated
/// `SplitMix64` starting point (no adjacent-replicate Weyl overlap).
#[must_use]
pub fn derive_solo_action_seed(
    namespace: &str,
    replicate_idx: u32,
    purpose: SoloRngPurpose,
    tier: &str,
) -> u64 {
    let purpose_tag = purpose.as_tag();
    let mut buf = Vec::with_capacity(namespace.len() + purpose_tag.len() + tier.len() + 24);
    buf.extend_from_slice(&(namespace.len() as u32).to_le_bytes());
    buf.extend_from_slice(namespace.as_bytes());
    buf.extend_from_slice(&replicate_idx.to_le_bytes());
    buf.extend_from_slice(&(purpose_tag.len() as u32).to_le_bytes());
    buf.extend_from_slice(purpose_tag.as_bytes());
    buf.extend_from_slice(&(tier.len() as u32).to_le_bytes());
    buf.extend_from_slice(tier.as_bytes());
    let h = fnv1a_64_bytes(&buf);
    splitmix64_finalize(h ^ u64::from(replicate_idx).wrapping_mul(0xd1b5_4a32_d192_ed03))
}
