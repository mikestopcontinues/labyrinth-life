# Labyrinth Life

Procedurally generated hexagonal board game platform: Rust core rules engine, multiplayer & solo AlphaZero/MCTS AI, Bayesian surrogate & BGG CQR v3 research pipelines, role/icon jury, print-production SVG/TGC generator, local Axum research API daemon, and Cloudflare Workers edge API (`crates/lablife-*`), paired with pure Vite+ SolidJS 2 web SPAs (`apps/playtest`, `apps/lllab`) and typed WASM/contract packages (`packages/*`).

## Architecture

### Rust Workspace (`Cargo.toml`, `crates/lablife-*`)

All domain logic, simulation, ML inference/training, audience modeling, print rendering, and local research APIs live in Rust. Layer boundaries, zero-Burn isolation, pure-WASM isolation, and a strict **650-LOC file ceiling** across all production and `scripts/` files (zero legacy allowlists) are enforced by `pnpm lint:arch`.

- **Shared Neural & Core Domain:**
  - `crates/lablife-nn/` — Zero-Burn, `wasm32`-safe neural inference & search core: Accelerate/NEON/AVX2+FMA/scalar `linalg` (including 4×2 register-tiled `sgemm_batch_neon`), `FastLinear`/`FastLayerNorm`/`FastResBlock` with `f16`-range finiteness checks, `LLNN`/`LLRB` binary envelopes, `FeatureSchema`/`FeatureWriter`, Gumbel math + `LeafCache`, and SWA accumulator.
  - `crates/lablife-core/` — `#![forbid(unsafe_code)]` leaf domain crate (optional `ts` `ts-rs` feature): branded IDs (`Seed`, `ConfigKey`, `SpecHash`, `ModelId`, `EncoderHash`), canonical `Mulberry32`/`SplitMix64`/FNV-1a RNGs, generic deck generator (`DeckSpec` → `GeneratedDeck`), 16-variant `Power`, nested algebraic `RulesetSpec` + flat `RulesetConfig`, unversioned 23-axis catalog (`AxisId`), `GameReplay<A>`, canonical OKLCH/icon theme + CSS token generator, analytical micro-rounded `Card_N` geometry (`card_geometry.rs`), and `ModelManifest`.
  - `crates/lablife-codegen/` — CLI (`pnpm codegen` / `pnpm codegen:check`) generating all **6** `@lablife/contract` artifacts (`types.ts`, `cardGeometry.ts`, `themeCatalog.ts`, `axisCatalog.ts`, `rulesetFieldCatalog.ts`, `tokens.css`) from `lablife-core`.
