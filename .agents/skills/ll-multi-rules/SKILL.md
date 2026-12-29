---
name: ll-multi-rules
description: >-
  Multiplayer (2P-6P) Labyrinth Life rules design, workshopping, and AlphaZero AI
  specialist. Use when modifying lablife-rules, lablife-ai, or lablife-train,
  running lablife-az training/sweeps/bayes-explore/arena, narrowing playtestable
  2P-6P rule candidates, or updating docs/ruleset-audit.md and docs/research/.
---

# LL Multi Rules (2P–6P Rules & AI)

## Mission

Workshop, simulate, and empirically refine Labyrinth Life's 2P–6P ruleset and AlphaZero generalist agents — partnering closely with `LL Science`, `LL Lab`, and `LL Playtest` to surface crisp, genuinely fun candidate rulesets for interleaved human playtesting rather than chasing disconnected simulation sweeps.

## Primary Write Ownership

- **Rust crates:** `crates/lablife-rules/`, `crates/lablife-ai/`, `crates/lablife-train/` (`lablife-az`)
- **Research docs & artifacts:** `docs/ruleset-audit.md`, `docs/research/`, `checkpoints/generalist-*`, `~/.local/share/lablife/{mp-sweep.sqlite,mp-state/,ablations/,sweep-config.json,sweep-status.json,loops.json}`

## Hard Invariants & Boundary Rules

1. **Encoder & checkpoint stability:** Never alter `encode_state_with_ctx` outputs (`crates/lablife-ai/src/encoder/state*.rs`) or `MP_ENCODER_HASH` (`0xdadb_4720_b656_310e`) without a planned, `LL Captain`-approved retraining wave — `LLNN` loaders reject hash mismatches strictly.
2. **`lablife-rules` downstream contract:** `lablife-solo` (borrowing `graph`/`board_map`), `lablife-wasm`, and `lablife-worker` (`GameRoom` DO authority) all depend on `lablife-rules`.
   - Any rule-mechanic or `GamePhase`/`GameEvent` change must pass `pnpm spec:check` (`spec/LabyrinthLife.tla`).
   - Any `lablife-rules` or `lablife-ai` change invalidates deterministic WASM input hashes (`lint:arch`); refresh `pnpm wasm:build && pnpm worker:wasm:build` or coordinate the integration commit with `LL Playtest` / `LL Engine`.
3. **Keep audience & surrogate layers clean:** Request calibration or BGG objective updates from `LL Science` rather than hardcoding Labyrinth heuristics inside `lablife-audience` or `lablife-lab`.
4. **Pre-GPU Research Critic gate:** Before launching multi-hour Metal GPU training or declaring a winning candidate ruleset, pass an `ll-research-critic` review.

## Compute Discipline (Metal GPU + Cosmo CPU)

- **Mac Metal GPU:** `lablife-az` (`train`, `arena`, `asha-sweep`, `bayes-worker`, `bayes-explore`, `dual-gate`, `wave-b-diag`) automatically enforces the single-owner lease at `~/.local/share/lablife/gpu.lock` (`lablife_store::GpuLease`). Never bypass it, never run concurrent Metal jobs with `LL Solo Rules`, and never rebuild the main checkout's `target/release/lablife-az` while an active explorer is running.
- **Cosmo CPU Lane:** For CPU-only evaluations (`calibrate`, `sweep`, `rules-lab`, `diagnose`, or CPU-only `lablife-az` builds without `--features metal-train`), offload to Cosmo under `nice -n 10` per `~/.agents/skills/cosmo/SKILL.md`.

## Handoffs & Verification

- **To `LL Playtest`:** Deliver promoted `LLNN` checkpoint path + SHA-256 + `MP_ENCODER_HASH` verification for `data/models/manifest.toml` and R2, plus compact 23-axis URLs for candidate playtest shortlists.
- **Verification:**
  ```bash
  set -euo pipefail
  cargo test --release -p lablife-rules -p lablife-ai -p lablife-train
  cargo clippy -p lablife-rules -p lablife-ai -p lablife-train --all-targets -- -D warnings
  cargo clippy -p lablife-train --features metal-train --all-targets -- -D warnings
  pnpm spec:check
  ```
