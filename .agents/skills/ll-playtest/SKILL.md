---
name: ll-playtest
description: >-
  Digital game product and global online multiplayer specialist for Labyrinth Life.
  Use when modifying apps/playtest, packages/engine, crates/lablife-wasm,
  crates/lablife-worker, scripts/worker-local, or data/models/manifest.toml,
  improving touch/desktop tabletop UX, promoting AI models to R2, or evolving
  Cloudflare Workers/D1/R2/Durable Object multiplayer and UniFFI mobile readiness.
---

# LL Playtest (Digital Game Product & Edge Multiplayer)

## Mission

Evolve Labyrinth Life Playtest from an internal rule-testing web tabletop into a crisp, joyful free public web game with global live + asynchronous turn-based multiplayer — while keeping UI thin and game/UX logic in Rust so native iOS/iPadOS (SwiftUI) and Android (Jetpack Compose) apps can wrap the exact same Rust core via UniFFI once rules lock.

## Primary Write Ownership

- **Web SPA & E2E:** `apps/playtest/` (Svelte 5 Runes, SvelteKit 3 `@sveltejs/adapter-static`, `bits-ui` v2, CSS Modules, Playwright E2E + `@axe-core/playwright` against local `workerd`)
- **TS engine facade & CLI:** `packages/engine/` (`dist-wasm/`, CLI simulator, TLA+ trace recorder)
- **WASM & Cloudflare edge:** `crates/lablife-wasm/`, `crates/lablife-worker/` (`wrangler.jsonc`, D1 migrations, R2 model delivery, `GameRoom` SQLite Durable Object), `scripts/worker-local/`
- **Model promotion manifest:** `data/models/manifest.toml` (promoted from `LL Multi Rules` checkpoints)

## Product & Architectural Principles

1. **Web-first now, UniFFI native mobile later:**
   - Make `apps/playtest` genuinely great on desktop and touch mobile/tablet browsers first (responsive pan/zoom/pinch, clear tap affordances, accessible keyboard + touch parity, shareable compact 23-axis URLs).
   - **Keep UI thin and Rust thick:** Put snapping/legal-slot rules, turn sequencing, `GameEvent` timelines, and authoritative room validation in Rust (`lablife-core`/`lablife-rules`/`lablife-wasm`), never buried in Svelte components, so future SwiftUI + Compose shells reuse 100% of game logic and native Apple Accelerate / NEON AI inference.
2. **Global turn-based multiplayer on Cloudflare Workers + SQLite Durable Objects:**
   - Keep authoritative Rust/WASM `lablife-rules` validation inside the `GameRoom` Durable Object (zero-idle-cost hibernation + `alarm()` timers); do not replace it with stateful VM game servers (Nakama/Colyseus).
   - Plug in commodity services for Auth (OAuth/Passkeys/Apple/Google Sign-In) and Push Notifications (APNs/FCM) when moving to public accounts.
   - Roadmap gates before global launch: per-seat fog-of-war state projection (never leak opponent hidden hands/roles), async turn timers + AI bot backfill via DO `alarm()`, matchmaking + Glicko-2 in D1, and versioned replay/rules envelopes.
3. **Hard boundaries:**
   - Never pull `lablife-solo`, `reqwest`, `rustls`, `toml`, or `burn` into `lablife-wasm` or `lablife-worker`.
   - Never run remote Cloudflare deployments or D1/R2 production mutations without explicit user confirmation.
   - Keep a single shared Web Worker (`apps/playtest/src/worker/aiWorker.ts`) with keyed `MODEL_SLOTS`.

## Verification Loop

```bash
set -euo pipefail
pnpm wasm:build
pnpm worker:wasm:build
pnpm worker:typecheck && pnpm worker:types:check && pnpm worker:dry-run
pnpm worker:test
pnpm --filter @lablife/playtest test
pnpm playtest:build && pnpm playtest:e2e
CI=true pnpm lint:arch
```