- **Rules Engines & AI (Multiplayer & Solo):**
  - `crates/lablife-rules/` — `#![forbid(unsafe_code)]` 2P–6P rules engine: intra-tile portal graph (`graph/`), modular `engine/`, proptest invariants, and Sans-I/O `GameSession` + `GameEvent` + `GameReplay` round-tripping (`session.rs`).
  - `crates/lablife-ai/` — `#![forbid(unsafe_code)]`, `wasm32`-safe MP AI & simulation crate: Stage-1 heuristics, batch simulator, modular `encoder/{mod,state,candidates,action}`, `lablife-nn`-backed `fast_net`/`fast_net_io`/`fast_net_batch` (`MpRuleCache`), and algebraic `SearchStrategy { Direct, Puct, Gumbel }` MCTS.
  - `crates/lablife-solo/` — `#![forbid(unsafe_code)]` 4-mode solo rules engine (`TheOtherYou` / Twin Sightline, `ShadowHunt`, `UsurpersWake` / Auditor's Spotlight, `PatronTour` / The Grand Tour) sharing `lablife-rules::graph`, with zero-alloc `[u64; 2]` connectivity (`engine/connectivity.rs`) and modular `board/`, `config/`, `engine/`, and `modes/`.
  - `crates/lablife-solo-ai/` — `#![forbid(unsafe_code)]`, zero-Rayon, `wasm32`-safe Solo AI crate built on `lablife-nn` + `lablife-solo`: `LLNN`-only `SoloFastNet` + batched trunk/token `fast_net_batch`, cooperative `SoloSearchStepper` (`gumbel/batch.rs`), hoisted `SharedStateOutlook` (`encoder/`), `agents/`, and single-seed JSD/batch `eval/`.
- **Research, Audience, Jury & Print:**
  - `crates/lablife-audience/` — Zero-Burn, `#![forbid(unsafe_code)]` audience & BGG CQR v3 engine (`cqr/{specs,model,features,train}` + bit-exact `evaluate_cqr_mean_bgg` fast path, `coalition/`, `solo` + `compute_ppi_estimate`, `axes`).
  - `crates/lablife-lab/` — Zero-Burn, `#![forbid(unsafe_code)]` research engine: `RunMetadata` provenance, `atomic_io` (`atomic_write_with_tmp`), shutdown & WAL checkpoint lifecycle (`provenance`), `sqlx` SQLite WAL `SweepSqliteWriter`/`SweepSqliteReader` (`store/`), modular Bayesian surrogate & mixed-radix `CartesianSpace` (`surrogate/`), and `OnDemandSurrogateEngine` (`on_demand`).
  - `crates/lablife-jury/` — Zero-Burn, `#![forbid(unsafe_code)]` role-copy & icon jury (`lablife-jury` CLI: `eval-role`, `gen-roles`, `audit-icons`, `check-clearance`, `calibrate`): async `JudgeProvider` (`Anthropic`, `Gemini`, `Cli`, `Mock`), calibrated PPI++ Set-Fit scoring, generalized Bregman I-divergence deck health (`linguistics.rs`), analytical `Card_N` Role Hexagon clearance, and pure-Rust 32×32 rotational icon orthogonality auditor.
  - `crates/lablife-print/` — Zero-Burn, `#![forbid(unsafe_code)]` print-production pipeline (`lablife-print` CLI: `pack`, `draw`, `ship`, `style-guide`): deterministic 120-card honeycomb layout, 384-tile triangular lattice, unique 6-chip corner loop solver, spanning-tree maze-back generator, unified `Card_N` (`90,090 / 84,084`) SVG renderers, pure-Rust PNG encoder, and async The Game Crafter (`reqwest`) shipper.
- **Services, Edge & WASM:**
  - `crates/lablife-labd/` — Zero-Burn, `#![forbid(unsafe_code)]` local Axum (`0.8`) research API daemon & dev orchestrator (`lablife-labd serve` / `lablife-labd dev`): serves `/api/*` for `apps/lllab` with pre-serialized `Bytes` caches, `StatFileCache`, `spawn_blocking` + Rayon batch synthesis (`rules.rs`, `rules_tuner.rs`, `rules_synth.rs`), per-screen `liveSync` fingerprints (`manifest.rs`, `manifest_scan.rs` covering `~/.local/share/lablife/` and `data/audience/`), SQLite WAL `RoleJobManager` with clean `SIGTERM` process-group teardown, and built SPA static serving.
  - `crates/lablife-worker/` — Zero-Burn, `#![forbid(unsafe_code)]`, `wasm32`-ready Cloudflare Workers edge API (`wrangler.jsonc`, strict `workerd`-only `tsconfig.worker.json`, compiled `pkg/` WASM bundle exporting game/deck/model policy helpers, D1 `migrations/0001_initial.sql`, manifest-backed R2 immutable model delivery, `GameReplay` canonicalization & persistence, SQLite Durable Object `GameRoom` RPC + hibernatable WebSockets, and Playtest Static Assets).
  - `crates/lablife-wasm/` — `#![forbid(unsafe_code)]` `wasm-bindgen` bridge compiling `lablife-core` + `lablife-rules` + `lablife-ai` (never `lablife-solo`, never `reqwest`/`rustls`) into `packages/engine/dist-wasm/`, exposing incremental-event `WasmGameSession` and keyed `MODEL_SLOTS`.
- **GPU Trainers:**
  - `crates/lablife-train/` (`lablife-az` binary) — Burn `0.22.1` (`wgpu`/Metal GPU) 2P–6P AlphaZero trainer, `metal_eval/` (`shaders.metal`), self-play (`LLNN`/`LLRB`), unified `eval/tracker.rs` (`ArenaGameTracker`) & exact `sd_or_draw_rate` union scoring, `rules_lab/`, `bayes_worker/` (monotonic `wal_seq`), and `bayes_explorer/` (`PublishTracker`).
  - `crates/lablife-solo-train/` (`lablife-solo-az` binary) — Solo AlphaZero trainer (Metal GPU feature-gated behind `metal-train` so default builds run on Linux CI), Rayon-parallel JSD evaluation, cooperative batched self-play/eval, `LLNN`/`LLRB`, and default `--db` paths in `~/.local/share/lablife/`.

### TypeScript Packages & Web SPAs (`pnpm-workspace.yaml`)

- `packages/contract/` (`@lablife/contract`) — Pure leaf contract package: 6 Rust-generated artifacts under `src/generated/` plus compact preset+diff URL codec (`src/axes.ts`) and theme/geometry helpers.
- `packages/engine/` (`@lablife/engine`) — Thin typed facade over `dist-wasm/` plus Valibot theme/role/ruleset schemas, keyed model slot loading (`loadModelSlot`/`hasModelSlot`/`lastWeightLoadError`), headless simulator CLI (`src/cli.ts`), and `everystate` TLA+ trace recorder (`src/trace.ts`).
- `packages/ui/` (`@lablife/ui`) — Shared zero-WASM SolidJS 2 UI components published as raw JSX under the `"solid"` export condition (`<CardSvgGroup>`, `<CardSvg>`, `<CornerPentagon>`, Kobalte-backed `<Dialog>`, `<PowerPill>`, `<SeatDot>`, consuming `@lablife/contract/tokens.css`).
- `apps/playtest/` (`@lablife/playtest`) — SolidJS 2 + `@solidjs/router` v2 + Vite 8 + CSS Modules SVG tabletop SPA (`/` splash, `/settings`, `/play`, dev server `:4173`) with shareable Valibot-validated URL state, local dev Hono `/api/decks` + `/api/replays` SQLite boundary (`src/server/`), infinite hex pan/zoom/pinch, snapping placement, `GameReplay` persistence/export, human playtesting kits, single shared Web Worker AlphaZero tiers, and enforced V8 coverage (`apps/playtest/vitest.config.ts`).
- `apps/lllab/` (`@lablife/lllab`) — Pure Vite+ SolidJS 2 + `@solidjs/router` v2 + `@kobalte/core` + CSS Modules research SPA (`:4174`, zero Node server code) talking exclusively to `lablife-labd` (`:4175`) via `/api/*`: Overview (`/`), Rules & CRN Counterfactual Tuner (`/rules`), Progress & Sweep Designer (`/rules/progress`), Ablations (`/rules/ablations`), Solo (`/rules/solo`), Role Studio & Human Rater (`/roles/*`), Icon & Style Studio (`/style/*`), and Reports (`/reports/*`), with enforced V8 coverage (`apps/lllab/vitest.config.ts`).

### Data, Checkpoints, Specs & Docs

- `data/` — Git-tracked canonical content & manifests: `data/roles/base.json`, `data/themes/canonical.json`, `data/audience/bgg-cqr-runtime-model.json` (+ 20-case golden parity fixture `bgg-cqr-golden-parity.json`), and `data/models/manifest.toml` (SHA-256 enforced by `pnpm lint:arch`).
- `~/.local/share/lablife/` — Local runtime research data directory (untracked): `mp-sweep.sqlite`, `mp-state/`, `solo*.sqlite`, `audience/`, `lllab-jobs.sqlite`, `priority-requests.json`, and `archive/`.
- `checkpoints/` — Local trained checkpoints (untracked): `checkpoints/generalist-v12-clean/` and `checkpoints/solo-v7b/best.{llnn,bpk}`.
- `spec/` — Formal TLA+ specs (`PowerChains.tla`, `DeckExhaustion.tla`, `LabyrinthLife.tla`) verified by `everystate` and `packages/engine/src/everystate.test.ts`.
- `docs/` — [docs/ruleset-audit.md](docs/ruleset-audit.md), `docs/research/`, and historical design plans (`docs/plans/`).

## Hard Invariants

- **Checkpoint & encoder stability:** Never alter `encode_state_with_ctx` feature outputs (`crates/lablife-ai/src/encoder/state*.rs`), `MP_ENCODER_HASH` (`0xdadb_4720_b656_310e`), `SOLO_ENCODER_HASH` (`0xe2b9_57c3_8b25_e161`), or solo crowned `arch_idx` slots `{0, 1, 4, 7}` without a coordinated model retraining wave — `LLNN` loaders reject hash mismatches strictly.
- **Naming, safety & file ceilings:** Name Rust crates `lablife-<domain>` and TS packages `@lablife/<domain>`. Never introduce versioned `v<N>_*` Rust module names. Keep every production, `scripts/`, and non-spec `e2e/` file `<= 650` LOC. Every crate except `{lablife-nn, lablife-train}` must declare `#![forbid(unsafe_code)]`, every crate must inherit `[lints] workspace = true` and `publish.workspace = true` (`publish = false`), and all 16/16 crates enforce `expect_used = "deny"` and `panic = "deny"`.
- **Security & TLS:** Rust HTTP clients (`lablife-jury`, `lablife-print`, `lablife-labd`) use `reqwest 0.13` (`rustls-no-provider`) + `rustls 0.23` (`aws-lc-rs`, `prefer-post-quantum` / `X25519MLKEM768`). Non-Burn crates must remain transitively free of `ring`, `openssl-sys`, and `chrono` (enforced by `pnpm lint:arch` and `deny.toml`); `lablife-wasm` and `lablife-worker` remain 100% free of `reqwest` and `rustls`.
- **Formatting & local-first Git hooks:** Both Oxfmt (`vp check`) and `rustfmt` (`cargo fmt --all -- --check`, with `.git-blame-ignore-revs` ignoring the initial formatting sweep) are enforced locally by native Vite+ Git hooks (`.vite-hooks/{pre-commit,commit-msg,pre-push}`) — `pre-commit` runs fast staged checks (`vp staged`, `gitleaks`, `lint:arch`, staged `spec:check`, `actionlint`, `rustfmt`, `cargo machete`) and `pre-push` runs full path-aware local CI parity (`vp check`, `pnpm test`, `knip`, `worker:typecheck`/`types:check`, workspace/Metal/`wasm32` Clippy, `cargo-deny`, `cargo-machete`, `codegen:check`, and `cargo test --release --workspace`), leaving GitHub Actions as clean-room Linux/release assurance.
- **No remote Cloudflare mutations without confirmation:** Validate Worker changes locally via `pnpm worker:typecheck`, `pnpm worker:dry-run`, and `pnpm worker:test`.

## Commands

- `vp check` (or `pnpm type` / `pnpm lint` / `pnpm format:check`) — Oxfmt formatting, type-aware Oxlint (`lint/labyrinth-plugin.js`, `lint/boundaries.js`, `lint/solid2-plugin.js`), and TS 7 (`tsrs`) type-checking.
- `vp fmt` / `pnpm format` — Oxfmt formatting across TS/JS/CSS/JSON.
- `pnpm lint:arch` — Architectural guardrail check (Rust crate DAG, transitive WASM/zero-Burn/`ring`/`openssl-sys`/`chrono` isolation, `#![forbid(unsafe_code)]`, `[lints] workspace = true`, 650-LOC ceilings across production & `scripts/`, naming, zero hardcoded paths, zero bare-PID temp dirs, disallowed TS stack bans, `manifest.toml` SHA-256, `Dockerfile` parity).
- `pnpm knip` — Dead-file, unused-export, and unused-dependency check across the TypeScript workspace.
- `pnpm codegen` / `pnpm codegen:check` — Regenerate or drift-check all 6 `@lablife/contract` generated artifacts from `lablife-core`.
- `pnpm test` — Runs root Vitest + `@lablife/playtest` + `@lablife/lllab` suites with V8 coverage thresholds enforced.
- `pnpm check` — Runs `vp check && pnpm lint:arch && pnpm knip && vp test run && pnpm --filter @lablife/playtest test && pnpm --filter @lablife/lllab test`.
- `pnpm exec vp hooks status|enable|disable` — Manage native Vite+ Git hooks (`.vite-hooks/{pre-commit,commit-msg,pre-push}` + `vp staged` + `gitleaks`).
- `cargo fmt --all -- --check` — Verify Rust formatting across the workspace.
- `pnpm spec:check` — Runs native `everystate` TLA+ model checks on `spec/`.
- `pnpm wasm:build` — Compiles `crates/lablife-wasm` (`wasm32-unknown-unknown`, `+simd128`), runs `wasm-bindgen` + optional `wasm-opt -O3 --enable-simd`, and updates `packages/engine/dist-wasm/`.
- `pnpm worker:wasm:build` / `pnpm worker:typecheck` / `pnpm worker:build` / `pnpm worker:dry-run` / `pnpm worker:test` — Builds `crates/lablife-worker/pkg/`, type-checks production Worker code against strict `workerd`-only `tsconfig.worker.json`, runs `wrangler deploy --dry-run`, and executes local `workerd` integration tests (`scripts/worker-local/`).
- `pnpm dev` / `pnpm lllab` — Runs `lablife-labd dev` (local Axum API on `127.0.0.1:4175` + LLLab Vite SPA on `localhost:4174`).
- `pnpm lllab:build` / `pnpm lllab:e2e` — Builds LLLab SPA or runs Playwright smoke tests against compiled `lablife-labd`.
- `pnpm playtest` / `pnpm playtest:build` / `pnpm playtest:e2e` — Runs (`:4173`), builds, or Playwright-tests `apps/playtest`.
- `pnpm simulate` — Runs headless CLI AI balance simulations (`pnpm simulate -- --games 50 --players 3 --ai medium`).
- `cargo clippy --workspace --all-targets -- -D warnings` — Workspace Clippy check across all 16 crates (add `-p lablife-train -p lablife-solo-train --features metal-train` on macOS for Metal trainer code).
- `cargo test --release --workspace` — Runs release tests across all 16 Rust crates (add `-p lablife-train -p lablife-solo-train --features metal-train` for Metal trainer tests).
- `cargo run --release --bin lablife-az --features metal-train -- train|arena|sweep|bayes-explore` — 2P–6P Burn Metal GPU AlphaZero trainer, Arena, and Bayesian rule explorer (omit `--features metal-train` for CPU-only commands).
- `cargo run --release --bin lablife-solo-az --features metal-train -- train|diagnose|eval-nn|sweep|warmstart` — Solo AlphaZero trainer & evaluation CLI (omit `--features metal-train` for CPU-only commands).
- `cargo run --release --bin lablife-jury -- eval-role|gen-roles|audit-icons|check-clearance|calibrate` — Role/icon evaluation and PPI++ calibration CLI.
- `pnpm run:pack` / `pnpm run:draw` / `pnpm run:ship` / `pnpm run:style-guide` — Runs `lablife-print` card generation, SVG/PNG rendering, and The Game Crafter shipping.

## Hygiene Rules

- Use `pnpm` (v11 with explicit `allowBuilds` in `pnpm-workspace.yaml`) and Vite+ (`vp` — unifying Vite 8, Oxlint, Oxfmt, `tsrs`, and Vitest 5 in root `vite.config.ts`).
- Keep modules free of import-time side effects; place executable entrypoints in Rust binaries (`crates/*/src/main.rs`) or dedicated CLI files (`packages/engine/src/cli.ts`).
- Inject external dependencies (DB clients, RNG instances, HTTP/LLM providers, filesystem adapters) rather than mutating globals inside logic modules.
- Do not mutate function input arguments; keep inputs and outputs immutable and confine mutation to local state.
- Use `node:` prefixes for Node built-in imports.
- Prefer real in-memory SQLite (and RAII temp directories, never bare PID paths) over mocking database queries.
