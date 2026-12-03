# Labyrinth Life — Ruleset Audit & Balance Baseline

Evidence-backed findings from formal TLA+ model checking with [`everystate`](https://github.com/mattzcarey/everystate) (`spec/`) and 235+ headless AI playtests (`@labyrinth-life/engine`).

## 1. Formal Ruleset Gaps Found via `everystate` & Engine Stress Tests

### Gap 1 — Infinite Power Chains (`FAITH` / `WIT` / `LUST` / `GREED`)
- **Found by:** Exhaustive model checking of [`spec/PowerChains.tla`](../spec/PowerChains.tla) with [`spec/PowerChainsNaive.cfg`](../spec/PowerChainsNaive.cfg) (`everystate` fails at State 7 violating `BoundedChain`).
- **Mechanism:** The canonical 3-page rules PDF states that `FAITH`, `WIT`, and `LUST` can chain, without prohibiting re-invoking the same source:
  - A player whose Goal card contains `FAITH` can chain `FAITH → FAITH → FAITH …` indefinitely.
  - Standing on a maze card containing `WIT` allows `WIT → WIT → …` indefinitely.
  - Holding a card with `LUST` allows `LUST → LUST → …` indefinitely (since `LUST` does not discard the hand card).
  - Alternating chains (`FAITH → LUST → FAITH`) or unbounded `GREED` bonus plays can also stall turns indefinitely.
- **Engine Guard (`RulesetConfig.powerChainMode`):** Defaults to `'no-repeat-source'` (plus `greedChainLimit = 2` and `maxChainDepth = 8`). Verified exhaustively by [`spec/PowerChains.cfg`](../spec/PowerChains.cfg) (**291 distinct states, 0 errors**). Alternative `'no-repeat-power'` is also supported as a preset.

### Gap 2 — Turn-0 / Mid-Game Sealed-Maze Deadlock (1-Portal Cards)
- **Found by:** Headless playtest sweep (`seed: audit-no-negative-scores-14`, 3-player setup).
- **Mechanism:** The canonical 58 allowed tile loops in `seedGameCards.ts` include the 1-portal loop `['fork', 'loop', 'loop', 'loop', 'loop', 'loop']` (only 1 outer edge portal). When Player 1 places a 1-portal card at `(0, 0)` and Player 2 connects another 1-portal card to that single outer portal, **the entire maze perimeter has 0 open outer portals**. Player 3 cannot legally place a card during Setup (deadlock on Turn 0). The same seal can also occur mid-game whenever the final open outer portal is closed.
- **Engine Guard:** When no path-connected outer placement exists anywhere on the maze perimeter, `getLegalPlacementsForCard()` falls back to skyscraper stacking (if bounded) or adjacent placement to re-open the maze.
- **Recommended Rules/Deck Fix:** Consider either (a) excluding 1-portal tile loops in `isAllowedTileLoop()` (requiring ≥ 2 outer portals per card), or (b) adding an explicit rule forbidding placements that seal the last open path of the maze (with skyscraper fallback if forced).

### Gap 3 — Draw-Pile Exhaustion Edge Cases (`Sudden Death`, `Armageddon`, `Void`, `PHILOSOPHY`)
- **Found by:** Exhaustive model checking of [`spec/DeckExhaustion.tla`](../spec/DeckExhaustion.tla) with [`spec/DeckExhaustionNaive.cfg`](../spec/DeckExhaustionNaive.cfg) (`everystate` violates `NoEmptyArmageddonLoop` at State 23).
- **Mechanisms:**
  1. **Armageddon missed-draw leak:** If a player triggers `Armageddon` after playing a card on an empty draw pile and does *not* receive their end-of-turn draw after the reshuffle, repeated `Armageddon` cycles can drain all players' hands to `0` while `suddenDeath = FALSE`.
  2. **Void during Sudden Death:** Entering the void requires discarding your goal and drawing a new goal from the draw pile, which is empty in Sudden Death. Configurable in `RulesetConfig.voidOnEmptyDeck` (`'draw-discard'` | `'keep-goal'` | `'no-goal'`).
  3. **Empty Armageddon pool:** If all cards are inhabited or in hands/goals (`uninhabited + discard = 0`), Armageddon cannot replenish the deck; only Sudden Death is legal.
  4. **Skyscraper walled-off empty spaces:** On a space-constrained table (`boardRadiusLimit`), empty hexes completely walled off by `'wall'`/`'loop'` edges cannot accept path-connected cards. Skyscraper mode must trigger when no *legally connectable* void space remains, not merely when 0 empty hexes remain.
- **Verified Fix:** [`spec/DeckExhaustion.cfg`](../spec/DeckExhaustion.cfg) passes exhaustively (**234 distinct states, 0 errors**), and live traces from `@labyrinth-life/engine` pass `everystate conform` against [`spec/LabyrinthLife.tla`](../spec/LabyrinthLife.tla).

### Gap 4 — Unspecified Ruleset Nuances (Exposed as `RulesetConfig` Toggles)
- **`COMMAND` controller:** Does the active player or the target player choose fork branches and dead-end/void reorientations? (`commandController: 'active-player' | 'target-player'`)
- **Off-turn victory via `COMMAND`:** If `COMMAND` pushes an opponent to `targetPoints`, do they win immediately? (`commandCanWinOnOtherTurn: boolean`)
- **Negative score floor:** Can players drop below `0` points? (`allowNegativeScores: boolean`)
- **`STEALTH` multi-card scoring:** Crossing multiple cards' white regions — score every card entered or only the destination card? (`stealthScoring: 'all-entered' | 'destination-only'`)
- **Untouched-neighbor isolation (`KNOW-HOW` / `BRAWN` / `LOGIC`):** Canonical wording checks only *touched* cards; `'all-cards'` and `'single-component'` modes are available to test stricter connectivity.

---

## 2. Empirical AI Calibration & Balance Telemetry

### AI Difficulty Calibration (2P, 20 Games Each, Target 14)

| Matchup | Seat 1 Win % | Seat 2 Win % | Avg Turns |
|---|---:|---:|---:|
| `easy` vs `medium` | 0% | 100% | 57.3 |
| `medium` vs `hard` | 13% | 88% | 60.6 |
| `easy` vs `hard` | 0% | 100% | 40.3 |

### Ruleset Variant Sweep (3P Medium AI, 20 Games Each, Canonical Target 18)

| Preset | Completed | Avg Turns | Avg Win Score | Dead-Ends/G | Voids/G | Sudden Death | Seat Win % (P1/P2/P3) |
|---|---:|---:|---:|---:|---:|---:|---|
| `canonical` | 20/20 | 85.4 | 11.3 | 17.9 | 4.8 | 16/20 | 45% / 45% / 10% |
| `no-negative-scores` | 20/20 | 80.3 | 11.3 | 14.1 | 3.6 | 17/20 | 38% / 33% / 30% |
| `all-cards-connected` | 20/20 | 76.3 | 11.2 | 14.8 | 3.6 | 15/20 | 30% / 25% / 45% |
| `no-repeat-power-chain` | 20/20 | 84.0 | 8.0 | 16.4 | 4.8 | 18/20 | 18% / 48% / 35% |
| `nerf-gusto-command-4` | 20/20 | 81.2 | 11.2 | 14.8 | 3.4 | 15/20 | 23% / 43% / 35% |
| `tight-board-skyscraper` | 20/20 | 94.7 | 10.2 | 14.8 | 17.6 | 17/20 | 60% / 25% / 15% |

### Player Count Scaling (Canonical, 15 Games Each, Medium AI)

| Players | Canonical Target | Avg Turns (Range) | Avg Winning Score | Sudden Death Rate |
|---:|---:|---|---:|---:|
| 2P | 21 | 79.3 (51–95) | 15.4 | 60% (9/15) |
| 3P | 18 | 85.6 (41–151) | 11.3 | 80% (12/15) |
| 4P | 15 | 73.7 (35–89) | 10.0 | 73% (11/15) |
| 5P | 12 | 74.4 (39–98) | 10.3 | 60% (9/15) |
| 6P | 9 | 49.2 (27–89) | 8.8 | 27% (4/15) |

### 40-Game Canonical 3P Power Balance Table (Baseline Win Rate = 33.3%)

| Power | Uses / Game | Fizzle % | Win % When Used | Notes |
|---|---:|---:|---:|---|
| `curiosity` | 5.03 | 0.0% | 36.7% | Quietly high impact for escaping bad paths / dead-ends |
| `deviance` | 5.83 | 0.9% | 36.2% | Strong late-game board disruption |
| `stealth` | 8.35 | 25.1% | 35.6% | Highest fizzle rate (standing on `fork` tiles has no adjacent white space) |
| `know-how` | 5.97 | 0.0% | 35.5% | Consistent disruption |
| `gusto` | 9.75 | 0.0% | 35.1% | Most-picked positive tempo power |
| `command` | 10.25 | 0.0% | 34.7% | Most-picked power overall (leader disruption) |
| `brawn` | 5.63 | 0.0% | 34.7% | Solid positioning tool |
| `charm` | 7.20 | 0.0% | 34.5% | Frequent defensive / offensive disruption |
| `creativity` | 6.53 | 0.8% | 34.3% | Useful hand/board swap |
| `logic` | 5.35 | 0.0% | 33.7% | Balanced rotational utility |
| `lust` | 8.75 | 3.1% | 33.6% | High flexibility, occasional chain-guard fizzle |
| `greed` | 9.68 | 5.9% | 33.0% | High pick rate, well-bounded by `greedChainLimit = 2` |
| `luck` | 4.97 | 1.0% | 33.0% | Situational hand refresh |
| `faith` | 8.43 | 10.7% | 32.7% | 2nd highest fizzle rate (self-reference chain guard) |
| `philosophy` | 5.47 | 0.9% | 32.4% | Valuable when board drifts away from initial goal |
| `wit` | 7.85 | 7.0% | 31.5% | Slightly lower win lift; often duplicates nearby powers |

---

## 3. Top Actionable Design Takeaways for Next Balance Iteration

1. **Target point totals are high for 2P–4P:** 60%–80% of 2P–4P games exhaust the 120-card deck into Sudden Death before anyone reaches `21 / 18 / 15`, because random card entry is mildly deflationary (`+2` on ~23.3% matches vs `-1` on ~76.7% mismatches = `-0.30` EV plus `-1` dead-ends). Testing **lower targets (`15 / 13 / 11 / 10 / 9`)** or **`+3 / -1` matching rewards** in `Balance Lab` or `pnpm simulate` is a high-leverage next experiment.
2. **All 16 powers sit in a remarkably healthy band (`31.5%–36.7%` around `33.3%`):** No single power dominates once chain loops are guarded, though tempo/chaining powers (`COMMAND`, `GUSTO`, `GREED`, `LUST`, `FAITH`, `STEALTH`) are chosen roughly **2× as often** as board-shaping powers (`LUCK`, `CURIOSITY`, `LOGIC`, `PHILOSOPHY`, `BRAWN`).
3. **`STEALTH` fizzles 25% of the time** because `'fork'` sectors have zero unmarked white space — worth deciding whether that's desirable tactical texture or whether `STEALTH` should allow stepping off a fork into an adjacent sector's white space.
4. **Formal specs stay live in CI (`pnpm test` & `pnpm spec:check`):** Any future rule tweak can be tested simultaneously against `everystate` TLA+ invariants, `everystate conform` trace verification, and 100-game AI sweeps.
