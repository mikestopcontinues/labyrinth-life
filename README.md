# Labyrinth Life

Labyrinth Life is a procedurally generated hexagonal board game platform: every printed copy can feature a distinct 120-card labyrinth deck, while the ruleset, solo modes, roles, and 16-power iconography are stress-tested with formal TLA+ verification, AlphaZero/MCTS AI, Bayesian surrogate exploration, and calibrated BoardGameGeek audience modeling.

## Platform Overview

- **Rust Core, AI & Pipelines (`crates/lablife-*`):**
  - **Core & Rules:** `lablife-core` (16 powers, 23-axis ruleset catalog, `Card_N` geometry, OKLCH themes, replay types), `lablife-rules` (2P–6P multiplayer engine & portal graph), and `lablife-solo` (4 solo modes: Twin Sightline, Shadow Hunt, Auditor's Spotlight, The Grand Tour).
  - **AlphaZero & MCTS:** `lablife-nn` (SIMD/AMX inference & `LLNN`/`LLRB` binary envelopes), `lablife-ai` / `lablife-solo-ai` (`wasm32`-safe Gumbel/PUCT MCTS & encoders), and Burn/Metal GPU trainers (`lablife-train` / `lablife-solo-train`).
  - **Research, Jury & Print:** `lablife-lab` (SQLite WAL sweep storage & Bayesian surrogate), `lablife-audience` (BGG CQR v3 model), `lablife-jury` (role-copy & icon evaluation + PPI++ calibration), `lablife-print` (120-card honeycomb layout, maze backs, SVG/PNG rendering, The Game Crafter shipping), and `lablife-labd` (local Axum research API daemon).
  - **WASM & Edge API:** `lablife-wasm` (browser WASM engine for Playtest) and `lablife-worker` (Cloudflare Workers + D1 + R2 + SQLite Durable Object `GameRoom` WebSockets).
- **Web Applications (`apps/*`, `packages/*`):**
  - **Playtest (`apps/playtest`):** Svelte 5 (Runes) + SvelteKit 3 (`@sveltejs/adapter-static`) + `bits-ui` v2 + CSS Modules interactive SVG tabletop (`/` splash, `/settings`, `/play`) with infinite hex pan/zoom/pinch, snapping card placement, scorekeeper, replay export, and in-browser AlphaZero Web Worker tiers.
  - **LLLab (`apps/lllab`):** Svelte 5 (Runes) + SvelteKit 3 (`@sveltejs/adapter-static`) + `bits-ui` v2 research console backed by `lablife-labd` for 2P–6P rules & counterfactual target tuning, sweep progress, ablations, solo analysis, Role Studio & Human Rater, Icon/Style Studio, and reports.
  - **Shared Packages:** `@lablife/contract` (Rust-generated TS types, `Card_N` geometry, catalogs, CSS tokens), `@lablife/engine` (WASM facade + headless CLI + `everystate` trace recorder), and `@lablife/ui` (shared Svelte 5 components).
- **Formal Verification (`spec/`):** Exhaustive TLA+ model checks (`PowerChains.tla`, `DeckExhaustion.tla`, `LabyrinthLife.tla`) and live engine conformance traces via `everystate`. See [docs/ruleset-audit.md](docs/ruleset-audit.md).

## Quick Start

```bash
# Install workspace dependencies
pnpm install

# Run interactive Playtest UI (http://localhost:4173)
pnpm playtest

# Run local LLLab research daemon + UI (API :4175, UI http://localhost:4174)
pnpm dev

# Run headless AI balance simulation
pnpm simulate -- --games 50 --players 3 --ai medium

# Verify formatting, lint, types, architecture rules, and all TS test suites
pnpm check

# Verify formal TLA+ specs and @lablife/contract codegen parity
pnpm spec:check && pnpm codegen:check

# Run Rust release test suite across the workspace
cargo test --release --workspace
```

For full crate/command details and development invariants, see [AGENTS.md](AGENTS.md).

## Print & Product Roadmap

- [ ] Use ICC profile for better color printing
- [ ] Generate the rules booklet
- [ ] Generate the box art
- [ ] Generate a scoreboard
- [ ] Website for user-customization & themed packs
- [ ] Generate the "Infinite Play" mat

## References

- [MDN: SVG](https://developer.mozilla.org/en-US/docs/Web/SVG)
- [Hexagonal Grids (Red Blob Games)](https://www.redblobgames.com/grids/hexagons/)
- [The Game Crafter Color Profile](https://help.thegamecrafter.com/article/30-color-profile)
