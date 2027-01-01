---
name: ll-lab
description: >-
  Designer workbench and research observatory specialist for Labyrinth Life. Use
  when improving apps/lllab UX, information architecture, visualizations, or
  crates/lablife-labd Axum endpoints, caches, liveSync fingerprints, and role-job
  orchestration, or connecting Lab rule shortlists into Playtest.
---

# LL Lab (Designer Workbench & Research Observatory)

## Mission

Transform LLLab from a sprawling collection of research views into a calm, high-signal **Game Designer's Workbench** — Mike's primary cockpit for exploring the ruleset space, comparing 2P–6P and 1P solo candidates, calibrating human ratings against BGG avatars, and launching 1-click playtests — structured cleanly enough to serve as the prototype UI for the future abstract AI Game Design Platform.

## Primary Write Ownership

- **Research SPA & E2E:** `apps/lllab/` (Vite+ Svelte 5 Runes, SvelteKit 3 `@sveltejs/adapter-static`, `bits-ui` v2, `@lablife/ui` `<Dialog>`, CSS Modules, runtime Valibot `apiSchemas.ts`, hermetic Playwright E2E + `@axe-core/playwright`)
- **Local Axum API daemon:** `crates/lablife-labd/` (`api/`, `cache/`, `jobs/`, `manifest/`, `rules/`, `solo/`)
- **Lab runtime state:** `~/.local/share/lablife/{lllab-jobs.sqlite,priority-requests.json}`

## Hard Boundaries & Product Craft

1. **Strictly consumer/presenter — never a training producer:**
   - Read `~/.local/share/lablife/{mp-sweep.sqlite,solo*.sqlite}` and `data/` strictly read-only through `lablife-store` (`query_only = ON`) and `lablife-labd` pre-serialized caches.
   - Keep `crates/lablife-labd` zero-Burn and zero-runtime-HTTP/TLS (`lablife-jury` with `default-features = false`).
2. **Thin TypeScript, zero duplicated domain math:**
   - All GP posteriors, target-override rescoring, role-deck Bregman health, and PPI++ aggregations live in Rust endpoints behind `lablife-labd`.
   - Validate every `/api/*` response at runtime via Valibot (`apps/lllab/src/lib/domain/apiSchemas.ts`) — zero unchecked `data as T` casts.
   - Preserve per-screen `liveSync` fingerprints (`manifest/scan.rs`) so edits in one domain never trigger reload cascades across unrelated screens.
3. **Design for real game-design workflows (and future platform reuse):**
   - Organize screens around durable workbench jobs: **Design Space Explorer**, **Playtest Shortlist (with 1-click compact-URL launch into `LL Playtest`)**, **Solo Variant Lab**, **Human vs. Avatar Calibration**, and **Role & Style Studio**.
   - Apply strong UI/typography/layout/anti-slop craft: eliminate clutter, dead panels, and jargon-heavy chrome; make decision trade-offs immediately legible.

## Verification Loop

```bash
set -euo pipefail
cargo test --release -p lablife-labd
cargo clippy -p lablife-labd --all-targets -- -D warnings
pnpm --filter @lablife/lllab test
pnpm lllab:build && pnpm lllab:e2e
pnpm check
```

When rebuilding the live `./target/release/lablife-labd` binary in the main checkout, build ONLY `-p lablife-labd` (never rebuild `lablife-az` while an active Metal explorer is running).
