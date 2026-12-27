# Labyrinth Life

Procedurally generated hexagonal board game platform: Rust core engine, AlphaZero/MCTS AI, Bayesian research pipelines, role/icon jury, print-production SVG/TGC generator, local Axum research API daemon, and Cloudflare Workers edge API (`crates/lablife-*`), paired with pure Vite+ SolidJS 2 web SPAs (`apps/playtest`, `apps/lllab`) and typed WASM/contract packages (`packages/*`).

## Architecture

- `data/` — Versioned flat JSON content, model manifests, and theme configs:
  - `data/roles/base.json` — Shared canonical role candidate pool (keyed by unordered power pairs, preserving print `\n` breaks).
  - `data/themes/canonical.json` — Two-layer theme (`content` role-pool extensions/replacements + optional copy overrides; `style` OKLCH colors with explicit `bold`/`pastel` tone, grays, fonts, player colors), supporting `"extends"` inheritance.
  - `data/audience/` — Calibrated CQR v3 BGG rating runtime model (`bgg-cqr-runtime-model.json`, `version: 3`, flat preorder GBDT + sign-constrained Ridge + 5-knot residual quantile heads) and 20-case cross-language golden parity fixture (`bgg-cqr-golden-parity.json`).
  - `data/models/manifest.toml` — Canonical registry of active neural/statistical model artifacts with SHA-256 checksums enforced by `pnpm lint:arch`.
