# Labyrinth Life — Ruleset Audit, Formal Proofs & Balance Baseline

Evidence-backed findings from formal TLA+ model checking with [`everystate`](https://github.com/mattzcarey/everystate) (`spec/`) and headless AI sweeps (`@labyrinth-life/engine`).

---

## 1. Updated Canonical Ruleset & Formal Proofs

| Area | Updated Canonical Rule | Formal Spec & Verification |
|---|---|---|
| **Power Chains (`FAITH`, `WIT`, `LUST`)** | **Repeats vanish** (`powerChainMode: 'no-repeat-power'`, `maxChainDepth: null`): once a power is used in a chain, it is no longer an option later in that chain. | [`spec/PowerChains.tla`](../spec/PowerChains.tla) + [`PowerChains.cfg`](../spec/PowerChains.cfg): **140 distinct states, 0 errors**. `chainDepth <= 4` holds as a theorem with no artificial depth cap. Naive rules (`PowerChainsNaive.cfg`) fail `BoundedChain`. |
| **`GREED` Chaining** | **Unlimited** (`greedChainLimit: null`). | Verified naturally bounded by finite card supply in `PowerChains.tla`. Empirically across 125 games (~10,600 turns): max observed chain = **5**, and `GREED > 3` occurred in only **5 turns** (~0.05%). |
| **Deck Exhaustion** | **Reshuffle discard pile** (`deckExhaustionMode: 'reshuffle-discard'`); if draw pile, discard pile, and all hands are empty, game ends in a **draw**. | [`spec/DeckExhaustion.tla`](../spec/DeckExhaustion.tla) + [`DeckExhaustion.cfg`](../spec/DeckExhaustion.cfg): **28 distinct states, 0 errors** (`CardConservation`, `CanonicalNeverStallsExhausted`). Classic PDF Sudden Death / Armageddon also verified (`DeckExhaustionSuddenDeath.cfg`, while `DeckExhaustionNaive.cfg` catches the empty-Armageddon loop). |
| **Sealed-Maze Deadlock** | **Tie** (`deadlockMode: 'draw-tie'`). | Handled cleanly during `setup-place` and `play-card`; 0 invariant violations across all sweeps. |
| **Bounded / Skyscraper Overflow** | **Replace to discard** (`placementOverflowMode: 'replace-to-discard'`): replacing an uninhabited card discards the old card to keep the deck cycling. | Verified in `DeckExhaustion.tla` (`PlayReplaceAndDraw`) and `LabyrinthLife.tla` `everystate conform` traces. |
| **Infinite Play Mat** | Optional mode (`infinitePlaymat: true`): 37-hex (radius-3) playmat with **18 perimeter U-turn connector loops**, **6 corner dead-end caps**, and **replace-to-discard** overflow (zero voids once full). | Live traces pass 100% `everystate conform` against [`spec/LabyrinthLife.tla`](../spec/LabyrinthLife.tla). |
| **Score Floor & Core Nuances** | `allowNegativeScores: false` (0 floor), `commandController: 'active-player'`, `commandCanWinOnOtherTurn: true`, `stealthScoring: 'all-entered'`, `stealthAllowRevisitCard: true` (variant `false` also available), `connectivityMode: 'touched-only'` (islands allowed), `reorientMustFlip: true`. | Full-game conformance verified across Canonical, Infinite Play Mat, and PDF Classic in `packages/engine/src/everystate.test.ts`. |

---

## 2. Empirical Telemetry (Updated Canonical Rules)

### 2P–6P Target-Point & Duration Calibration (Medium AI, 20–25 Games Each)

| Target Curve (2P / 3P / 4P / 5P / 6P) | 2P Avg Turns (Draws) | 3P Avg Turns (Draws) | 4P Avg Turns (Draws) | 5P Avg Turns (Draws) | 6P Avg Turns (Draws) |
|---|---:|---:|---:|---:|---:|
| **`17 / 15 / 13 / 11 / 9`** (Canonical step-2) | 88.8 (11–13/25) | 94.1 (11–14/25) | 93.4 (10–11/25) | 82.9 (5–7/25) | 65.2 (3/25) |
| **`13 / 12 / 11 / 10 / 9`** (Step-1 flat) | **66** (2/20) | **76** (7/20) | **77** (6/20) | **63** (3/20) | **69** (3/20) |
| **`12 / 11 / 10 / 9 / 8`** (Low) | 73 (6/20) | 61 (2/20) | 73 (7/20) | 58 (3/20) | 58 (2/20) |

- **Key takeaway:** On an unbounded open table, `17/15/13/11/9` flattens 2P–5P duration tightly (~83–94 turns), while `13/12/11/10/9` flattens **all** player counts 2P–6P within a narrow `63–77` turn band and cuts empty-deck draws by >60%.

### Ruleset Preset Comparison (3P Medium AI, 25 Games Each, Target 15)

| Preset | Completed | Avg Turns | Avg Win Score | Dead-Ends/G | Voids/G | Reshuffles/G | Draws | Max GREED | Seat Win % (P1/P2/P3) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `canonical` (open table) | 25/25 | 92.0 | 11.2 | 17.9 | 4.4 | 2.40 | 15 | 4 | 20% / 8% / 12% (+60% draw) |
| **`infinite-playmat` (37 hexes)** | **25/25** | **110.4** | **15.3** | **23.0** | **4.0** | **1.32** | **0** | **4** | **36% / 36% / 28%** |
| `stealth-no-revisit` | 25/25 | 89.2 | 12.6 | 16.7 | 4.1 | 2.04 | 13 | 4 | 8% / 24% / 16% (+52% draw) |
| `all-cards-connected` | 25/25 | 89.7 | 11.9 | 18.9 | 3.7 | 2.60 | 12 | 5 | 28% / 12% / 12% (+48% draw) |
| `sudden-death-armageddon` (PDF) | 25/25 | 82.8 | 11.2 | 15.5 | 3.9 | 0.00 | 0 | 5 | 39% / 25% / 35% |
| `nerf-gusto-command-4` | 25/25 | 93.4 | 12.1 | 16.8 | 3.8 | 2.88 | 12 | 4 | 20% / 20% / 12% (+48% draw) |
| `compact-replace` (radius 2, no rim) | 25/25 | 149.9 | 15.4 | 20.8 | 25.5 | 1.88 | 0 | 4 | 44% / 28% / 28% |

- **Infinite Play Mat highlight:** Replacing cards into the discard pile eliminates empty-deck draws (`0/25` draws, `100%` decisive target-point wins!) while the 18 perimeter U-turn connector loops keep voids low (`4.0/game` vs `25.5/game` on a radius-2 table without rim connectors) and produce the fairest seat balance (`36% / 36% / 28%`).

### AI Difficulty Calibration (2P, 20 Games Each, Target 14)

| Matchup | Seat 1 Win % | Seat 2 Win % | Avg Turns |
|---|---:|---:|---:|
| `easy` vs `medium` | 0% | 100% | 57.3 |
| `medium` vs `hard` | 13% | 88% | 60.6 |
| `easy` vs `hard` | 0% | 100% | 40.3 |

---

## 3. 3-Stage AlphaZero v4 Balance & Power Exploration Lab (7,008 Games)

Evaluated `73` configurations × `{2P, 4P}` (`16` games/match across `Exp vs Clb`, `Clb vs Nov`, and symmetric `Clb` = `7,008` games on `alphazero-generalist-v4.laz`) against Tabletop Fun guardrails (`28–75` turns, `2P Clb/Nov 65–82%`, `Exp/Clb 1.25–1.75×`, `3–6+` lead changes, `<15%` Sudden Death + Draws, entropy `≥ 0.67`). Presets are implemented in `packages/engine/src/ruleset.ts`.

### Proposed Playtest Release Candidates (vs. Canonical Flat-7 Baseline `74.9` Avg)

| Candidate Preset (`RULESET_PRESETS`) | Core Rule Changes | 2P / 4P Goldilocks | 2P / 4P Turns | 2P / 4P SD% | 4P `Exp/Clb` · `Clb/Nov` · Ent |
|---|---|---:|---:|---:|---|
| `canonical` (baseline) | Move-then-Play, `+2/-1` `T=7` | `74.3 / 75.6` (`74.9`) | `70.1 / 78.9` | `44% / 50%` | `1.06×` · `69%` · `0.67` |
| **`classic-upgraded`** | Move-then-Play, `+3/-1` `T=10/9`, `Adjacent-Only`, `Know-How → Sanctuary` | **`91.5 / 96.9` (`94.2`)** | `32.9 / 33.0` | **`0% / 0%`** | `1.25×` · `69%` · `0.65` |
| **`tactical-choice-sanctuary`** | `ChoicePerTurn`, `+3/-1` `T=15/12`, `Adjacent-Only`, `Deviance → Sanctuary` | `82.9* / 100.0` (`91.5`) | `22.8* / 44.1` | `0% / 6%` | **`1.75×` · `63%` · `0.72`** |
| **`power-rework-bundle`** | `ChoicePerTurn`, `Adjacent-Only`, `+3/-1` `T=15/14`, `Sanctuary(Dev)` + `Know-How(+Draw)` + `Luck(Keep3)` + `Command(Positional)` | **`89.6 / 90.4` (`90.0`)** | `27.5 / 34.0` | **`0% / 0%`** | `1.00×` · `75%` · `0.70` |
| **`playmat-9loop-rework`** | 37-hex Play Mat (`half9-loops`) + `ChoicePerTurn` + `Adjacent-Only` + `+3/-1` `T=14/12` + 4 Power Reworks | `75.2* / 94.9` (`85.1`) | `20.8* / 42.8` | **`0% / 0%`** | `1.00×` · `63%` · `0.71` |

*\*Measured at `T=12` in 2P; preset raises 2P target to `14–15` to keep 2P inside `28–45` turns.*

### Key Observed Findings Across Stages 1–3

- **Scoring (`+3/-1` > `+2/0`):** Raising matches from `+2 → +3` while keeping `-1` mismatch cures negative-sum stall without removing navigation risk. `+2/0 (haz -1)` still stalls at `80–107` turns in 4P unless paired with `ChoicePerTurn`.
- **Play Mat Rim Loops & Endgame:** Under Canonical `+2/-1`, reducing rim loops (`18 → 9 → 6 → 0`) *lengthens* 4P games (`171 → 258` turns) via open-rim Void resets; under `+3/-1` or `ChoicePerTurn`, all rim densities achieve `0%` SD and `0%` draws (`85–96` scores). `NoReshuffle` collapses on Canonical 4P (`69%` draws) but scores `96.5` in 4P on `+3/-1 T=9`. `Overdrive (+1 Match on reshuffle)` beats `Overdrive (Target -2)` (`80.2 / 66.7` vs `76.8 / 46.7`), though native `+3/-1` from turn 1 is cleaner.
- **Power Reworks:**
  - **`Sanctuary` (Self vs. Perimeter Shield):** Replacing `Know-How` (`94.2` avg, `0%` SD) or `Deviance` (`91.1` avg on Base A, `100.0` in 4P on Base B) is the strongest single power change. Note: AlphaZero v4 chose Self Shield ~97% (`2.1–4.1`/game) vs. Perimeter ~3% (`0.0–0.1`/game) because direct `Charm`/`Command` dominates adjacent board mutation under `AdjModify` and v4's encoder exposes Self-protection directly; Perimeter value should be checked in human playtesting.
  - **`Luck (Draw 3, Keep Best 3)`:** Lifted Base A from `75.8 → 92.1` avg (`Exp/Clb 1.44× / 1.56×`), cleanly beating `Luck (Keep 1, Top-Deck 1, Discard 1)` (`80.6` avg).
  - **`Command (Positional-Only)`:** Lifted Base A from `75.8 → 88.5` avg and slashed 4P SD from `44% → 6%`, beating `Consolation Draw` (`83.7` avg).
- **`16 ± 4` Power Decks:** `14P` dropping `Deviance` + `Know-How` jumped `+11.9` pts (`87.7` vs `75.8`), whereas dropping chain powers (`Lust`, `Faith`) hurt (`77.5`). `12P` decks raise match density `+33%` and finish too fast (`13–24` turns at `T=9`, entropy `0.61`).
- **3-Power Triad Cards:** Adding `16` balanced 3-power Triads (`11.8%` of a 136-card deck) led players to choose a Triad as their Goal **`25%–39%` of the time per player** (`2–3×` deck share) because 3 powers match `50%` more of the board — creating opening-hand Goal asymmetry in 4P (`Exp/Clb` fell to `0.50×` on Base A). If adopted in print, Triads need a Goal restriction (e.g., Maze/Power wildcards only, or symmetrical Triad Goals for everyone).

---

## 4. AlphaZero v5 FiLM Architecture & 2P–6P Deep Permutation Lab (11,520 Games)

Trained **AlphaZero v5** (`6×512` FiLM-conditioned Pre-LN ResNet + 4-head Action-Set Self-Attention + Visit-Only Virtual-Loss Batched AMX MCTS, `LAZ4` f16 `7.72 MB`, `apps/playtest/public/models/alphazero-generalist-v5.laz`) warm-started from v4 with AdaLN-Zero FiLM initialization across equal `2P, 3P, 4P, 5P, 6P` coverage and the pruned 16-power v5 ruleset (Triads, power-count changes, `Luck` Top-Deck, `Command` Consolation Draw, and Classic `+2` scoring permanently removed).

- **Model strength (`alphazero-generalist-v5.laz`, SWA R05–R08):** **Canonical Elo `1795`** (`+21` over v4 `1774`; `2P vs Med 96.9%`, `4P vs 3×Hard 37.5%` — double v4's `18.8%`), **OOD Elo `1646`** (`+10` over v4), **Combined Elo `1728`**.
- **Staged Gen-1 Early-Abort Screen (`19 configs × {2P, 4P, 6P}`, 1,710 games):** Caught Move-First `-1/-1/-1` `T=11` pacing overrun early (recalibrated to `T=9`), verified zero degenerate exploits in `OptionalSwap` and `Ricochet`.
- **Stage 2 Deep Permutation Matrix (`51 configs × {2P, 3P, 4P, 5P, 6P}`, 7,650 games) + Stage 3 Play Mat Tiebreaker (`18 configs × {2P, 3P, 4P, 5P, 6P}`, 2,160 games, 100% identical base rules):**

### v5 Playtest Release Candidates (`RULESET_PRESETS`, 2P–6P Averages)

| Preset (`RULESET_PRESETS`) | Core Rules (All 16 Powers, `+3` Match, `-1/-1/-1` Hazards) | Open 2P–6P Avg (Min) | Play Mat Tiebreaker (18L / 9L / 0L) | Avg Turns · Lead · SD% · `Exp/Clb` |
|---|---|---:|---:|---|
| **`v5-classic-opt-ricochet`** (#1 Overall) | Move-First, Adj-Only, `T=9`, `Sanctuary(KH)`, `Deviance(SwapNoRotate)`, `Luck(Draw2Keep3)`, `Command(Pos 3-step)`, **Voluntary Void Swap + Ricochet** | **`96.4` (`90.9`)** (`91/99/96/99/97`) | `80.3 / 87.0 / 78.2` (**`91.7`** Open+PM9) | `45.0t · 3.6 · 10% · 1.73×` |
| **`v5-classic-clean`** (Minimal Rules) | Same Move-First power reworks (`T=9`) with standard Stop-on-Hazard & Replace-Goal | **`90.8` (`79.9`)** (`86/80/95/93/100`) | **`94.0 / 92.3`** `/ 81.5` (`0%` SD on PM!) | `43.5t · 3.2 · 10% · 1.72×` |
| **`v5-choice-tactical`** (Choice #1) | `ChoicePerTurn`, Adj-Only, `T=13`, `Sanctuary(Dev)`, `Know-How(Remove+Draw)`, `Luck(Draw3Keep3)`, `Command(Pos 3-step)` | **`89.3` (`83.5`)** (`91/93/84/84/95`) | **`92.1 / 86.3`** `/ 81.2` (`0%` SD on PM!) | `41.3t · 3.0 · 4% · 2.02×` |
| **`v5-playmat-9loop`** (Play Mat Parity) | 37-hex 9-loop Play Mat with **100% identical rules** to `v5-classic-clean` | — | **`92.3` (`85.9`)** (`86/91/87/98/100`) | `53.9t · 4.0 · 0% · 1.60×` |

### Key Empirical Findings Across 2P–6P

- **`{0, -1}^3` Hazard Cube (`+3` Match, Move-First `T=11`):** Zero penalties (`0/0/0`) flattens drama (`1.4` lead changes, `84.0`). Mismatch `-1` alone (`-1/0/0`) leads the raw `T=11` cube (`89.4`, `4.0` lead changes). All-`-1` (`-1/-1/-1`) stalls at `T=11` (`78t`, `44%` SD), but at `T=9` (Move-First) or `T=13` (Choice-Per-Turn) delivers the richest pacing, drama, and clean endings (`96.4` and `89.3`).
- **Void & Dead-End Mechanics (vs. `-1/-1/-1 T=11` baseline `74.0`):** `Void = KeepGoal (Void=DeadEnd)` drops to `71.6` (`52%` SD). **Voluntary Void Swap (`OptionalSwap`)** jumps `+9.4` pts (`83.4`, `1.85×` `Exp/Clb`, players swap ~32% and keep ~68%). **Ricochet Bounce** jumps `+6.4` pts (`80.4`). Combined on `T=9` Move-First they hit **`96.4` avg (`min 90.9`)** across all 5 player counts.
- **`Luck` Draw 2 Keep 3 vs. Draw 3 Keep 3:** **`Draw 2, Keep 3` beat `Draw 3, Keep 3`** in both Move-First (`90.8` vs. `88.0`) and Choice-Per-Turn (`87.9` vs. `86.9`) and produced sharper top-end skill lift (`1.72×/1.87×` vs. `0.91×/1.22×`), because 5-card filtering rewards craft without guaranteeing combos.
- **`Sanctuary` Placement & Play Mat Tiebreaker:** Under Move-First, replacing **`Know-How`** with `Sanctuary` beat replacing `Deviance` on both Open Table (`90.8` vs. `85.4`) and Play Mat (`94.0/92.3` vs. `80.0/91.4`). Under Choice-Per-Turn, replacing **`Deviance`** (+ `Know-How Remove+Draw`) edged the Open-Table tie (`89.3` vs. `89.1`) and won the Play Mat tiebreaker cleanly (`92.1` on 18L / `86.5` PM avg). Even after native v5 training with Perimeter features, `Sanctuary` still favored Self (~80–85%) over Perimeter (~15–20%, up from ~3% in v4) — Perimeter is a situational tool while Self carries the power.
- **Play Mat Rim Loops Interact with Turn Order:** Under Move-First, rim loops (`18L`/`9L`) decisively beat Open Rim (`0L`) (`94.0/92.3` vs. `81.5`), whereas under Choice-Per-Turn (where you can place before moving), `0L` Open Rim actually shone (`90.2` / `88.0`, `0%` SD).

---

## 5. AlphaZero v6, 5-Variant Sanctuary Lab & True 384-Config Full Factorial (16,704 Games)

Built **AlphaZero v6** (`apps/playtest/public/models/alphazero-generalist-v6.laz`, `LAZ4 f16 7.72 MB`, SWA `round-03..06` warm-started from v5 `best.bpk` at gentle `lr=1.0e-4`) after three clean ruleset updates:
1. Added all 5 `SanctuaryMode` variants (`SelfOrPerimeter`, `SelfAndPerimeter`, `PerimeterAndInhabitants`, `SelfOnly`, `PerimeterOnly`).
2. Enforced a strict **3-card hand cap** (`GamePhase::TrimHand` / `GameAction::DiscardHandCard`) on both `Know-How Remove + Draw 1` and `Luck Draw 2/3 Keep 3`.
3. Removed `Deviance` Swap-No-Rotate (harder for humans to read than canonical rotation swaps).

- **Model strength (`alphazero-generalist-v6.laz`, 48-sim Arena vs `v5.laz`):** **Canonical Elo `1669` (`+92` over v5 `1577`)**, **OOD Elo `1650` (`+53` over v5 `1597`)**, **Combined Elo `1660` (`+74` over v5 `1586`)**.
- **Empirical `3P/5P` Value Check (from 69 v5 configs / 345 table runs):** `3P` and `5P` interpolate monotonically between `2P/4P` and `4P/6P` on every physical metric (Turns `47.8 → 58.1 → 60.6 → 59.5 → 63.0`, Lead Changes `2.90 → 3.81 → 4.50 → 4.22 → 4.16`, SD `10.3% → 14.6% → 19.6% → 20.7% → 23.9%`; `Pearson r(2/4/6 vs all 5) = 0.884`). Odd player counts added sample-size variance reduction rather than structural odd-player anomalies, so v6 trains equally across `2P–6P` while running the complete 384-config factorial on `{2P, 4P, 6P}`.

### Stage 1: 5-Variant Sanctuary Lab (`40 configs × {2P, 4P, 6P} = 2,880 games`)

| Rank | Sanctuary Variant | Overall | Std Play | Play Mat (9L) | Turns (Open / PM) | SD% | `Exp/Clb` |
|---|---|---:|---:|---:|---|---:|---:|
| **#1** | **Protect 7-Card Perimeter Only** | **`86.0`** | **`88.6`** | `83.4` | **`54.0t`** (`40t / 68t`) | **`4.7%`** | `1.45×` |
| #2 | 7-Card Perimeter + All Inhabitants | `84.2` | `82.4` | **`86.0`** | `55.3t` (`46t / 64t`) | `5.7%` | `1.17×` |
| #3 | Protect Self + 7-Card Perimeter | `84.0` | `84.5` | `83.5` | `56.6t` (`47t / 67t`) | `7.8%` | **`1.50×`** |
| #4 | Protect Self OR Perimeter (Choice) | `83.9` | `88.4` | `79.3` | `62.2t` (`49t / 76t`) | `5.2%` | `1.18×` |
| #5 | Protect Self Only | `83.8` | `86.6` | `80.9` | `65.3t` (`50t / 80t`) | `8.3%` | `1.27×` |

- Protecting the **7-card perimeter around your explorer** prevents opponents from breaking the runway you just built (slashing Play Mat bloat and Sudden Death), while leaving explorers interactive to `Charm`/`Command` avoids slow turtle stalemates (`Self Only`: `80t` PM, `8.3%` SD).

### Stage 2: TRUE 100% Full Factorial (`384 configs = 192 Open + 192 PlayMat × {2P, 4P, 6P} = 13,824 games`)

Exact ANOVA variance explained (`η²`) across all 192 base rulesets separates the **3 high-impact structural levers** from the **3 near-neutral taste/simplicity levers**:

| Rule Axis | Balance `η²` (Open / PM) | Turns `η²` | SD% `η²` | Empirical Main-Effect Takeaway |
|---|---:|---:|---:|---|
| **1. Turn Order** | `1.7%` / **`11.6%`** | `2.8%` | `5.7%` | **`Choice Per Turn`** aligns Standard Play & Play Mat (`44.6t / 44.5t`, `80.3 / 80.4`, `0.0%` PM SD) vs `Move-First` Play Mat bloat (`71.9t`, up to `99t` on All-3). |
| **2. Hazard Penalties** | `1.0%` / **`5.7%`** | **`26.0%`** | **`26.4%`** | Strongest pacing/SD lever: `Void -1` (`38–41t`, `1.6%/0%` SD, low `1.8` leads) → `Mismatch -1` (`45–53t`, #1 PM `80.2`) → `Canonical (-1/-1/0)` (#1 Open `1.39×` skill, `3.5–3.8` leads) → `All 3 (-1)` (richest `3.8–4.7` leads, #1 on Choice Open `81.1`, bloats Move-First PM to `99t`). |
| **3. Power Package** | `0.6%` / `0.7%` | **`13.8%`** | **`9.5%`** | **Rework A (`Sanctuary→Know-How`)** leads both boards (`80.2 / 78.6`) and cuts Open SD more than in half (`13.5% → 5.5%`, `-9.5t`). **Rework B (`Sanctuary→Deviance` + 3-card `KH Draw1/Keep3`)** is #2 (`79.4 / 78.2`) with highest entropy (`0.715`). |
| 4. Board Scope | `0.3%` / `0.1%` | `0.4%` | `0.2%` | Near-neutral (`Any Board` `79.8/78.2` vs `Adjacent Only` `79.2/77.8`, `Δ < 0.6`). |
| 5. Void Goal Rule | `0.1%` / `0.0%` | `0.8%` | `0.2%` | Near-neutral (`Auto-Replace` `79.7/78.1` vs `Optional Swap` `79.3/77.9`, `Δ < 0.4`). |
| 6. Hazard Movement | `0.3%` / `0.0%` | `0.5%` | `0.3%` | Near-neutral (`Ricochet` `79.8/77.9` vs `Stop` `79.2/78.1`, `Δ < 0.7`). |

---

## 6. AlphaZero v7, Forensic ML Overhaul & 164,664-Game CRN Exploration

Built **AlphaZero v7** (`apps/playtest/public/models/alphazero-generalist-v7.laz`, `LAZ4 f16`, `7.73 MB`, 5-round SWA of `round-08..12.bpk`) after resolving five structural training & rules issues:
1. **Engine & Fairness Fixes:** Added `PlayMovePower` turn order, fixed `Luck` 3-card-hand cap (`TrimHand`), pruned non-productive dead loops in `Faith`/`Wit`/`Lust` while keeping `ChoosePower` unpruned, closed `sudden_death` reshuffle & legality gaps (verified by `everystate conform`), removed hidden-info leaks in heuristic/MCTS/encoder, and aligned Rust WASM + TS `<HexBoard>` across all 4 Play Mat rim modes (`full18-loops`, `half9-loops`, `six-loops`, `no-loops`).
2. **ML Overhaul (`ACTION_DIM=112` + `Gumbel-16`):** Zeroed opponent goal-ID fingerprints (`f[224..288]`), unblinded active-phase powers (`f[288..304]`) and 16-power action identities (`a[96..112]`), fixed Sanctuary shield/sabotage tags, enabled `Gumbel-16` search, added value-head `Dropout(0.15)` + `weight_decay=1e-3` + `<=64` states/game sampling, and dropped unfinished games from replay.
3. **Model Strength (`alphazero-generalist-v7.laz`):** Peak **1881 Combined Elo** (`1933` OOD / `1832` Canonical), **`68.8% vs 31.2%`** H2H over `v6.laz`, **`OOS Brier = 0.097–0.106`**, **`100%`** vs Medium and **`83.3%`** vs debiased Hard.

### 4-Wave Base-Game-First CRN Funnel (`164,664` Total Paired Games)

- **Wave 1A (`31,752` games, `189` Open-Table power combos × `{2,4,6}P`, `N=24` CRN):** Confirmed **Sanctuary** as a `+3.8 to +7.8` pt step-function fix (every Sanctuary variant crushed `none/none = 65.07`, `9.9%` SD). Post 3-card-cap fix, all 3 **Luck** modes sit on a flat `0.56`-pt plateau (`Replace Hand = 67.68`, `Draw 2 Keep 3 = 67.24`, `Draw 3 Keep 3 = 67.12`). **Command** `Target Picks Forks (5 steps)` led (`67.80`, `4.3%` SD).
- **Wave 1B (`48,384` games, `192` Open-Table core configs × `{2,4,6}P`, `N=36` CRN):** **`Choice Per Turn`** (`79.91`, `188/192` pass) beat `Play-Move-Power` (`73.69`) and `Move-First` (`71.82`). **`Physical Hazards Only (0/-1/-1)`** led overall (`77.05`, half the loss sting of Canonical, `0.00` dead-end dodges). Confirmed **Void Coherence**: `Optional-Swap` on `0-pt` Void caused `3.2×` live-goal voiding (`1.51/100t` vs `0.47–0.60/100t` under `-1pt` Void) and was excluded from Waves 2–3.
- **Wave 2 (`21,168` games, `36` Open-Table survivors × `{2,4,6}P`, `N=84` CRN):** `108/108` (`100.0%`) hard-gate pass rate; tight Wave 1B → Wave 2 reproducibility (`-0.40` mean shift). Confirmed top 4 Sanctuary power packages sit on a flat `~0.8–1.4` pt plateau.
- **Wave 3 (`63,360` games, `8` zero-clone finalists × `4` boards `{Open, PM9, PM18, PM0}` × `5` player counts `{2P..6P}`, `N=180` CRN, `180 % lcm(2..6) == 0`, 100% identical targets across all boards, Board SE `±0.65` pts / 95% CI `±1.27` pts):**
  - All 4 `Choice` finalists passed **`80/80` (`100%`)** of hard gates across every board & player count, with **`0.00%` Sudden Death** on every Play Mat and zero Play Mat cannibalization (`|PM − Open| <= 1.80` pts; board means `Open 83.23`, `PM9 83.58`, `PM0 83.39`, `PM18 83.06`).
  - `Choice` beat every `Move-First` (`78.70–78.80`) and `Play-Move-Power` (`76.21–77.57`) finalist by `+4.6 to +7.4` pts on Open Table (`> 7σ`).
  - Removing `PM0`'s legacy `-2` target offset exposed a genuine bounded-board pinball collapse in `Move-First + Ricochet` (`p95 = 280–316t`, `1/15` Play Mat pass).
  - **Companion Play Mat Verdict:** **`PM9` (`half9-loops` — 9 alternating rim U-turn loops + 15 open rim voids)** wins over `PM18` (which seals all 6 sides and drops Stop-on-Hazard Choice Skill on Kits 1 & 3 by `-6` pts) and `PM0` (which turns all 24 outer edges into Voids with no printed rim pathways).

### Final 4 Shipped Human Playtesting Kits

On Open Table, **Kits 1–3 sit in a statistical tie within 95% CI (`83.34–83.61`)** — human playtesting should decide on table feel (`Loss%`, dead-end dodging, Void-swap agency, and turn-start AP vs Kit 4):

| Kit / Preset ID | Role | Core Rules | Power Spine | Targets (`2P..6P`) | Open (2–6P / 3–6P) | PM9 (`9L`) | Skill · Loss% · DEd · SD% |
|---|---|---|---|---|---:|---:|---|
| **Kit 1** `v7-choice-canonical` | **Tactical Purist** | `Choice · Canonical (-1/-1/0) · Auto-Replace · Stop` | `D2K3 · Dev→Sanc(Perim+Inhab) + KH(Rem+Draw) · Cmd(Pos3)` | `17/16/15/14/13` (`19-P`) | **`83.61`** / `83.42` | `83.47` (`-0.14`) | `Sk 74.8 · 24.9% · 0.00 · 0.8%` |
| **Kit 2** `v7-choice-spatial-ricochet` | **Spatial Crowd-Pleaser** | `Choice · Physical (0/-1/-1) · Optional-Swap · Ricochet` | `Replace-Hand · KH→Sanc(Self+Perim) · Cmd(Target5)` | `18/18/17/16/15` (`min(18,21-P)`) | `83.34` / **`85.72`** | `82.13` (`-1.21`) | `Sk 72.5 · 11.9% · 0.00 · 0.0%` |
| **Kit 3** `v7-choice-mismatch-flow` | **Fast-Flow Race** | `Choice · Mismatch (-1/0/0) · Auto-Replace · Stop` | `Replace-Hand · KH→Sanc(Self+Perim) · Cmd(Target5)` | `18/17/16/15/14` (`20-P`) | `83.41` / `85.24` | **`84.50`** (`+1.09`) | `Sk 71.5 · 16.0% · 0.96 · 0.3%` |
| **Kit 4** `v7-classic-move-first` | **Open-Table Control** | `Move-First · Physical (0/-1/-1) · Optional-Swap · Stop` | `Replace-Hand · KH→Sanc(Self+Perim) · Cmd(Target5)` | `12/11/10/10/10` (`max(10,14-P)`) | `78.70` / `78.84` | `75.49` (`3/5 OK`) | `Sk 62.1 · 18.3% · 0.00 · 2.6%` |

*(Plus `v7-playmat-9loop` as a 1-click PM9 Companion preset running Kit 2 on the 37-hex 9-loop Play Mat; note for Kit 2 in 2P: `T=18` is a brisk ~15-min duel — play to `19` or `20` for a full-length 2P match.)*

### 5-Gap Full-Matrix Expansion (`633,316` Cumulative Paired CRN Games, `3,385` Exact Configs)

Following Wave 3, five ordered gap-filling waves (`--wave 11..15` in `crates/labyrinth-train/src/v7_lab.rs`) exhausted every unsimulated axis of the 14-Dial Counterfactual Rule Tuner with zero legacy Wave 1A drift and zero stale Move-First `6P` targets:

- **Gap 1 — Decoupled Mechanics (`61` configs @ `N=36`, `15,372` games):**
  - **`No-Reshuffle` (`SuddenDeathOnly`) on `Choice`:** Virtually zero penalty (`mean Δ = -0.01` pts, `0.0–1.9%` SD with Replace-Hand) — `Choice` finishes cleanly inside 120 cards.
  - **`Target +1` on Kit 2 (`19/18/16`, unclamped `21 - P`):** Fixes 2P briskness (`21.7t → 26.2t`, `+6.9` Pacing, `0%` SD, raw `85.41` / shrunk `~83.5`).
  - **`HazardMoveMode::RicochetWallsStopVoid` ("Bounce walls, stop on Void"):** Beats `Stop` `4/4` times when walls penalize (`+2.35` pts; rescues Move-First `+6.92` vs full Ricochet), hurts `Mismatch-Only` (`-4.66`), and ties full `Ricochet` on Kit 2 (`81.03` vs `81.87`) — pure physical-feel choice.
  - **True 1-Edit `Deviance → Sanctuary + Know-How (RemoveOnly)`:** Drops `-1.16 ± 0.94` pts vs the 2-edit `RemoveAndDraw` buff across 27 matched Choice cells, tying true 1-edit `Know-How → Sanctuary` (`Δ = -0.17 ± 1.22`).
- **Gap 2 — Complete `{0, -1}³` Hazard Cube (`192` configs @ `N=24`, `32,256` games):** Across all 384 hazard-cube configs, `Mismatch -1` drives punishment sting (`Loss 8.3% → 27.2%`, `Δ -3.08` pts, zero Skill gain); `Dead-End -1` eliminates dead-end dodging (`0.69 → 0.00`) and lifts Arc; `Void -1` cuts Live-Goal Voiding `3×` and makes `Optional-Swap` coherent. Newcomer **`Dead-End Only (0/-1/0) + Auto-Replace`** led coherent Choice corners (`80.97` all-P, `83.53` 4/6P, `100%` gate pass, `#1` Arc `83.3`, `8.3%` Loss, `0.00` DEd), trading `~3×` higher voluntary `0`-pt Void cycling vs `Physical-Only`.
- **Gap 3 — Expanded Play Mat (`84` configs = `28` remaining Wave 2 configs × `{PM9, PM18, PM0}` @ `N=36`, `21,168` games):** Completes all `36/36` Wave 2 configs across all 4 boards (`0.0%` SD across all 252 runs). Confirms `Choice` is board-invariant (`98–100%` pass across all 4 boards), `Play-Move-Power` mildly improves on Play Mats (`77.69 → 79.04` on `PM0`), and **`Move-First` collapses on 37-hex Play Mats under both `Stop` (`33–60%` pass) and `Ricochet` (`22–33%` pass)** because `ReplaceToDiscard` removes the Sudden Death clock while forcing blind pre-repair movement (`p95 = 111–316t`).
- **Gaps 4 & 5 — Exact `3,024`-Config Full 3-Turn-Order Factorial (`708` Choice @ `N=24` + `2,180` remaining specs: `4,288` coherent cells @ `N=24` + `2,108` incoherent `0`-pt Void + `Optional-Swap` tail cells @ `N=8` + `56` Move-First `6P` refreshes = `399,856` games):**
  - **Turn Order (`756` coherent configs / `2,268` cells per Turn Order):** **`Choice Per Turn`** (`79.72`, `96.1%` pass, `32.5t`, `0.3%` SD) beats both `Play-Move-Power` (`73.89`, `81.8%` pass, `43.2t`, `6.6%` SD) and `Move-First` (`73.60`, `81.7%` pass, `36.9t`, `4.6%` SD) by **`+5.8` to `+6.1` pts**.
  - **Hazard Profile:** **`Physical-Only (0/-1/-1)`** is `#1` across all 3 Turn Orders (`Choice` tied `#1` at `80.83` w/ `100%` pass & `0.00` DEd; top 4/4 cores on `PMP` `76.94–77.77`; top 4/4 cores on `Move-First` `76.35–76.60`).
  - **Cross-Turn-Order Power Interactions:** Sanctuary lifts fixed turn orders by **`+3.28` pts** (`PMP` `74.96` vs `71.68`; `MF` `74.37` vs `71.09`). On `Move-First`, **`Know-How → Sanctuary` flips ahead of `Deviance → Sanctuary`** (`74.37` / `89.2%` pass vs `73.66` / `79.1%`) because active `Know-How` card deletion inflates pre-move Voids `+67%` (`2.92` vs `1.75`/game). On `Play-Move-Power`, explorer-protecting Sanctuary (`self-and-perim` `74.69` / `perim-inhab` `74.51` vs `perim-only` `73.57`) and `Command (target5)` (`74.77` vs `canon5` `73.20`, `-5.8t`) dominate because end-of-turn shields must protect parked explorers from `Command`/`Charm`. On `Choice`, Kits 1–4 remain unchanged and validated at high CRN precision.

---

## 7. Related Project Knowledge Base

- [`docs/research/board-game-fun-kb.md`](./research/board-game-fun-kb.md) — Primary-source tabletop game design knowledge base (Koster, Engelstein, Knizia, Garfield, Rosewater, Wehrle, Daviau, Stegmaier) mapped to Labyrinth Life.
- [`docs/research/agent-fun-games.md`](./research/agent-fun-games.md) — Research synthesis of papers and agent skills for prompting AI agents to iterate on *fun* games (PlayCraft, Recursive Game Creator, GAVEL, Anthropic's harness design, Claude game-design skills).
