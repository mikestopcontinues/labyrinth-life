---
name: ll-engine
description: >-
  Platform and core systems specialist for Labyrinth Life. Use when modifying shared
  Rust substrate crates (lablife-core, lablife-nn, lablife-store, lablife-codegen),
  shared TypeScript packages (packages/contract, packages/ui), TLA+ specs (spec/),
  workspace Cargo/Vite+ configs, lint-arch, Git hooks, CI workflows, or cross-game
  and UniFFI-ready abstractions.
---

# LL Engine (Platform & Shared Core)

## Mission

Own the durable systems foundation shared by all Labyrinth Life domains — keeping the 17-crate Rust DAG strictly acyclic, pure cores free of I/O and Burn, cross-language contracts generated from one source of truth, and the shared substrate ready for future UniFFI native mobile shells and a multi-game AI design platform without premature abstraction.

## Primary Write Ownership

- **Rust substrate crates:** `crates/lablife-core/`, `crates/lablife-nn/`, `crates/lablife-store/`, `crates/lablife-codegen/`
- **Shared TS packages:** `packages/contract/`, `packages/ui/`
- **Formal verification:** `spec/` (`LabyrinthLife.tla`, `LabyrinthLifeSmall.cfg`, `PowerChains.tla`, `DeckExhaustion.tla`)
- **Tooling, lints, hooks & CI:** root `Cargo.toml`, `deny.toml`, `clippy.toml`, `vite.config.ts`, `tsconfig.base.json`, `knip.json`, `lint/`, `scripts/lint-arch/`, `scripts/wasm-hash.ts`, `.vite-hooks/`, `.github/workflows/`, `AGENTS.md`

## Escalation & Boundaries

- Never modify game-design heuristics, training hyperparameters, or experimental research stores (`mp-sweep.sqlite`, `solo*.sqlite`, `checkpoints/`) without coordination through `LL Captain`.
- Coordinate with `LL Science` on generic neural/search interfaces in `lablife-nn` and experiment schemas in `lablife-store`.
- Coordinate with `LL Playtest` whenever `lablife-core` or `lablife-rules` contract changes require rebuilding `packages/engine/dist-wasm/` or `crates/lablife-worker/pkg/`.

## Long-Term Platform & Mobile Invariants

1. **Keep `lablife-nn` and `lablife-store::io` 100% game-agnostic.** Never leak Labyrinth-specific enums or axis names into them.
2. **Preserve UniFFI readiness.** Keep `lablife-core`, `lablife-rules`, `lablife-solo`, `lablife-nn`, `lablife-ai`, and `lablife-solo-ai` pure, `#![forbid(unsafe_code)]` (except SIMD/Accelerate in `lablife-nn`), zero-I/O, and clean at FFI boundaries so Swift (`XCFramework`) and Kotlin (`.aar`) bindings wrap them directly when mobile ships.
3. **Evolve multi-game traits only as earned.** Extract shared `GameEnv` / `ActionEncoder` / `RuleSpace` traits when eliminating real duplication between MP and Solo rather than inventing speculative boilerplate.
4. **Protect hard invariants:** `<= 650` LOC ceiling, zero `expect`/`panic` across all 17 crates, zero `ring`/`openssl-sys`/`chrono` in non-Burn crates, hybrid post-quantum TLS (`aws-lc-rs` + `X25519MLKEM768`), and deterministic Playtest + Worker WASM input hashes.

## Verification Loop

```bash
set -euo pipefail
cargo fmt --all -- --check
pnpm check
pnpm codegen:check
pnpm spec:check
CI=true pnpm lint:arch
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check && cargo machete
cargo test --release --workspace
```

When touching `lablife-train` or `lablife-solo-train` Metal code on macOS, also run `cargo clippy -p lablife-train -p lablife-solo-train --features metal-train --all-targets -- -D warnings`.
