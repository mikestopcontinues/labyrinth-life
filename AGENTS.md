# Labyrinth Life

Procedurally generated hexagonal board game card generator built with TypeScript, Drizzle ORM (SQLite/libSQL), Honeycomb Grid, SVG.js, Chroma.js, Valibot, and Sharp.

## Architecture

- `src/db/` — SQLite schema (`schema.ts`), domain constants (`constants.ts`), hex compass helpers (`compass.ts`), and lazy/injectable DB client (`client.ts`).
- `src/utils/` — Pure utility modules (`rambo.ts`, `random.ts`, `weighted.ts`, `bitmask.ts`, `grid.ts`, `cli.ts`).
- `src/game/` — Game-side card valuation (`getCardValue.ts`), indexed min-heap (`indexedMinHeap.ts`), and balanced role/loop pairing (`pairGameCardRoles.ts`, `pairGameCardModels.ts`).
- `src/maze/` — Hex layout grids (`layoutGrid.ts`), tile direction math, chip-loop uniqueness registry (`chipLoopRegistry.ts`), and spanning-tree maze generator (`mazeGrid.ts`).
- `src/model/` — In-memory pack projection (`packData.ts`, `packCardData.ts`) and DB loader (`readPackData.ts`).
- `src/commands/` — Executable pipeline stages:
  - `seed/` — Seeds canonical spins, colors, powers, roles, tiles, cards, chips, and honeycomb layout.
  - `pack/` — Generates a unique maze instance and balanced 120-card pack.
  - `draw/` — Renders style guide + 120 game SVGs + 120 maze SVGs.
  - `ship/` — Rasterizes SVGs to PNG and uploads a deck to The Game Crafter API.
  - `*.sh.ts` — Thin CLI entrypoints; library modules must have no import-time side effects.
- `packages/engine/` (`@labyrinth-life/engine`) — Headless, deterministic Labyrinth Life rules engine (`engine.ts`, `graph.ts`, `hex.ts`, `deck.ts`), configurable `RulesetConfig` variants (`ruleset.ts`), 3-tier AI (`ai.ts`), batch balance simulator (`simulate.ts`), and `everystate` trace recorder (`trace.ts`).
- `apps/playtest/` (`@labyrinth-life/playtest`) — Interactive SolidJS 2 + Vite 8 + scoped native CSS SVG playtest UI with Google-Maps-style infinite hex pan/zoom/pinch, snapping card placement, scorekeeper, and Balance Lab.
- `spec/` — Formal TLA+ specs (`PowerChains.tla`, `DeckExhaustion.tla`, `LabyrinthLife.tla`) checked by `everystate` (exhaustive model checks + `everystate conform` trace verification).
- `docs/ruleset-audit.md` — Ruleset gaps found via `everystate` and baseline balance telemetry.

## Commands

- `pnpm type` — TypeScript typecheck across root, `packages/engine`, and `apps/playtest`.
- `pnpm lint` — Type-aware Oxlint check (`oxlint --type-aware src packages/engine/src`).
- `pnpm format` / `pnpm format:check` — Oxfmt formatting (`oxfmt`).
- `pnpm test` — Vitest suite (including `everystate` TLA+ tests) with V8 coverage thresholds (85%).
- `pnpm check` — Runs `type`, `lint`, `format:check`, and `test`.
- `pnpm playtest` / `pnpm playtest:build` — Run or build the SolidJS 2 SVG playtest UI (`http://localhost:4173`).
- `pnpm simulate` — Run headless CLI AI balance simulations (`pnpm simulate -- --games 50 --players 3 --ai medium`).
- `pnpm spec:check` — Run native `everystate` TLA+ model checks on `spec/`.
- `pnpm run:seed` / `pnpm run:pack` / `pnpm run:draw` / `pnpm run:ship` — Run card-generator pipeline stages.

## Hygiene Rules

- Use `pnpm`, `oxlint` (`--type-aware`), `oxfmt`, and `vitest`.
- Keep modules free of import-time side effects; CLI entrypoints live only in `src/commands/*.sh.ts`.
- Inject external dependencies (DB clients, RNG instances, filesystem/HTTP adapters) rather than reading globals or mutating singletons inside logic modules.
- Do not mutate function input arguments; keep inputs and outputs immutable and confine mutation to local state.
- Use `node:` prefixes for Node built-in imports.
- Prefer real in-memory SQLite (`createTestDb` in `src/db/testDb.mock.ts`) over mocking Drizzle queries.
