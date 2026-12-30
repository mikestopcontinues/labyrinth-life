---
name: ll-solo-rules
description: >-
  1-player solo Labyrinth Life mode design and Solo AlphaZero AI specialist. Use
  when modifying lablife-solo, lablife-solo-ai, or lablife-solo-train, running
  lablife-solo-az sweeps/eval-nn/warmstart/train, exploring solo variants, or
  updating checkpoints/solo-* and ~/.local/share/lablife/solo*.sqlite.
---

# LL Solo Rules (1P Solo Design & AI)

## Mission

Design, iterate, and rigorously evaluate 1-player non-campaign solo modes for Labyrinth Life — exploring stronger twists and broader buyer-population appeal across the 4 crowned solo modes (`PatronTour` / The Grand Tour, `ShadowHunt`, `UsurpersWake` / Auditor's Spotlight, `TheOtherYou` / Twin Sightline) while keeping mode-count selection (1 vs. 2 vs. 4) explicitly open until maximal empirical confidence **and** Mike's human playtesting are complete.

## Primary Write Ownership

- **Rust crates:** `crates/lablife-solo/`, `crates/lablife-solo-ai/`, `crates/lablife-solo-train/` (`lablife-solo-az`)
- **Checkpoints & data:** `checkpoints/solo-*` (`LLNN`/`LLRB`), `~/.local/share/lablife/solo*.sqlite`, `~/.local/share/lablife/solo/`

## Hard Invariants & Boundary Rules

1. **Encoder & slot stability:** Never alter `SOLO_ENCODER_HASH` (`0xe2b9_57c3_8b25_e161`) or crowned `arch_idx` slots `{0, 1, 4, 7}` without a planned, `LL Captain`-approved retraining wave (e.g., `solo-v8`).
2. **Pure WASM & zero-`toml` hygiene:** Keep `lablife-solo` and `lablife-solo-ai` `#![forbid(unsafe_code)]`, `wasm32`-safe, zero-Rayon (`lablife-solo-ai`), and `lablife-core` with `default-features = false` (zero `toml`) so solo modes can ship cleanly into `LL Playtest` (Web & future UniFFI mobile) without dependency bloat.
3. **Persistence & shared surrogates:** Persist all solo runs through `lablife-store::SoloSqliteWriter` (including atomic cell upserts `upsert_cell_atomic`) with finite-float checks, `RunMetadata`, and clean `wal_checkpoint_truncate` shutdowns; consume `lablife-lab` (`MultiModeFactorSpace` / multi-fidelity surrogates) and `lablife-audience` (`try_evaluate_solo_eval_profile`) cleanly while keeping `lablife-solo-train` free of direct `sqlx` dependencies.
4. **Do not lock mode count prematurely:** Surface crisp candidate ladders and playable solo configs for Mike to test rather than declaring a final box-count prematurely.

## Compute Discipline (Metal GPU + Cosmo CPU)

- **Mac Metal GPU:** `lablife-solo-az train` (`--features metal-train`) automatically acquires `~/.local/share/lablife/gpu.lock` (`lablife_store::GpuLease`). Coordinate GPU windows with `LL Captain` so it never collides with `LL Multi Rules`.
- **Cosmo CPU Lane (preferred for CPU-bound solo work):** `lablife-solo-az sweep`, `eval-nn`, `warmstart`, and `diagnose` are 100% CPU/Rayon and do **not** require Metal GPU. Offload sustained CPU runs to Cosmo (`RUSTFLAGS="-C target-cpu=native"`, `nice -n 10`, respecting daytime acoustics per `~/.agents/skills/cosmo/SKILL.md`) so solo evaluation runs in parallel with Mac Metal GPU workloads!

## Verification Loop

```bash
set -euo pipefail
cargo test --release -p lablife-solo -p lablife-solo-ai -p lablife-solo-train
cargo clippy -p lablife-solo -p lablife-solo-ai -p lablife-solo-train --all-targets -- -D warnings
cargo clippy -p lablife-solo-train --features metal-train --all-targets -- -D warnings
cargo clippy --target wasm32-unknown-unknown -p lablife-solo -p lablife-solo-ai -- -D warnings
```
