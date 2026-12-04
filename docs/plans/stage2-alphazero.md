# Stage 2 Plan: Pure-Rust Monorepo & Generalist Burn AlphaZero

## Outcome
A single repository root housing both the existing `pnpm` TypeScript monorepo (`packages/*`, `apps/*`) and a Cargo Rust workspace (`crates/*`), containing:
1. **`crates/labyrinth-core`**: Deterministic pure-Rust Labyrinth Life rules engine + canonical `maxDelta <= 1` deck generator + Stage-1 heuristic baseline, verified for 100% parity against `packages/engine` via shared cross-language golden traces.
2. **`crates/labyrinth-az`**: Pure-Rust generalist AlphaZero using `burn 0.22.1` (`wgpu` Metal GPU training on Apple M2 Max + `ndarray` fast CPU MCTS inference) that generalizes across player counts (`2..6`), target points (`>= 7`, Flat 7 canonical), Open Table vs 37-hex Infinite Play Mat (6 open corner voids), and `RulesetConfig` variants.
3. **Checkpoint Arena & Balance Telemetry**: Trained weights saved at milestone iterations (`iter 5, 10, 20, 40, ...`), evaluated head-to-head against Stage-1 heuristic AI (`easy`, `medium`, `hard`) and swept across Flat 7 + higher target curves to measure emergent multiplayer sabotage and turns/player behavior.

## Settled Decisions
- **Canonical target points:** Flat 7 (`7/7/7/7/7`), keeping targets `>= 7` while training across variations (`7..13` and `2P..6P`). *(Mike, 2026-12-03)*
- **Canonical endgame rule:** `reshuffle-then-sudden-death` (reshuffle discard when draw pile empties; Sudden Death if both empty). *(Mike, 2026-12-03)*
- **Infinite Play Mat:** 37 hexes with 18 smooth circular side U-turn loops (6 bold colors × 3) and 6 open corner voids. *(Mike, 2026-12-03)*
- **Stack & layout:** Unified root hosting both `pnpm-workspace.yaml` and root `Cargo.toml` (`members = ["crates/*"]`). Pure Rust (`burn 0.22.1` with `wgpu` Metal GPU) for Stage 2; no Python/PyTorch needed. *(Mike, 2026-12-03)*

## Tasks

### 1. Set Flat 7 as canonical target points in TypeScript engine
Status: done (committed on `master`)

### 2. Scaffold unified Rust + pnpm root workspace & `crates/labyrinth-core`
Status: in-progress (Antigravity, 2026-12-03, worktree `stage2-rust-alphazero`)
Blocked by: Task 1
Done when: Root `Cargo.toml` compiles cleanly, `crates/labyrinth-core` implements the full Labyrinth Life ruleset (all 16 powers, connectivity modes, `reshuffle-then-sudden-death`, `sudden-death-only`, `armageddon-only`, `infinite-playmat` with 6 open corner voids, `maxDelta <= 1` deck generator, and Stage-1 heuristic AI), and passes golden-trace parity tests generated directly from `packages/engine`.

### 3. Implement `crates/labyrinth-az` generalist Burn AlphaZero trainer & MCTS
Status: open
Blocked by: Task 2
Done when: Rule-conditioned residual network + ego-centric 6-player value head + candidate-action policy head compiles and trains on Apple M2 Max Metal GPU (`Autodiff<Wgpu>`), multi-player PUCT MCTS + Rayon parallel self-play runs across domain-randomized rulesets (`2P..6P`, targets `>= 7`, Open & Infinite Play Mat), and saves iteration checkpoints cleanly.

### 4. Train generalist checkpoints, run Arena benchmark & Flat-7 / multi-target sweep
Status: open
Blocked by: Task 3
Done when: Checkpoints across multiple training iterations beat Stage-1 heuristic baselines in head-to-head Arena matches, and we report Stage 2 AlphaZero gameplay & Flat-7 / multi-target balance telemetry back to Mike.
