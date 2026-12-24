# Labyrinth Life

Procedurally generated hexagonal board game card generator built with TypeScript, Drizzle ORM (SQLite/libSQL), Honeycomb Grid, SVG.js, Chroma.js, Valibot, and Sharp.

## Architecture

- `src/db/` — SQLite schema (`schema.ts`), domain constants (`constants.ts`), hex compass helpers (`compass.ts`), `(seed, spec_hash)` deck cache (`deckStore.ts`), and lazy/injectable DB client (`client.ts`).
- `src/utils/` — Pure utility modules (`rambo.ts`, `random.ts`, `weighted.ts`, `bitmask.ts`, `grid.ts`, `cli.ts`).
- `src/game/` — Indexed min-heap (`indexedMinHeap.ts`) used by the card-back maze generator.
- `src/maze/` — Hex layout grids (`layoutGrid.ts`), tile direction math, chip-loop uniqueness registry (`chipLoopRegistry.ts`), and spanning-tree maze generator (`mazeGrid.ts`).
- `src/model/` — In-memory pack projection (`packData.ts`, `packCardData.ts`) and DB loader (`readPackData.ts`).
- `src/commands/` — Executable pipeline stages:
  - `seed/` — Seeds canonical spins, colors, powers, roles (from `data/` + `labyrinth-rules` copy), tiles, cards, chips, and honeycomb layout.
  - `pack/` — Generates a unique maze instance and balanced deck via `labyrinth-deck` WASM.
  - `draw/` — Renders style guide + 120 game SVGs + 120 maze SVGs.
  - `ship/` — Rasterizes SVGs to PNG and uploads a deck to The Game Crafter API.
  - `*.sh.ts` — Thin CLI entrypoints; library modules must have no import-time side effects.
- `data/` — Versioned flat JSON content & theme configs:
  - `data/roles/base.json` — Shared canonical role candidate pool (keyed by unordered power pairs, preserving print `\n` breaks).
  - `data/themes/canonical.json` — Two-layer theme (`content` role-pool extensions/replacements + optional copy overrides; `style` OKLCH colors with explicit `bold`/`pastel` tone, grays, fonts, player colors), supporting `"extends"` inheritance.
  - `data/audience/` — Calibrated CQR v3 BGG rating runtime model (`bgg-cqr-runtime-model.json`, `version: 3`, flat preorder GBDT + sign-constrained Ridge + 5-knot residual quantile heads) and 20-case cross-language golden parity fixture (`bgg-cqr-golden-parity.json`).
