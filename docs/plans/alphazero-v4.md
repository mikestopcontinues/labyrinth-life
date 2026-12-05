# AlphaZero v4 Generalist — Plan & Final Results

## Goal
Build a right-sized, convergent generalist AlphaZero v4 model (`LAZ3`, `6×512` Pre-LN ResNet + 4-Head Action-Set Self-Attention, `6.91 MB` `f16`) spanning the full capability spectrum (`Novice → Casual → Club → Expert → Master → Oracle`) across all 2P–6P player counts and Mike's full ruleset-variation space — so we can stop iterating on AI training and shift focus to game balance & fun.

## Extended Ruleset Dimensions (`labyrinth-rules` + `packages/engine` + `apps/playtest`)
- **Turn action ordering (`TurnOrderMode`):** `MoveThenPlay` (canonical), `PlayThenMove`, `ChoicePerTurn` (active player chooses Move-first or Play-first each turn).
- **Board modification & placement scope (`BoardModifyScope`):** `AnyBoard`, `AdjacentToAnyPlayer`, `AdjacentToSelf`.
- **Avatar cards (`avatar_single_power_goal`, `avatar_ability_charges`):** Single-power goals + one-time active `AvatarAbility` (`QuickStep`, `FreeReorient`, `CycleHand`, `Ward`).
- **Scoring & power variants:** `match_points`, `mismatch_points`, `dead_end_penalty`, `void_points`, `steps_per_move` (3–6), `gusto_steps`/`command_steps` (3–6), `initial_hand_size` (3–6), `luck_draw_count` (2–5), `sabotage_cooldown_turns` (0–2), arbitrary 8–16 power decks & low-sabotage subsets.

## Key Engineering & Research Iterations
1. **Engine & Inference Speed (`5.0×` FastNet / `3.5×` MCTS speedup):**
   - O(1) `validate_single_placement`, O(1) `!stack_mode` connectivity theorem, zero-alloc `SingleComponent` BFS, and pre-filtered power cloning.
   - Iterated `FastNet` `6×512 + 4H Attention (d=128)`: scalar `2,199µs` → ARM64 NEON `737µs` → Apple AMX `Accelerate` (`cblas_sgemm`/`cblas_sgemv`) **`436µs`** (`64-sim MCTS` dropped `64.7ms → 17.6ms`), with Burn Metal GPU ↔ AMX `FastNet` ↔ `LAZ3 f16` parity `< 1e-4` (f32) / `< 2e-2` (f16).
