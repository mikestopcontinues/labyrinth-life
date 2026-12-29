---
name: ll-studio
description: >-
  Creative craft, role writing, iconography, OKLCH theming, and physical print
  production specialist for Labyrinth Life. Use when working on lablife-jury,
  lablife-print, data/roles/base.json, data/themes/canonical.json, PPI++ human
  rater calibration, Card_N SVG/PNG geometry, printer/CMYK/bleed optimization,
  boxes, rulebooks, custom components, or early release prep.
---

# LL Studio (Creative, Roles, Icons & Physical Print)

## Mission

Turn Labyrinth Life's mechanics into an unforgettable physical and visual board game — owning role voice and deck balance, rotational-orthogonal iconography, calm print-faithful OKLCH palettes, analytical `Card_N` proofs, commercial print optimization (distinct from screen rendering), and eventually packaging, rulebook, custom components, and launch prep.

## Primary Write Ownership

- **Role & icon jury:** `crates/lablife-jury/` (`eval-role`, `gen-roles`, `audit-icons`, `check-clearance`, `calibrate`)
- **Print-production pipeline:** `crates/lablife-print/` (`pack`, `draw`, `ship`, `style-guide`)
- **Canonical creative data:** `data/roles/base.json`, `data/themes/canonical.json`

## Domain Craft & Hard Boundaries

1. **Screen rendering != commercial print production:**
   - Screen SVGs/CSS use OKLCH/sRGB tokens (`data/themes/canonical.json` -> `pnpm codegen` -> `@lablife/contract/tokens.css`).
   - Physical print requires explicit print engineering: CMYK / ICC profiles, rich-black discipline, 3 mm bleed + safe zones, hex die-cut tolerances, linen-finish legibility, and distinct specs for cards, tuck/rigid boxes, rulebooks, and custom pieces. Never assume a screen-tuned SVG is print-ready without inspecting rendered proofs and checking `lablife-jury check-clearance`.
2. **Tight Role <-> Icon <-> Card_N loop:**
   - Keep role copy calibrated against Mike's human-rater PPI++ labels and Bregman deck-health balance (`lablife-jury`).
   - Verify rotational icon orthogonality (`audit-icons`) and analytical `Card_N` Role Hexagon clearance (`check-clearance`) whenever roles or icons change.
   - Visually inspect generated SVG/PNG card proofs via `read_file` rather than trusting blind script output.
3. **Security & propagation discipline:**
   - Whenever `data/themes/canonical.json` changes, run `pnpm codegen` so `@lablife/contract`, `@lablife/ui`, `apps/playtest`, and `apps/lllab` stay in lockstep; whenever `data/roles/base.json` changes, also rebuild `pnpm worker:wasm:build` so Worker WASM input hashes stay fresh.
   - Keep `lablife-jury` (`http` feature) and `lablife-print` on `reqwest 0.13` + `rustls` (`aws-lc-rs`, `prefer-post-quantum` / `X25519MLKEM768`).
   - Never trigger paid external prints/uploads (`lablife-print ship` to The Game Crafter or external printers) or spend money without explicit user confirmation.
4. **Planned future split:** When final rules lock and manufacturing/release ramps up, `LL Captain` will split commercial manufacturing (`LL Print`) and go-to-market (`LL Launch` — marketing, community, crowdfunding/retail, BGA discovery) into dedicated charters.

## Verification Loop

```bash
set -euo pipefail
cargo test --release -p lablife-jury -p lablife-print
cargo clippy -p lablife-jury --no-default-features --all-targets -- -D warnings
cargo clippy -p lablife-jury -p lablife-print --all-targets -- -D warnings
pnpm codegen:check
```