- `packages/audience/` (`@labyrinth-life/audience`) — Pure zero-I/O TypeScript BGG audience & CQR v3 estimator core (`axes.ts` strict `v10` Valibot picklists + `satisfies never`, `features.ts` 76-dense + tag sign-constrained feature specs & strip-invariant `projectRulesetToCqrInputs`, `model.ts` `FlatGbdtEnsemble` + 5-knot probit exceedance + fail-loud `parseAndValidateCqrModelV3`, `catalog.ts` & `train.ts` 10-fold franchise-grouped CQR trainer).
- `packages/engine/` (`@labyrinth-life/engine`) — Thin typed TypeScript facade over the Rust WASM core (`dist-wasm/`, built from `crates/labyrinth-wasm`) plus Valibot theme/role resolution (`theme.ts`), UI/visual helpers (`hex.ts`, `deck.ts` `POWER_META`/`PLAYER_COLORS`), `RulesetConfig` Valibot schema (`ruleset.ts`), and `everystate` TLA+ trace recorder (`trace.ts`). All deck generation, game rules, graph traversal, heuristic AI, and AlphaZero MCTS run in Rust.
- `packages/ui/` (`@labyrinth-life/ui`) — Shared zero-WASM SolidJS 2 UI package published as raw JSX under the `"solid"` export condition: canonical stone-gray/OKLCH/seat design tokens (`tokens.css`), scale-independent `Card_N` micro-rounded geometry (`cardGeometry.ts`), 16-power icon/color theme metadata (`cardTheme.ts`), `<CardSvgGroup>`/`<CardSvg>` renderers, and `<PowerPill>`/`<SeatDot>` badges.
- `apps/playtest/` (`@labyrinth-life/playtest`) — Interactive SolidJS 2 + `@solidjs/router` v2 + Vite 8 + CSS Modules SVG playtest UI with shareable Valibot-validated URL state (`/` and `/lab`), thin Hono `/api/decks` SQLite boundary (`src/server/`), Google-Maps-style infinite hex pan/zoom/pinch, snapping card placement, scorekeeper, Balance Lab, human playtesting kit presets (Kits #1–#4 + `PM9` companion on `[24, 20, 18, 16, 15]`), and calibrated in-browser Burn AlphaZero v11 SWA FiLM tiers (`public/models/alphazero-generalist-v11.laz`, `LAZ4` `f16`, `ACTION_DIM=112`, `Gumbel-16`).
- `apps/lllab/` (`@labyrinth-life/lllab`) — Multi-page SolidJS 2 Start Mode + `@solidjs/router` v2 + `@kobalte/core` + CSS Modules research & investigation hub (`http://localhost:4174`) with `server-only` data loaders, typed Valibot `virtual:solid-env/server` env config (`env.ts`), shareable Valibot URL search params, Pareto Frontier Command Deck (`/`), CRN Rules & Counterfactual Tuner (`/tuner`), Discovery Loops (`/loops`), and Audience / Role / Icon Labs (`/sims`, `/sims/roles`, `/sims/icons`).
- `Cargo.toml` + `crates/` — Unified Cargo Rust workspace sharing the repository root alongside `pnpm-workspace.yaml`:
  - `crates/labyrinth-deck/` — Pure generic deck builder (`DeckSpec` with arbitrary power sets + candidate role pool → `GeneratedDeck` via split `seed:roles` / `seed:loops` RNG streams, `CardId = u16`, `maxDelta <= 1` pairing, and `spec_hash`).
  - `crates/labyrinth-rules/` — Canonical single source of truth for concrete `enum Power` (mechanics + compiler-checked default rule copy), hex/graph traversal, modular `engine/{mod,actions,powers,scoring}`, `RulesetConfig`, and dynamic `Arc<[CardDef]>` state.
  - `crates/labyrinth-ai/` — 100% `wasm32`-safe AI & simulation crate: Stage-1 heuristic baselines, batch simulator with telemetry, and pure-`f32` AlphaZero runtime (`encoder`, `fast_net` `LAZ1`, multiplayer PUCT `mcts`).
  - `crates/labyrinth-train/` — Native-only Burn `0.22.1` (`wgpu`/Metal GPU) trainer, lock-free Rayon self-play, checkpoint Arena, balance sweep, and `.laz` weight export CLI (`labyrinth-az` binary).
  - `crates/labyrinth-wasm/` — `wasm-bindgen` WASM bridge compiling `labyrinth-deck` + `labyrinth-rules` + `labyrinth-ai` into `packages/engine/dist-wasm/` for Node and browser consumers.
- `spec/` — Formal TLA+ specs (`PowerChains.tla`, `DeckExhaustion.tla`, `LabyrinthLife.tla`) checked by `everystate` (exhaustive model checks + `everystate conform` trace verification).
- `docs/ruleset-audit.md` — Ruleset gaps found via `everystate` and baseline balance telemetry.

## Commands

- `vp check` (or `pnpm type` / `pnpm lint` / `pnpm format:check`) — Unified Vite+ formatting (Oxfmt), type-aware linting (Oxlint + custom `lint/labyrinth-plugin.js` and `lint/boundaries.js`), and TS 7 (`tsrs`) type-checking across `src/`, `packages/engine/`, `apps/playtest/`, and `apps/lllab/`.
- `vp fmt` / `pnpm format` — Oxfmt formatting across the workspace.
- `vp test run` / `pnpm test` — Vitest 5 suite (including `everystate` TLA+ tests) with V8 coverage thresholds (85%).
- `pnpm wasm:build` — Compile `crates/labyrinth-wasm` to `wasm32-unknown-unknown` and regenerate `packages/engine/dist-wasm/`.
- `pnpm check` — Runs `vp check && vp test run && pnpm --filter @labyrinth-life/lllab test`.
- `vp -C apps/playtest dev` / `vp -C apps/playtest build` (or `pnpm playtest` / `pnpm playtest:build`) — Run or build the SolidJS 2 SVG playtest UI (`http://localhost:4173`).
- `pnpm lllab` / `pnpm lllab:build` — Run or build the SolidJS 2 Start Mode LLLab research hub (`http://localhost:4174`).
- `pnpm playtest:e2e` / `pnpm lllab:e2e` — Run Playwright browser smoke tests against `apps/playtest` and `apps/lllab`.
- `pnpm simulate` — Run headless CLI AI balance simulations (`pnpm simulate -- --games 50 --players 3 --ai medium`).
- `pnpm spec:check` — Run native `everystate` TLA+ model checks on `spec/`.
- `cargo test --release` — Run Rust workspace tests (`labyrinth-core` TS-parity & invariant tests + `labyrinth-az` Burn Metal GPU parity tests).
- `cargo run --release --bin labyrinth-az -- train|arena|sweep` — Train generalist Burn Metal GPU AlphaZero checkpoints, benchmark in Arena, or run 2P–6P balance sweeps.
- `pnpm run:seed` / `pnpm run:pack` / `pnpm run:draw` / `pnpm run:ship` — Run card-generator pipeline stages.

## Hygiene Rules

- Use `pnpm` (v11 with explicit `allowBuilds` in `pnpm-workspace.yaml`) and Vite+ (`vp` — unifying Vite 8, Oxlint, Oxfmt, `tsrs`, and Vitest 5 in root `vite.config.ts`).
- Keep modules free of import-time side effects; CLI entrypoints live only in `src/commands/*.sh.ts`.
- Inject external dependencies (DB clients, RNG instances, filesystem/HTTP adapters) rather than reading globals or mutating singletons inside logic modules.
- Do not mutate function input arguments; keep inputs and outputs immutable and confine mutation to local state.
- Use `node:` prefixes for Node built-in imports.
- Prefer real in-memory SQLite (`createTestDb` in `src/db/testDb.mock.ts`) over mocking Drizzle queries.