2. **Diagnostic-Driven RL Breakthroughs (caught via parallel checkpoint testing):**
   - **Gumbel-16 Policy Stagnation → FPU-PUCT + KataGo Policy Pruning:** On `K=40..64` candidate actions, Gumbel `top_k=16` poured ~75% of policy target mass onto unvisited actions (`NormEnt = 0.984`, `MaxP = 0.028`). Switching to Multiplayer **FPU-PUCT** + KataGo policy target pruning + TD-lambda MCTS value bootstrapping/smoothing + `240` GPU steps/round sharpened the policy head `12×` (`NormEnt: 0.984 → 0.62`, `MaxP: 0.028 → 0.34`, `p_loss: 1.801 → 1.374`, `-0.36` below v3's 21-round minimum) while holding `|V - 0.5|` calibrated (`0.20–0.26`).
   - **PlayCard Hand Starvation Fix:** `get_legal_actions(state, 180)` previously exhausted its quota on hand cards #0–#1 in `(q, r)` order, starving cards #2–#4 and missing explorer-adjacent hexes. Adding deterministic explorer-proximity sorting and fair per-card quotas (`actions.rs` + stratified `encoder.rs`) lifted both `Hard` and `v4`, driving `v4` past `1714` Combined Elo at `64×2` and `1742` Combined Elo (`77.1%` vs upgraded `Hard`) at `96×2`.
   - **SWA vs Champion Selection:** `round-14.bpk` beat `swa-12-15.laz` head-to-head (`56.2%` vs `43.8%`) and on overall Elo (`1742` vs `1734` at `96×2`), so `round-14.bpk` was exported as `apps/playtest/public/models/alphazero-generalist-v4.laz` (`6.91 MB LAZ3 f16`).

## Verified Final Results (`alphazero-generalist-v4.laz`, `LAZ3 f16`)

### 1. Calibrated 6-Tier Difficulty Spectrum (`32g/match`, Canonical Flat-7)
| Tier | Budget | Temp | vs Easy | vs Med | vs Hard | Est Elo |
|---|---:|---:|---:|---:|---:|---:|
| `az-novice` | `0×1` | `1.35` | `73.4%` | `14.1%` | `3.1%` | **1203** |
| `az-casual` | `12×1` | `0.65` | `93.8%` | `43.8%` | `18.8%` | **1504** |
| `az-club` | `48×1` | `0.22` | `98.4%` | `75.0%` | `43.8%` | **1734** |
| `az-expert` | `96×2` | `0.05` | `100.0%` | `81.2%` | `70.3%` | **1829** |
| `az-master` | `240×2` | `0.00` | `100.0%` | `89.1%` | `64.1%` | **1856** |
| `az-oracle` | `384×2` | `0.00` | `100.0%` | `90.6%` | `75.0%` | **1899** |

In the deterministic capability study (`16g/match`), `240×2` hit **`1970 Elo`** (`96.9%` vs Med, `71.9%` vs Hard) and `384×2` hit **`81.2%` vs upgraded `Hard`** (`1952 Elo`), while `48×1` already hit **`1855 Elo`** (nearly matching `v3`'s 480-sim `1889 Elo` ceiling using 10× less search).

### 2. Multiplayer & Zero-Shot OOD Generalization (`round-14.bpk`)
- **Arena (`96×2`, `24g/match`):** `Canonical 1782` (`2P vs Hard 77.1%`, `4P vs 3×Med 47.9%`, `4P vs 3×Hard 26.4%`) | `OOD 1694` (`12P-SubA vs Hard 72.2%`, `12P-SubB vs Hard 50.0%`, `PlayMat 3P vs 2×Hard 38.9%`, `SD 4P 38.9%`, `Skyscraper 3P 40.7%`) | `Combined 1742`.
- **5P–6P Fix:** `5P vs 4×Hard` reached `38.5%` (R14) / `30.8%` (R15) at `64×2` (1.54×–1.92× fair share); `6P vs 5×Hard` reached `25.0%` (1.50× fair share) in the capability study, eliminating `v3`'s 5P–6P collapse (`8.3%`).
- **New Mechanics (`64×2`):** `ChoicePerTurn+Adj 2P vs Hard 60–73%`, `Avatar 3P vs 2×Hard 36–43%`.

### 3. Strategy & Fun Variant Comparison Highlights (`20g/cell`, `v4` AI)
- **`Sabotage Cooldown (1 Round)`:** Strongest overall skill gap across both 2P (`Exp/Clb 1.50×`, `Clb/Nov 2.00×`) and 4P (`Exp/Clb 1.57×`, `Clb/Nov 2.67×`, `5.4` lead changes) — more than doubling Canonical 4P skill expression (`1.00× / 1.15×`).
- **`High-Reward (+3/0, Void -1, T=9)`:** Highest 4P top-end skill gap (**`Exp/Clb 2.40×`**), cuts length nearly in half (`37.5–45.2` turns), drops Sudden Death from `40–50%` → `5–10%`, and keeps `3.55` lead changes in 4P.
- **`Choice Per Turn (Move/Play)`:** Highest decision richness (`Ent = 0.712`), zero Sudden Death (`0%`), snappy `18–21` turns, 4× lower sabotage load (`10.6–11.7`), and **`3.40×`** 4P Club-vs-Novice skill gap.
- **`Adjacent-Only Board Modify`:** Lifts 2P top-end skill (`1.40×`) and 4P comeback tension (`6.25` lead changes, `2.30×` `Clb/Nov`).
- **`Low-Sabotage 12-Power Deck`:** Fast `22–23` turns, `1.45×` 2P top-end skill, `2.40×` 4P skill, minimal sabotage (`7.4–10.3`).
- **Tuning Insights:** `Avatar 1-Power` (`T=7`: `104–113` turns, `90%` SD) should be paired with `T=5` or `+3/0` scoring; `Infinite Play Mat` (`T=7`: `186–204` turns) should be paired with `+3/0` scoring or `Choice Per Turn`.

## Exit Criteria Checklist
- [x] **Parity & Speed:** Burn Metal GPU ↔ AMX `FastNet` ↔ `LAZ3 f16` parity verified; `5.0×` FastNet & `3.5×` MCTS speedup achieved before training.
- [x] **Pre-Training Validation & Diagnostic Iteration:** 3-round gate + live checkpoint diagnostics caught and fixed Gumbel policy stagnation, value overconfidence, and `PlayCard` hand starvation.
- [x] **2P Ceiling:** `v4-Master`/`v4-Oracle` reached `1952–1970 Elo` (`81.2%` vs upgraded `Hard` in study, `75.0%` in 32g calibration, `77.1%` at just `96×2` Expert), decisively surpassing `v3` (`1889 Elo` / `68.8%` vs older `Hard`) while running `48×1` at `1855 Elo` (10× less search).
- [x] **Multiplayer Strength:** Eliminated `v3`'s 5P–6P collapse (`5P vs 4×Hard 30.8–38.5%`, `6P vs 5×Hard 25.0%`, `4P vs 3×Hard 26.4%`, `4P vs 3×Med 48–73%`).
- [x] **Zero-Shot Ruleset Generalization:** `OOD Elo 1694` (`+161` above `v3`), beating `Hard` on 12P SubA (`72.2%`), matching/beating on SubB (`50–53%`), beating `2×Hard` on PlayMat (`38.9%`), `ChoicePerTurn+Adj` (`60–73%`), and `Avatar 3P` (`36–43%`).
- [x] **Full Spectrum, Integration & Verification:** Calibrated 6-tier ladder (`Novice → Oracle`), exported `alphazero-generalist-v4.laz` wired into `packages/engine` + `apps/playtest`, WASM rebuilt, all repo verification suites passing (`pnpm check`, `pnpm playtest:build`, `pnpm spec:check`, `cargo test --release`), and Strategy & Fun Variant Harness completed.
