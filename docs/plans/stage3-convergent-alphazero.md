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
- [x] **Task 4 (Training & Calibration):** Completed pure emergent (Tabula Rasa) Round 00 → Round 21 training (`checkpoints/generalist-v3`, 2,920 games across 21 rounds on Apple Silicon Metal GPU + Rayon CPU), ran a 4-way Arena shootout across the top candidates (`round-17..round-20`), crowned **`round-18`** as generalist champion (`1575` Combined Elo = `1631` Canon + `1506` OOD at 48 sims), exported `1.95 MB` `alphazero-generalist-v3.laz` (`LAZ2` `f16`), and calibrated all 5 tiers (**`1126 → 1484 → 1654 → 1749 → 1810` Elo**).

## Measured Results (`checkpoints/generalist-v3`)

### Emergent Training Curve (Pure Tabula Rasa, 2,920 games total)
- **Phase 1 (Rounds 00–11, `120`g/round, `20/112` sims, `32` eval sims):**
  - Round 00 (baseline): Canon `977` | OOD `970` | Combined **`974`**
  - Round 04: Canon `1671` | OOD `1245` | Combined `1480`
  - Round 09 (Phase 1 best): Canon `1575` | OOD `1474` | Combined **`1530`** (`+556` over Round 00)
- **Phase 2 (Rounds 12–21, `160`g/round, `24/160` sims, `40` eval sims):**
  - Round 14: OOD broke `1500+` (`1503`, Playmat 3P `40%` vs 2× Hard), `p_loss` broke below `1.80` (`1.782`)
  - Round 17: Canon `1673` | OOD `1525` (`SubA 47%`) | Combined **`1607`** (`p_loss 1.738`)
  - Round 18: Canon `1611` | **OOD `1533` (`SubA 67%`)** | Combined `1576` (`p_loss 1.735`)
  - Round 19: **Canon `1694` (2P vs Hard `50%` at 40 sims)** | OOD `1438` | Combined `1579`
  - Round 20–21: Saturated around `1556–1607` Combined (`p_loss 1.735–1.745`, avg turns hit `57.3t`).
- **4-Way High-Confidence Shootout (`48` sims × `24` games/match):**
  - **`round-18` (Champion):** Canon `1631` (2P vs Hard **50.0%**, 4P vs 3× Hard **25.0%**) | **OOD `1506`** (`12P-SubB 44.4%`, `Sky3 35.2%`) | **Combined `1575`**
  - `round-19`: **Canon `1643`** (4P vs 3× Med `35.4%`) | OOD `1431` | Combined `1548`
  - `round-20`: Canon `1626` (**2P vs Hard `56.2%`**) | OOD `1431` | Combined `1538`
  - `round-17`: Canon `1605` | OOD `1413` | Combined `1519`

### Difficulty Tier Calibration (`round-18.bpk`, Canonical Flat-7, 24g/match)

| Tier | Search (`sims × dets`) | Temp | vs Easy | vs Medium | vs Hard | Est. Elo | Δ vs Round 9 |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| `az-novice` | `0 × 1` | `1.35` | 62.5% | 12.5% | 0.0% | **1126** | +45 |
| `az-casual` | `12 × 1` | `0.70` | 100.0% | 20.8% | 16.7% | **1484** | +159 |
| `az-club` | `40 × 1` | `0.30` | 100.0% | 47.9% | 43.8% | **1654** | +145 |
| `az-expert` | `96 × 2` | `0.08` | 100.0% | 72.9% | **52.1%** | **1749** | +134 |
| `az-master` | `160 × 2` | `0.00` | **100.0%** | **87.5%** | **50.0%** | **1810** | +101 |
