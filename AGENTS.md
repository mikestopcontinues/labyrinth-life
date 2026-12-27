# Labyrinth Life

Procedurally generated hexagonal board game card generator built with TypeScript, Drizzle ORM (SQLite/libSQL), Honeycomb Grid, SVG.js, Chroma.js, Valibot, and Sharp.

## Architecture

- `src/db/` — SQLite schema (`schema.ts`), domain constants (`constants.ts`), hex compass helpers (`compass.ts`), `(seed, spec_hash)` deck cache (`deckStore.ts`), and lazy/injectable DB client (`client.ts`).
- `src/utils/` — Pure utility modules (`rambo.ts`, `random.ts`, `weighted.ts`, `bitmask.ts`, `grid.ts`, `cli.ts`).
- `src/game/` — Indexed min-heap (`indexedMinHeap.ts`) used by the card-back maze generator.
- `src/maze/` — Hex layout grids (`layoutGrid.ts`), tile direction math, chip-loop uniqueness registry (`chipLoopRegistry.ts`), and spanning-tree maze generator (`mazeGrid.ts`).
- `src/model/` — In-memory pack projection (`packData.ts`, `packCardData.ts`) and DB loader (`readPackData.ts`).
- `src/commands/` — Executable pipeline stages:
  - `seed/` — Seeds canonical spins, colors, powers, roles (from `data/` + `lablife-rules` copy), tiles, cards, chips, and honeycomb layout.
  - `pack/` — Generates a unique maze instance and balanced deck via `lablife-core` WASM.
  - `draw/` — Renders style guide + 120 game SVGs + 120 maze SVGs.
  - `ship/` — Rasterizes SVGs to PNG and uploads a deck to The Game Crafter API.
  - `*.sh.ts` — Thin CLI entrypoints; library modules must have no import-time side effects.
- `data/` — Versioned flat JSON content & theme configs:
  - `data/roles/base.json` — Shared canonical role candidate pool (keyed by unordered power pairs, preserving print `\n` breaks).
  - `data/themes/canonical.json` — Two-layer theme (`content` role-pool extensions/replacements + optional copy overrides; `style` OKLCH colors with explicit `bold`/`pastel` tone, grays, fonts, player colors), supporting `"extends"` inheritance.
  - `data/audience/` — Calibrated CQR v3 BGG rating runtime model (`bgg-cqr-runtime-model.json`, `version: 3`, flat preorder GBDT + sign-constrained Ridge + 5-knot residual quantile heads) and 20-case cross-language golden parity fixture (`bgg-cqr-golden-parity.json`).
  - `data/models/manifest.toml` — Canonical registry of active neural/statistical model artifacts with SHA-256 checksums enforced by `pnpm lint:arch`.
