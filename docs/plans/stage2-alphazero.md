# Stage 2 Plan: Pure-Rust Monorepo & Generalist Burn AlphaZero

## Outcome
A single repository root housing both the existing `pnpm` TypeScript monorepo (`packages/*`, `apps/*`) and a Cargo Rust workspace (`crates/*`), containing:
1. **`crates/labyrinth-core`**: Deterministic pure-Rust Labyrinth Life rules engine + canonical `maxDelta <= 1` deck generator + Stage-1 heuristic baseline, verified for exact bit-for-bit parity against `packages/engine`.
2. **`crates/labyrinth-az`**: Pure-Rust generalist AlphaZero using `burn 0.22.1` (`wgpu` + `metal` dynamic backend on Apple M2 Max GPU + lock-free `FastNet` Rayon CPU MCTS) that generalizes across player counts (`2..6`), target points (`>= 7`, Flat 7 canonical), Open Table vs 37-hex Infinite Play Mat (6 open corner voids), and `RulesetConfig` variants.
3. **Checkpoint Arena & Balance Telemetry**: Trained weights saved at milestone iterations (`iter-000`..`iter-030` tabula-rasa in `generalist-v1`, plus `sl-warmstart`..`iter-020` in `generalist-v2`), benchmarked against Stage-1 `Easy`/`Medium`/`Hard` and swept across Flat 7 + multi-target curves.

## Settled Decisions
- **Canonical target points:** Flat 7 (`7/7/7/7/7`), keeping targets `>= 7` while training across variations (`7..13` and `2P..6P`). *(Mike, 2026-12-03)*
- **Canonical endgame rule:** `reshuffle-then-sudden-death` (reshuffle discard when draw pile empties; Sudden Death if both empty). *(Mike, 2026-12-03)*
- **Infinite Play Mat:** 37 hexes with 18 smooth circular side U-turn loops (6 bold colors × 3) and 6 open corner voids. *(Mike, 2026-12-03)*
- **Stack & layout:** Unified root hosting both `pnpm-workspace.yaml` and root `Cargo.toml` (`members = ["crates/*"]`). Pure Rust (`burn 0.22.1` with `wgpu` + `metal`) for Stage 2; no Python/PyTorch needed. *(Mike, 2026-12-03)*

## Tasks

- [x] **Task 1:** Set Flat 7 (`7/7/7/7/7`) as canonical target points in `packages/engine/src/ruleset.ts` (`6913820`).
- [x] **Task 2:** Scaffold unified Cargo + pnpm root workspace and implement `crates/labyrinth-core` with exact TS deck/shuffle parity and invariant verification (`2e8d03e`, 4/4 integration tests passing in 0.4s).
- [x] **Task 3:** Implement `crates/labyrinth-az` generalist Burn `0.22.1` Metal GPU AlphaZero trainer, forced-action-collapsing multiplayer PUCT MCTS, AlphaGo SL warm-start, Arena, and balance sweep CLI (`burn_metal_gpu_and_fast_net_exact_parity` `< 1e-4`).
- [x] **Task 4:** Train generalist checkpoints (`generalist-v1` 30-iter tabula-rasa + `generalist-v2` 480-game SL warm-start + 20-iter 64-sim RL), run Arena benchmarks (`iter-020` @ 200 sims: **95.8%** vs Easy, **72.9%** vs Stage-1 Medium, **50.0%** vs Stage-1 Hard in 2P, **37.5%** vs 3× Medium and **25.0%** parity vs 3× Hard in 4P), and complete 2P–6P Flat-7 / multi-target balance telemetry sweep.