- `packages/contract/` (`@lablife/contract`) — Pure leaf contract package auto-generated from `crates/lablife-core` via `pnpm codegen`: compile-time-typed TS definitions (`types.ts`), precomputed `Card_N` interactive & print geometry (`cardGeometry.ts`), 16-power OKLCH theme/icon catalog (`themeCatalog.ts`), 23-axis ruleset catalog (`axisCatalog.ts`), canonical CSS tokens (`tokens.css`), and compact preset+diff URL codec (`axes.ts`).
- `packages/engine/` (`@lablife/engine`) — Thin typed TypeScript facade over the Rust WASM core (`dist-wasm/`, built from `crates/lablife-wasm`) plus Valibot theme/role resolution (`theme.ts`), UI/visual helpers (`hex.ts`, `deck.ts`), `RulesetConfig` Valibot schema (`ruleset.ts`), keyed model slot loading (`loadModelSlot`/`hasModelSlot`/`lastWeightLoadError`), headless simulator CLI (`src/cli.ts`), and `everystate` TLA+ trace recorder (`trace.ts`). All deck generation, game rules, graph traversal, heuristic AI, and AlphaZero MCTS run in Rust.
- `packages/ui/` (`@lablife/ui`) — Shared zero-WASM SolidJS 2 UI package published as raw JSX under the `"solid"` export condition, consuming `@lablife/contract` directly: `<CardSvgGroup>`/`<CardSvg>`, `<CornerPentagon>`, Kobalte-backed accessible `<Dialog>`, `<PowerPill>`/`<SeatDot>`, and `@lablife/contract/tokens.css`.
- `apps/playtest/` (`@lablife/playtest`) — Focused interactive SolidJS 2 + `@solidjs/router` v2 + Vite 8 + CSS Modules SVG playtest SPA (`/` splash, `/settings`, `/play`) with shareable Valibot-validated URL state, local dev Hono `/api/decks` + `/api/replays` SQLite boundary (`src/server/`), Google-Maps-style infinite hex pan/zoom/pinch, snapping card placement, scorekeeper, `GameReplay` persistence/export on match end, human playtesting kit presets (Kits #1–#4 + `PM9` companion), and calibrated in-browser AlphaZero SWA FiLM tiers (`LAZ4` `f16`).
- `apps/lllab/` (`@lablife/lllab`) — Pure Vite+ SolidJS 2 + `@solidjs/router` v2 + `@kobalte/core` + CSS Modules research SPA (`http://localhost:4174`) with zero Node server code, talking exclusively to `lablife-labd` via `src/lib/client/api.ts` (`/api/*`): Overview (`/`), unified Rules & CRN Counterfactual Tuner (`/rules`, with 1-click Playtest deep-links), Progress & Sweep Designer (`/rules/progress`), Ablations (`/rules/ablations`), Solo (`/rules/solo`), Role Studio & Human Rater (`/roles/*`), Icon & Style Studio (`/style/*`), and Reports (`/reports/*`).
- `Cargo.toml` + `crates/` — Unified Cargo Rust workspace sharing the repository root alongside `pnpm-workspace.yaml` (strict crate layer DAG, zero-Burn pipeline isolation, pure-WASM isolation, and 650-LOC shrink-only file-size ratchet enforced by `pnpm lint:arch`):
  - `crates/lablife-nn/` — Zero-Burn, `wasm32`-safe shared neural inference & search core: Accelerate/NEON/AVX2+FMA/scalar `linalg`, `FastLinear`/`FastLayerNorm`/`FastResBlock` layers, self-describing `LLNN`/`LLRB` binary envelopes, `FeatureSchema`/`FeatureWriter`, Gumbel math + `LeafCache`, and SWA accumulator.
  - `crates/lablife-core/` — `#![forbid(unsafe_code)]` leaf domain crate (optional `ts` `ts-rs` feature): branded IDs (`Seed`, `ConfigKey`, `SpecHash`, `ModelId`, `EncoderHash`), canonical `Mulberry32`/`SplitMix64`/FNV-1a RNGs, generic deck generator (`DeckSpec` → `GeneratedDeck`), 16-variant `Power`, nested algebraic `RulesetSpec` + flat `RulesetConfig`, 23-axis catalog (`AxisId`), `GameReplay<A>`, canonical OKLCH/icon theme + CSS token generator, analytical `Card_N` geometry, and `ModelManifest`.
  - `crates/lablife-codegen/` — CLI (`pnpm codegen` / `pnpm codegen:check`) generating all 5 `@lablife/contract` artifacts from `lablife-core`.
  - `crates/lablife-rules/` — `#![forbid(unsafe_code)]` multiplayer rules engine: shared intra-tile portal graph (`graph.rs`), modular `engine/{mod,actions,powers,scoring}`, and Sans-I/O `GameSession` + `GameEvent` + `GameReplay` round-tripping (`session.rs`).
  - `crates/lablife-solo/` — `#![forbid(unsafe_code)]` solo modes rules engine sharing `lablife-rules::graph` with modular `modes/{mod,setup,queries,entry,hazards,hunter,end_turn,actions,heist_watchman,on_maze_rival,patron_tour}`.
  - `crates/lablife-ai/` — `#![forbid(unsafe_code)]` `wasm32`-safe MP AI & simulation crate: Stage-1 heuristic baselines, batch simulator, modular `encoder/{mod,state,candidates,action}`, `lablife-nn`-backed `fast_net`, and algebraic `SearchStrategy { Direct, Puct, Gumbel }` MCTS.
  - `crates/lablife-solo-ai/` — `wasm32`-safe Solo AI crate built on `lablife-nn` + `lablife-solo`.
  - `crates/lablife-audience/` — Zero-Burn, `#![forbid(unsafe_code)]` audience & BGG CQR v3 engine (`cqr/{specs,model,features,train}`, `coalition/{poll,profile,eval}`, `solo` + `compute_ppi_estimate`, `axes`).
  - `crates/lablife-lab/` — Zero-Burn, `#![forbid(unsafe_code)]` research engine: universal `RunMetadata` provenance + `tracing` + shutdown signal & WAL checkpoint lifecycle (`provenance`), `sqlx` SQLite WAL `SweepSqliteWriter`/`SweepSqliteReader` (`store/`), modular Bayesian surrogate & mixed-radix `CartesianSpace` (`surrogate/`, 14 files), and self-describing `FeaturePlanSpec` `OnDemandSurrogateEngine` (`on_demand`).
  - `crates/lablife-jury/` — Zero-Burn, `#![forbid(unsafe_code)]` role-copy & icon jury (`lablife-jury` CLI: `eval-role`, `gen-roles`, `audit-icons`, `check-clearance`, `calibrate`): async `JudgeProvider` trait (`Anthropic`, `Gemini`, `Cli`, `Mock`), calibrated 2-human PPI++ Set-Fit scoring, analytical `Card_N` Role Hexagon clearance, human rater calibration, and pure-Rust 32×32 rotational icon orthogonality auditor.
  - `crates/lablife-print/` — Zero-Burn, `#![forbid(unsafe_code)]` print-production pipeline (`lablife-print` CLI: `pack`, `draw`, `ship`, `style-guide`): deterministic 120-card honeycomb layout, 384-tile triangular lattice, unique 6-chip corner loop solver (`IndexedMinHeap` + `ChipLoopRegistry`), spanning-tree maze-back generator with rotated logo cutouts, unified `Card_N` (`90,090 / 84,084`) game/maze/style-guide SVG renderers, pure-Rust PNG encoder, and async The Game Crafter (`reqwest`) shipper.
  - `crates/lablife-labd/` — Zero-Burn, `#![forbid(unsafe_code)]` local Axum (`0.8`) research API daemon & dev orchestrator (`lablife-labd serve` / `lablife-labd dev`): serves all `/api/*` endpoints for `apps/lllab` directly from `lablife-lab`, `lablife-audience`, and `lablife-jury` (SQLite WAL sweeps, `OnDemandSurrogateEngine`, CQR v3, manifest/liveSync fingerprints, priority queue, Sweep Designer, Role/Icon Studios, SQLite WAL role-job worker, Solo SQLite loader, and built SPA static serving).
  - `crates/lablife-worker/` — Zero-Burn, `#![forbid(unsafe_code)]`, `wasm32`-ready Cloudflare Workers API core (`wrangler.jsonc`, D1 `migrations/0001_initial.sql`, R2 immutable model delivery, `GameReplay` persistence, Durable Object `GameRoom` state scaffold, and Playtest Static Assets).
  - `crates/lablife-train/` & `crates/lablife-solo-train/` — Native-only Burn `0.22.1` (`wgpu`/Metal GPU) trainers, self-play, Arena, and balance sweeps (`lablife-az` / `lablife-solo-az` binaries).
  - `crates/lablife-wasm/` — `#![forbid(unsafe_code)]` `wasm-bindgen` bridge compiling `lablife-core` + `lablife-rules` + `lablife-ai` (never `lablife-solo`) into `packages/engine/dist-wasm/`, exposing stateful `WasmGameSession` and keyed `MODEL_SLOTS`.
- `spec/` — Formal TLA+ specs (`PowerChains.tla`, `DeckExhaustion.tla`, `LabyrinthLife.tla`) checked by `everystate` (exhaustive model checks + `everystate conform` trace verification).
- `docs/ruleset-audit.md` — Ruleset gaps found via `everystate` and baseline balance telemetry.

## Commands

- `vp check` (or `pnpm type` / `pnpm lint` / `pnpm format:check`) — Unified Vite+ formatting (Oxfmt), type-aware linting (Oxlint + custom `lint/labyrinth-plugin.js`, `lint/boundaries.js`, and `lint/solid2-plugin.js`), and TS 7 (`tsrs`) type-checking across the workspace.
- `pnpm lint:arch` — Architectural guardrail checker verifying Rust crate layer DAG, pure-WASM & zero-Burn pipeline isolation, 650-LOC shrink-only file-size ceilings, naming, zero hardcoded machine/worktree paths, `data/models/manifest.toml` SHA-256 integrity, and `Dockerfile` manifest parity.
- `pnpm codegen` / `pnpm codegen:check` — Regenerate or drift-check the 5 Rust-sourced `@lablife/contract` files from `lablife-core`.
- `vp fmt` / `pnpm format` — Oxfmt formatting across the workspace.
- `vp test run` / `pnpm test` — Vitest 5 suite (including `everystate` TLA+ tests and `lint/rules.test.ts`) with V8 coverage thresholds (85%).
- `pnpm wasm:build` — Compile `crates/lablife-wasm` to `wasm32-unknown-unknown`, run `wasm-bindgen` + optional `wasm-opt -Oz`, and regenerate `packages/engine/dist-wasm/`.
- `pnpm check` — Runs `vp check && pnpm lint:arch && vp test run && pnpm --filter @lablife/lllab test`.
- `pnpm dev` / `pnpm lllab` — Run `lablife-labd dev` (local Rust Axum API on `4175` + Vite+ LLLab SPA on `4174`).
- `pnpm lllab:build` / `pnpm lllab:e2e` — Build the pure-SPA LLLab bundle or run Playwright smoke tests against compiled `lablife-labd`.
- `vp -C apps/playtest dev` / `vp -C apps/playtest build` (or `pnpm playtest` / `pnpm playtest:build`) — Run or build the SolidJS 2 SVG playtest UI (`http://localhost:4173`).
- `pnpm playtest:e2e` — Run Playwright browser smoke tests against `apps/playtest`.
- `pnpm simulate` — Run headless CLI AI balance simulations (`pnpm simulate -- --games 50 --players 3 --ai medium`).
- `pnpm spec:check` — Run native `everystate` TLA+ model checks on `spec/`.
- `cargo test --release` — Run Rust workspace tests across all non-Burn crates (`lablife-nn`, `lablife-core`, `lablife-rules`, `lablife-solo`, `lablife-ai`, `lablife-solo-ai`, `lablife-wasm`, `lablife-audience`, `lablife-lab`, `lablife-jury`, `lablife-print`, `lablife-labd`, `lablife-worker`).
- `cargo run --release --bin lablife-az -- train|arena|sweep` — Train generalist Burn Metal GPU AlphaZero checkpoints, benchmark in Arena, or run 2P–6P balance sweeps.
- `cargo run --release --bin lablife-jury -- eval-role|gen-roles|audit-icons|check-clearance|calibrate` — Run role/icon evaluation and human PPI++ calibration pipelines.
- `pnpm run:pack` / `pnpm run:draw` / `pnpm run:ship` / `pnpm run:style-guide` — Run the Rust `lablife-print` card-generation, SVG rendering, and TGC shipping stages.

## Hygiene Rules

- Use `pnpm` (v11 with explicit `allowBuilds` in `pnpm-workspace.yaml`) and Vite+ (`vp` — unifying Vite 8, Oxlint, Oxfmt, `tsrs`, and Vitest 5 in root `vite.config.ts`).
- Keep modules free of import-time side effects; place executable entrypoints in Rust binaries (`crates/*/src/main.rs`) or dedicated CLI files (`packages/engine/src/cli.ts`).
- Inject external dependencies (DB clients, RNG instances, HTTP/LLM providers, filesystem adapters) rather than reading globals or mutating singletons inside logic modules.
- Do not mutate function input arguments; keep inputs and outputs immutable and confine mutation to local state.
- Use `node:` prefixes for Node built-in imports.
- Prefer real in-memory SQLite over mocking database queries.