- `packages/contract/` (`@lablife/contract`) — Pure leaf contract package auto-generated from `crates/lablife-core` via `pnpm codegen`: compile-time-typed TS definitions (`types.ts`), precomputed `Card_N` interactive & print geometry (`cardGeometry.ts`), 16-power OKLCH theme/icon catalog (`themeCatalog.ts`), 19-axis ruleset catalog (`axisCatalog.ts`), canonical CSS tokens (`tokens.css`), and compact preset+diff URL codec (`axes.ts`).
- `packages/audience/` (`@lablife/audience`) — Pure zero-I/O TypeScript BGG audience & CQR v3 estimator core (`axes.ts` strict `v10` Valibot picklists + `satisfies never`, `features.ts` 76-dense + tag sign-constrained feature specs & strip-invariant `projectRulesetToCqrInputs`, `model.ts` `FlatGbdtEnsemble` + 5-knot probit exceedance + fail-loud `parseAndValidateCqrModelV3`, `catalog.ts` & `train.ts` 10-fold franchise-grouped CQR trainer).
- `packages/engine/` (`@lablife/engine`) — Thin typed TypeScript facade over the Rust WASM core (`dist-wasm/`, built from `crates/lablife-wasm`) plus Valibot theme/role resolution (`theme.ts`), UI/visual helpers (`hex.ts`, `deck.ts`), `RulesetConfig` Valibot schema (`ruleset.ts`), keyed model slot loading (`loadModelSlot`/`hasModelSlot`/`lastWeightLoadError`), and `everystate` TLA+ trace recorder (`trace.ts`). All deck generation, game rules, graph traversal, heuristic AI, and AlphaZero MCTS run in Rust.
- `packages/ui/` (`@lablife/ui`) — Shared zero-WASM SolidJS 2 UI package published as raw JSX under the `"solid"` export condition, consuming `@lablife/contract` directly: `<CardSvgGroup>`/`<CardSvg>`, `<CornerPentagon>`, Kobalte-backed accessible `<Dialog>`, `<PowerPill>`/`<SeatDot>`, and `@lablife/contract/tokens.css`.
- `packages/jury/` (`@lablife/jury`) — Role-copy & icon evaluation pipelines and calibration utilities consuming `PRINT_CARD_LAYOUT` from `@lablife/contract`.
- `apps/playtest/` (`@lablife/playtest`) — Interactive SolidJS 2 + `@solidjs/router` v2 + Vite 8 + CSS Modules SVG playtest UI with shareable Valibot-validated URL state (`/` and `/lab`), thin Hono `/api/decks` SQLite boundary (`src/server/`), Google-Maps-style infinite hex pan/zoom/pinch, snapping card placement, scorekeeper, Balance Lab, human playtesting kit presets (Kits #1–#4 + `PM9` companion on `[24, 20, 18, 16, 15]`), and calibrated in-browser Burn AlphaZero v11 SWA FiLM tiers (`public/models/alphazero-generalist-v11.laz`, `LAZ4` `f16`, `ACTION_DIM=112`, `Gumbel-16`).
- `apps/lllab/` (`@lablife/lllab`) — Multi-page SolidJS 2 Start Mode + `@solidjs/router` v2 + `@kobalte/core` + CSS Modules research & investigation hub (`http://localhost:4174`) with `server-only` data loaders, typed Valibot `virtual:solid-env/server` env config (`env.ts`), shareable Valibot URL search params, Pareto Frontier Command Deck (`/`), CRN Rules & Counterfactual Tuner (`/tuner`), Discovery Loops (`/loops`), and Audience / Role / Icon Labs (`/sims`, `/sims/roles`, `/sims/icons`).
- `Cargo.toml` + `crates/` — Unified Cargo Rust workspace sharing the repository root alongside `pnpm-workspace.yaml` (strict crate layer DAG and 650-LOC shrink-only file-size ratchet enforced by `pnpm lint:arch`):
  - `crates/lablife-nn/` — Zero-Burn, `wasm32`-safe shared neural inference & search core: Accelerate/NEON/AVX2+FMA/scalar `linalg`, `FastLinear`/`FastLayerNorm`/`FastResBlock` layers, self-describing `LLNN`/`LLRB` binary envelopes, `FeatureSchema`/`FeatureWriter`, Gumbel math + `LeafCache`, and SWA accumulator.
  - `crates/lablife-core/` — `#![forbid(unsafe_code)]` leaf domain crate (optional `ts` `ts-rs` feature): branded IDs (`Seed`, `ConfigKey`, `SpecHash`, `ModelId`, `EncoderHash`), canonical `Mulberry32`/`SplitMix64`/FNV-1a RNGs, generic deck generator (`DeckSpec` → `GeneratedDeck`), 16-variant `Power`, nested algebraic `RulesetSpec` + flat `RulesetConfig`, 19-axis catalog (`AxisId`), `GameReplay<A>`, canonical OKLCH/icon theme + CSS token generator, analytical `Card_N` geometry, and `ModelManifest`.
  - `crates/lablife-codegen/` — CLI (`pnpm codegen` / `pnpm codegen:check`) generating all 5 `@lablife/contract` artifacts from `lablife-core`.
  - `crates/lablife-rules/` — `#![forbid(unsafe_code)]` multiplayer rules engine: shared intra-tile portal graph (`graph.rs`), modular `engine/{mod,actions,powers,scoring}`, and Sans-I/O `GameSession` + `GameEvent` + `GameReplay` round-tripping (`session.rs`).
  - `crates/lablife-solo/` — `#![forbid(unsafe_code)]` solo modes rules engine sharing `lablife-rules::graph` with modular `modes/{mod,setup,queries,entry,hazards,hunter,end_turn,actions,heist_watchman,on_maze_rival,patron_tour}`.
  - `crates/lablife-ai/` — `#![forbid(unsafe_code)]` `wasm32`-safe MP AI & simulation crate: Stage-1 heuristic baselines, batch simulator, modular `encoder/{mod,state,candidates,action}`, `lablife-nn`-backed `fast_net`, and algebraic `SearchStrategy { Direct, Puct, Gumbel }` MCTS.
  - `crates/lablife-solo-ai/` — `wasm32`-safe Solo AI crate built on `lablife-nn` + `lablife-solo`.
  - `crates/lablife-train/` & `crates/lablife-solo-train/` — Native-only Burn `0.22.1` (`wgpu`/Metal GPU) trainers, self-play, Arena, and balance sweeps (`lablife-az` / `lablife-solo-az` binaries).
  - `crates/lablife-wasm/` — `#![forbid(unsafe_code)]` `wasm-bindgen` bridge compiling `lablife-core` + `lablife-rules` + `lablife-ai` (never `lablife-solo`) into `packages/engine/dist-wasm/`, exposing stateful `WasmGameSession` and keyed `MODEL_SLOTS`.
- `spec/` — Formal TLA+ specs (`PowerChains.tla`, `DeckExhaustion.tla`, `LabyrinthLife.tla`) checked by `everystate` (exhaustive model checks + `everystate conform` trace verification).
- `docs/ruleset-audit.md` — Ruleset gaps found via `everystate` and baseline balance telemetry.

## Commands

- `vp check` (or `pnpm type` / `pnpm lint` / `pnpm format:check`) — Unified Vite+ formatting (Oxfmt), type-aware linting (Oxlint + custom `lint/labyrinth-plugin.js`, `lint/boundaries.js`, and `lint/solid2-plugin.js`), and TS 7 (`tsrs`) type-checking across the workspace.
- `pnpm lint:arch` — Architectural guardrail checker verifying Rust crate layer DAG, 650-LOC shrink-only file-size ceilings, naming, zero hardcoded machine/worktree paths, and `data/models/manifest.toml` SHA-256 integrity.
- `pnpm codegen` / `pnpm codegen:check` — Regenerate or drift-check the 5 Rust-sourced `@lablife/contract` files from `lablife-core`.
- `vp fmt` / `pnpm format` — Oxfmt formatting across the workspace.
- `vp test run` / `pnpm test` — Vitest 5 suite (including `everystate` TLA+ tests and `lint/rules.test.ts`) with V8 coverage thresholds (85%).
- `pnpm wasm:build` — Compile `crates/lablife-wasm` to `wasm32-unknown-unknown`, run `wasm-bindgen` + optional `wasm-opt -Oz`, and regenerate `packages/engine/dist-wasm/`.
- `pnpm check` — Runs `vp check && pnpm lint:arch && vp test run && pnpm --filter @lablife/lllab test`.
- `vp -C apps/playtest dev` / `vp -C apps/playtest build` (or `pnpm playtest` / `pnpm playtest:build`) — Run or build the SolidJS 2 SVG playtest UI (`http://localhost:4173`).
- `pnpm lllab` / `pnpm lllab:build` — Run or build the SolidJS 2 Start Mode LLLab research hub (`http://localhost:4174`).
- `pnpm playtest:e2e` / `pnpm lllab:e2e` — Run Playwright browser smoke tests against `apps/playtest` and `apps/lllab`.
- `pnpm simulate` — Run headless CLI AI balance simulations (`pnpm simulate -- --games 50 --players 3 --ai medium`).
- `pnpm spec:check` — Run native `everystate` TLA+ model checks on `spec/`.
- `cargo test --release` — Run Rust workspace tests across `lablife-nn`, `lablife-core`, `lablife-rules`, `lablife-solo`, `lablife-ai`, `lablife-solo-ai`, `lablife-wasm`, and Burn GPU parity tests.
- `cargo run --release --bin lablife-az -- train|arena|sweep` — Train generalist Burn Metal GPU AlphaZero checkpoints, benchmark in Arena, or run 2P–6P balance sweeps.
- `pnpm run:seed` / `pnpm run:pack` / `pnpm run:draw` / `pnpm run:ship` — Run card-generator pipeline stages.

## Hygiene Rules

- Use `pnpm` (v11 with explicit `allowBuilds` in `pnpm-workspace.yaml`) and Vite+ (`vp` — unifying Vite 8, Oxlint, Oxfmt, `tsrs`, and Vitest 5 in root `vite.config.ts`).
- Keep modules free of import-time side effects; CLI entrypoints live only in `src/commands/*.sh.ts`.
- Inject external dependencies (DB clients, RNG instances, filesystem/HTTP adapters) rather than reading globals or mutating singletons inside logic modules.
- Do not mutate function input arguments; keep inputs and outputs immutable and confine mutation to local state.
- Use `node:` prefixes for Node built-in imports.
- Prefer real in-memory SQLite (`createTestDb` in `src/db/testDb.mock.ts`) over mocking Drizzle queries.
