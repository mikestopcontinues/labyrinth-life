//! Isolated fixed-manifest confirmation suite (`lablife-solo-az confirm`) with fresh
//! non-overlapping deals, hashed independent action RNG streams, per-seed JSONL logging,
//! exact McNemar/Wilson/bootstrap statistics, directional ablation diagnostics, and `MN=75`
//! sensitivity reporting.

mod manifest;
mod report;
mod runner;
mod stats;
#[cfg(test)]
mod tests;

pub use runner::{ConfirmArgs, run_confirm};
