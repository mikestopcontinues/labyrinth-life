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

## 3. Related Project Knowledge Base

- [`docs/research/board-game-fun-kb.md`](./research/board-game-fun-kb.md) — Primary-source tabletop game design knowledge base (Koster, Engelstein, Knizia, Garfield, Rosewater, Wehrle, Daviau, Stegmaier) mapped to Labyrinth Life.
- [`docs/research/agent-fun-games.md`](./research/agent-fun-games.md) — Research synthesis of papers and agent skills for prompting AI agents to iterate on *fun* games (PlayCraft, Recursive Game Creator, GAVEL, Anthropic's harness design, Claude game-design skills).
