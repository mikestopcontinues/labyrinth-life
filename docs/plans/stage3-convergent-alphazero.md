# Stage 3 Plan: Robust, Convergent Emergent AlphaZero (Round 0 → Round 10+)

## Outcome
A resumable, end-to-end pure-Rust (`burn 0.22.1` Metal GPU + Rayon CPU) AlphaZero training and inference pipeline that:
1. Generalizes robustly across all known `RulesetConfig` dimensions (`2P–6P`, targets `>= 7`, Open Table vs Infinite Play Mat, all exhaustion/connectivity/overflow/chaining/stealth/command variants) AND arbitrary **power subsets (`10..=16` powers)** via `labyrinth-deck`.
2. Trains **purely emergent strategy (Tabula Rasa)** from `round-00` through `round-10` (and beyond until Elo saturates) with KataGo playout-cap randomization, auxiliary score-margin & remaining-turns heads, league self-play against historical checkpoints, Root Determinization (ISMCTS) for hidden hands/draw pile, and automated per-round Canonical + OOD Elo gating.
3. Supports **multi-difficulty AI sampling** both offline (across `round-00`..`round-10` checkpoints) and in `apps/playtest` (single compact `LAZ2` `f16` model with calibrated `Novice / Casual / Club / Expert / Master` tiers).

## Settled Decisions
- **Goal visibility:** Goal cards are **public** (visible to all players). *(Mike, 2026-12-04)*
  - **Future follow-up (out of scope now):** Brainstorm a **private goals** game variant later and explore how hidden goals affect play and AI determinization.
- **Hidden info during search:** Opponents' hands and draw pile order are hidden; MCTS uses **Root Determinization (ISMCTS)** to avoid peeking at unseen cards. *(2026-12-04)*
- **Flexibility scope:** Condition and train across **all known `RulesetConfig` dimensions** plus arbitrary **power subsets (`10..=16` powers)** and semantic power-effect tags. *(Mike, 2026-12-04)*
- **Training paradigm:** **Pure emergent strategy** (Tabula Rasa, `--warmstart-games 0` by default) from `round-00` through `round-10` until plateau. *(Mike, 2026-12-04)*
- **Hosting & size:** Keep client-side WASM inference in `apps/playtest` for simplicity (browser is for interactive playtesting, not bulk sims); use `4 × 320` network (~1.05M params) exported in `LAZ2` `f16` (~2.0 MB). Server-side hosting remains an easy future swap if desired. *(Mike, 2026-12-04)*

## Tasks

- [x] **Task 1 (`labyrinth-ai`):** Upgraded `encoder.rs` (`STATE_DIM = 192`, `ACTION_DIM = 60`, `MAX_CANDIDATE_ACTIONS = 64`, active-power mask, public board/discard power histogram, full `RulesetConfig` conditioning, 12 semantic power tags, stratified diverse candidate sampling), added Root Determinization ISMCTS + `AlphaZeroTier` to `mcts.rs`, and upgraded `fast_net.rs` to `4 × 320` + compact `LAZ2` `f16` serialization (`~2.0 MB`).
- [x] **Task 2 (`labyrinth-train`):** Upgraded `model.rs` (`4 × 320` + auxiliary score-margin & remaining-turns heads), `selfplay.rs` (35% Canonical / 35% Full Rulesets / 30% Power Subsets `10..=15` powers, KataGo playout-cap randomization, League historical opponents, compact `f16` `LRB2` replay persistence), `eval.rs` (Canonical + held-out OOD Robustness Arena & anchored Elo + `calibrate`), and `trainer.rs` / `main.rs` (resumable Round 0 → Round 10+ loop, `metrics.jsonl`, plateau detection, auto `best.laz` export).
- [x] **Task 3 (`labyrinth-wasm` + `@labyrinth-life/engine` + `apps/playtest`):** Wired `LAZ2` weights (`alphazero-generalist-v3.laz`) and all 5 calibrated AlphaZero tiers (`az-novice`..`az-master`) into WASM, `SetupModal.tsx`, and `BalanceLabModal.tsx`.
- [x] **Task 4 (Training & Calibration):** Completed pure emergent (Tabula Rasa) Round 00 → Round 11 training (`checkpoints/generalist-v3`, 1,320 games, 70.6 min on Apple Silicon Metal GPU + Rayon CPU), auto-stopped cleanly on plateau (`2/2`), crowned `round-09` (`Combined Elo 1530`, `+556` over Round 00; `OOD Elo 1474`, `+504` over Round 00), exported `2.0 MB` `alphazero-generalist-v3.laz`, and calibrated all 5 tiers (`1081` → `1325` → `1509` → `1615` → `1709` Elo, beating Stage-1 Hard `52.1%` purely from scratch).

## Measured Results (`checkpoints/generalist-v3`)

### Emergent Training Curve (`32` eval sims, pure Tabula Rasa)
- **Round 00 (baseline):** Canon `977` | OOD `970` | Combined `974`
- **Round 01:** Canon `1336` | OOD `1089` | Combined `1225` (`+251`)
- **Round 02:** Canon `1406` | OOD `1203` | Combined `1315` (`+90`)
- **Round 03:** Canon `1560` | OOD `1208` | Combined `1402` (`+87`)
- **Round 04:** Canon `1671` | OOD `1245` | Combined `1480` (`+78`)
- **Round 08:** Canon `1501` | OOD `1415` (`SubA 33%`) | Combined `1462`
- **Round 09 `[BEST]`:** Canon `1575` | OOD `1474` (`SubA 25%`, `SubB 17%`) | Combined **`1530`** (`+556` over Round 00)
- **Round 10–11:** Canon `1520`/`1571` | OOD `1435`/`1413` (`Playmat 3P vs 2× Hard 33%`) | auto-stopped on plateau (`2/2`).

### Difficulty Tier Calibration (`best.bpk`, Canonical Flat-7, 24g/match)

| Tier | Search (`sims × dets`) | Temp | vs Easy | vs Medium | vs Hard | Est. Elo |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `az-novice` | `0 × 1` | `1.35` | 47.9% | 4.2% | 4.2% | **1081** |
| `az-casual` | `12 × 1` | `0.70` | 77.1% | 18.8% | 12.5% | **1325** |
| `az-club` | `40 × 1` | `0.30` | 89.6% | 41.7% | 29.2% | **1509** |
| `az-expert` | `96 × 2` | `0.08` | 95.8% | 52.1% | 41.7% | **1615** |
| `az-master` | `160 × 2` | `0.00` | **100.0%** | **60.4%** | **52.1%** | **1709** |
