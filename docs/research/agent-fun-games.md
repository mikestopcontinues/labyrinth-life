# Prompting & Harnessing AI Agents to Design Genuinely Fun Games

> **Status:** Research synthesis & design transfer for **Labyrinth Life** · **Checked:** 2026-12-03  
> **Scope:** Primary papers, open-source agent harnesses, and Claude/agent skills (2010–2026) addressing the gap between _technically runnable_ games and _genuinely engaging_ games, mapped directly onto `@labyrinth-life/engine`, its AI tiers, and `everystate` TLA+ specs.

## Executive Summary

Across 2024–2026 literature and practitioner harnesses, a clear consensus has replaced one-shot "make me a fun game" prompting:

1. **Fun is not a single prompt adjective — it is an iterative control signal.** Frontier models reliably generate runnable prototypes on the first pass, yet self-evaluate their own mediocre games generously and miss runtime/experiential failures. Every strong system separates **creation** from **playtesting** and **skeptical critique** across multiple rounds.
2. **Mastery, skill discrimination, and non-compensatory balance are the strongest computable proxies for engagement.** The leading 2026 frameworks operationalize "fun" via measurable learning curves across repeated episodes (**PlayCraft**), multi-policy trajectory comparison (**Recursive Game Creator**), skill-gap regret (**Designing Fun**), and harmonic-mean aggregation of board-game aesthetics (**GAVEL**, **Ludi/Ludii**).
3. **Optimal AI solvers diverge from human fun.** **Collins et al. (2025)** show that while reasoning models beat non-reasoning models at judging game "funness," alignment with human enjoyment is _non-monotonic_: agents closer to game-theoretic optimal drift away from human judgment. Headless search bots must therefore be paired with bounded/persona agents and blinded LLM/human experiential reports.
4. **Labyrinth Life already owns the hardest prerequisite.** Unlike browser/Godot projects that struggle with slow VLM/GUI playtesting, `@labyrinth-life/engine` executes deterministic headless games in milliseconds, already has three AI tiers (`easy`/`medium`/`hard`), configurable `RulesetConfig` presets, and formal `everystate` TLA+ specs. Adding fun-telemetry metrics, persona bots, a blinded episodic LLM playtester, and a skeptical A/B reviewer closes the full loop immediately.

---

## 1. Primary Sources: Papers, Benchmarks & Agent Skills

### 1.1 Experience-Driven & Iterative Game-Creation Papers (2025–2026)

| System / Paper                                                                          | Authors & Date                                                                                  | Primary Source                                                                                                                                                              | Core Mechanism                                                                                                                                                                                                                                        |
| --------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **PlayCraft**: _Designing Engaging Games from Agent Play Experience_                    | Weihao Cheng (Nov 2026)                                                                         | [arXiv:2611.26624](https://arxiv.org/abs/2611.26624) · [xt4d/PlayCraft](https://github.com/xt4d/PlayCraft)                                                                  | Vision-only **Player Agent** plays 10 episodes retaining episodic `lessons`; **Crafter Agent** diagnoses mastery gaps against beginner/intermediate/expert anchors and revises code.                                                                  |
| **Recursive Game Creator**: _An Agentic Product-Level Experience-Oriented Game Harness_ | Jiajun Chen, Haoyu Wu, Mingda Jia, Xihui Liu (Oct 2026)                                         | [arXiv:2610.08621](https://arxiv.org/abs/2610.08621)                                                                                                                        | 4-role studio (**Designer / Builder / Coding-Native Player / Experience-Oriented Reviewer**). Player writes reusable programmatic policies for fast multi-skill trajectories; blinded Reviewer fuses trajectories + visuals into preference records.  |
| **Play2Evolve**: _Playfulness as Feedback for Agentic Game Development_                 | Weijia Mao, Kevin Qinghong Lin, Zhen Fang, Danze Chen, Dongxing Mao, Mike Zheng Shou (Nov 2026) | [showlab/Play2Evolve](https://github.com/showlab/Play2Evolve) · [Project Page](https://showlab.github.io/Play2Evolve/)                                                      | 3-stage pipeline (**Initialization → Refinement → Evolution/RSI**) separating _Behavior Skill_ (play policy) from _Video Skill_ (visual material generation), selecting candidates via comparative replay.                                            |
| **RSIGame**: _Autonomous Agentic Game Development with Recursive Self-improvement_      | Wenyi Wu et al. (Sep 2026)                                                                      | [arXiv:2609.39045](https://arxiv.org/abs/2609.39045)                                                                                                                        | Dual-loop recursion: a **local** explore–diagnose–improve loop with an _evolving checklist_ (anti-overfitting) inside a **global** loop tracking best checkpoints and saturation/regression.                                                          |
| **Play2Code & PlaytestArena**: _GUI Agents for Continual Game Generation_               | Yixu Huang et al. (May 2026)                                                                    | [arXiv:2605.28258](https://arxiv.org/abs/2605.28258)                                                                                                                        | Rubric-blind GUI playtester interacts with live browser builds and feeds traceable gameplay logs through shared memory to a coding agent; benchmarked on 200 tasks / 8 genres (+37.1 pp over single-pass, +14.6 pp over agentic coding).              |
| **OpenGame & GameCraft-Bench**                                                          | Yilei Jiang et al. (Apr 2026); Tongxu Luo et al. (Jun 2026)                                     | [arXiv:2604.18394](https://arxiv.org/abs/2604.18394) · [leigest519/OpenGame](https://github.com/leigest519/OpenGame) · [arXiv:2606.17861](https://arxiv.org/abs/2606.17861) | OpenGame evolves a reusable _Template Skill_ + _Debug Skill_ verified on Build Health, Visual Usability, and Intent Alignment. GameCraft-Bench (140 Godot tasks) shows frontier agents score ≤41.46% one-shot; Recursive Game Creator reaches 77.89%. |

#### Step-by-Step Breakdown of the Two Most Transferable Agent Loops

**PlayCraft ([xt4d/PlayCraft](https://github.com/xt4d/PlayCraft), inspected directly from `player/prompts/*.md` and `prompts/*.md`):**

1. **Playing Stage (`player/prompts/{common,start,play,review}.md`):** A vision-based agent plays the rendered game strictly through human controls over repeated episodes (10 episodes/run; game resets, agent memory persists). It is _forbidden_ from inspecting source code, DOM, or host state. After each episode, it fills a 6-field **Player-Experience Report** (_Starting conditions, Progress, Final result, Decisions, Player's view, Learning_) and consolidates a pruned, non-contradictory `lessons[]` array for future episodes.
2. **Crafting — Design (`prompts/design.md`):** A separate Crafter reads `instruction.md`, prior `logs/history/{design,implementation}.md`, and current `logs/play-*/play.md`. It estimates the player's _baseline_ (zero-episode) abilities, forecasts beginner/intermediate/expert outcomes, compares them against **fixed mastery anchors** (beginner ≈ 10–30%, intermediate ≈ 50–70%, expert = 100% reference), and outputs a focused `logs/design.md` proposal.
3. **Crafting — Implementation (`prompts/implement.md`):** A separate pass derives acceptance criteria, reconciles `design.md` against source code, implements changes without silent omissions, verifies rendering in an isolated browser profile, and updates `instruction.md` with _only_ what players need to start (leaving depth to discovery).
4. **Mastery Evaluation (`arXiv:2611.26624`, §4.2):** Performance $z_e$ is normalized per game/method by the max outcome across 90 episodes (3 intelligence settings × 3 runs × 10 episodes) and scored via **Learning Gain** and OLS **Learning Slope** (borrowed from **Learn2Play Bench**, [arXiv:2610.08215](https://arxiv.org/abs/2610.08215)):

$$M_{\text{gain}} = 100(z_L - z_B), \quad z_B = \frac{1}{3}\sum_{e=1}^{3} z_e, \quad z_L = \frac{1}{3}\sum_{e=8}^{10} z_e$$

$$M_{\text{slope}} = 100 \frac{\sum_{e=1}^{10}(e - \bar{e})(z_e - \bar{z})}{\sum_{e=1}^{10}(e - \bar{e})^2}, \quad \bar{e} = 5.5$$

Across 10 2D/3D games, PlayCraft beats initial games by **+14.0 pp** (Medium) and **+21.9 pp** (High) macro-average $M_{\text{gain}}$, and beats code-analysis-only and fixed-policy baselines at every intelligence tier.

**Recursive Game Creator ([arXiv:2610.08621](https://arxiv.org/abs/2610.08621), §3):**

1. **Designer** expands user intent + prior preference records into a structured design graph (mechanics, feedback, progression, assets).
2. **Builder** implements the candidate version.
3. **Coding-Native Player** writes and executes _reusable programmatic policies_ spanning different skills and strategies directly against the game's API — avoiding slow, noisy per-frame GUI latency and gathering rich trajectory statistics (success rate, playtime, explored content, stop reasons).
4. **Experience-Oriented Reviewer** inspects trajectories + sampled screenshots **blinded to source code and version order**, instantiates game-specific criteria, strictly separates _observed behavior_ from _inferred preference_ and _user requests_, retains the better version, and writes structured revision priorities for the next Designer round.

---

### 1.2 Board-Game Fun Heuristics, Evolutionary Search & LLM Fun Evaluation

Because **Labyrinth Life** is a turn-based spatial board/card game rather than a twitch arcade game, board-game computational aesthetics are even more directly applicable:

| Work                                                                             | Authors & Date                                                                                                              | Primary Source                                                                                           | Key Method & Fun Signal                                                                                                                                                                                                                                                                                                                                                                                                |
| -------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Evolutionary Game Design (Ludi / Ludii)**                                      | Cameron Browne & Frederic D. Maire (2010)                                                                                   | _IEEE TCIAIG_ 2(1):1–16 · [DOI:10.1109/TCIAIG.2010.2041928](https://doi.org/10.1109/TCIAIG.2010.2041928) | Evaluated combinatorial board games via self-play aesthetic predictors (producing the published game _Yavalath_). Core findings: **uncertainty** (winner unclear until late), **drama** (comeback tension), **decisiveness**, **clarity**, and **permanence** predict human enjoyment — whereas excessive, erratic **lead-change frequency** correlates _negatively_ when it reflects noise rather than tactical arcs. |
| **GAVEL**: _Generating Games Via Evolution and Language Models_                  | Graham Todd, Alexander Padula, Matthew Stephenson, Éric Piette, Dennis J. N. J. Soemers, Julian Togelius (NeurIPS 2024)     | [arXiv:2407.09388](https://arxiv.org/abs/2407.09388)                                                     | Fine-tuned code LLM mutates/recombines Ludii L-GDL rules inside MAP-Elites QD (behavioral archive over ludemes). Uses a **4-stage hierarchical filter** + **harmonic mean** of 6 game-agnostic MCTS metrics (`balance`, `decisiveness`, `completion`, `agency`, `coverage`, `strategic_depth`).                                                                                                                        |
| **Evaluating Language Models' Evaluations of Games**                             | Katherine M. Collins, Cedegao E. Zhang, Graham Todd, Lance Ying, Joshua B. Tenenbaum, Thomas L. Griffiths et al. (Oct 2025) | [arXiv:2510.10930](https://arxiv.org/abs/2510.10930)                                                     | Benchmarks LLMs vs 450+ human judgments across 121 novel board games on _fairness_ and _funness_. Direct (non-CoT) judgments fail; reasoning traces converge on 5 factors (**balance, challenge, length, strategic richness, novelty**) yet still diverge ("jaggedness") in measuring and weighting them — and **near-optimal solvers fit human judgments worse** than bounded reasoners.                              |
| **Designing Fun**: _LLM-based Game Level Generation via Agent Gameplay Feedback_ | You-Zhe Xie, Yu-Hsuan Li, Cheng-Chih Tsai (2026)                                                                            | [Yu-Hsuan-1220/RL_Final_Project](https://github.com/Yu-Hsuan-1220/RL_Final_Project)                      | Trains an LLM with SFT + GRPO against 3 gameplay-grounded fun rewards: **regret** (strong-agent minus weak-agent performance), **interaction richness** (object/mechanic engagement), and **diversity** (structural/solution Hamming distance).                                                                                                                                                                        |
| **Learn2Play Bench**                                                             | Yibo Li et al. (Oct 2026)                                                                                                   | [arXiv:2610.08215](https://arxiv.org/abs/2610.08215)                                                     | Evaluates LLM learning on unfamiliar text games. Key empirical finding: **retaining full raw action-feedback logs** enables stronger episodic learning than summarizing them into abstract rules, and humans still out-explore LLM agents.                                                                                                                                                                             |

---

### 1.3 Practitioner Harnesses & Claude/Agent Skill Suites (2025–2026)

| Project / Post                                              | Author / Repo                                      | Primary Source                                                                                                                       | Distinguishing Patterns                                                                                                                                                                                                                                                                                                                                                                          |
| ----------------------------------------------------------- | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Harness Design for Long-Running Application Development** | Prithvi Rajasekaran, Anthropic Labs (Mar 24, 2026) | [anthropic.com/engineering/harness-design-long-running-apps](https://www.anthropic.com/engineering/harness-design-long-running-apps) | GAN-inspired **Planner / Generator / Skeptical Evaluator** with negotiated **Sprint Contracts**, live Playwright testing, and 4 explicit taste criteria (_Design Quality, Originality, Craft, Functionality_). Tested on a 2D retro game maker: solo run (20 min, \$9) had broken entity-runtime wiring; full harness (6 hr, \$200) shipped a playable editor + runtime.                         |
| **Claude Game Design Suite**                                | `baxatron-git` (2026)                              | [baxatron-git/claude-game-design-suite](https://github.com/baxatron-git/claude-game-design-suite)                                    | 22 medium-agnostic `SKILL.md` modules (explicitly covers tabletop/board games) orchestrated by Skill 0 (**Design Coherence Engine**). Encodes classic craft checks: _remove-the-reward_ core-loop test, 3–10× loop nesting, MDA + Quantic Foundry 12 motivations, dominant-vs-dead option matrices, and structured playtest protocols.                                                           |
| **Claude-Code-Game-Studios**                                | `Donchitos` (2026, ~42k ★)                         | [Donchitos/Claude-Code-Game-Studios](https://github.com/Donchitos/Claude-Code-Game-Studios)                                          | Virtual studio hierarchy with hard **Director Gates** (`CD-PLAYTEST` checking pillar drift via `APPROVE`/`CONCERNS`/`REJECT`), mandatory **`NOT ASSESSED — NO DATA`** verdict discipline (preventing false green passes without telemetry), seeded replay diffs per feature, and explicit anti-slop rules (no emoji art, no trivial win curves, handoff labeled _"Not yet played by a person"_). |

---

## 2. Prompting Patterns, Rubrics & Loops That Separate "Working" from "Fun"

Synthesizing the raw prompts and empirical ablations across all sources yields **five load-bearing patterns**:

### Pattern 1: Role Separation, Blinding & Skeptical Calibration

- **Never let the builder grade its own game.** Anthropic Labs observed models routinely praising obviously broken or bland builds — and even standalone evaluators initially spotted real bugs, then _talked themselves into approving anyway_.
- **Blind the playtester and reviewer to implementation bias:**
  - _PlayCraft_ forbids the Player Agent from reading source code or DOM.
  - _Play2Code_ makes the GUI playtester **rubric-blind** so it explores naturally instead of gaming checklist items.
  - _Recursive Game Creator_ blinds the Reviewer to **source code and version order** during A/B comparisons.
- **Calibrate skepticism explicitly:** Anthropic used few-shot graded examples with score breakdowns to stop evaluator drift; `Claude-Code-Game-Studios` enforces an explicit `NOT ASSESSED — NO DATA` verdict whenever required telemetry is missing (_"absence of evidence is never evidence of absence"_).

### Pattern 2: Operationalize "Fun" as Anchored Mastery & Skill Discrimination

Vague instructions (_"make the game more fun"_) produce superficial content bloat or cosmetic "juice." High-performing systems replace adjectives with **proficiency targets**:

- **PlayCraft's Proficiency Anchors (`prompts/design.md`):** Expert play defines 100%; beginners should achieve **10–30%** and intermediates **50–70%** under the _same rules_ (explicitly forbidding selectable difficulty levels as a substitute for in-game skill progression).
- **Skill-Gap Regret (`Designing Fun` & `GAVEL`):** Explicitly maximize separation between strong and weak policies ($V_{\text{strong}} - V_{\text{weak}}$ or MCTS-vs-random win rate `strategic_depth`), while ensuring weak policies still experience meaningful choices (`agency >= 0.5`).
- **Bounded-Rationality Guardrail (`Collins et al.`):** Because superhuman search agents drift away from human fun perception, evaluate skill curves across _multiple intelligence tiers_ (as PlayCraft does at Low/Medium/High) rather than tuning solely around an optimal solver.

### Pattern 3: Non-Compensatory Quantitative Rubrics + Experiential Diagnosis

Single weighted averages let a game score 95% on four metrics while hiding one game-ruining flaw (e.g., 80% stalemate/Sudden Death or 0% agency).

- **Hierarchical Hard Gates + Harmonic Mean (`GAVEL`):**
  1. Hard fail gates first: `¬compilable → -3`, `¬playable → -2`, `random_balance < 0.5 ∨ random_agency < 0.5 → -1`.
  2. For survivors, aggregate normalized metrics (floored at `0.01`) via **harmonic mean**:
     $$f(g) = \mathrm{hmean}(v_{\text{balance}}, v_{\text{decisiveness}}, v_{\text{completion}}, v_{\text{agency}}, v_{\text{coverage}}, d_{\text{depth}})$$
     Any single collapsed dimension drags the entire score down.
- **Separate _Drama_ from _Chaos_ (`Browne & Maire`):** Track both **outcome uncertainty / comeback tension** (good) and **erratic lead-change churn** (bad when driven by noise rather than decisions).
- **Keep Raw Traces Alongside Summaries (`Learn2Play Bench` + `Recursive Game Creator`):** Summaries lose causal failure signatures. Pair aggregate telemetry with concrete turn-level traces and blinded experiential reports that distinguish _observed facts_ from _inferred causes_.

### Pattern 4: Split Design Diagnosis from Implementation, With Regression Memory

- **Two-phase crafting (`PlayCraft`):** `prompts/design.md` must diagnose gaps, consider multiple directions, justify one coherent change, and forecast beginner/intermediate/expert impact _before_ `prompts/implement.md` touches code. Implementers may not silently drop requirements or add unrequested features.
- **Anti-overfitting recursion (`RSIGame` + `Anthropic`):** Maintain an **evolving checklist** of discovered failure modes (local loop), retain the **best verified checkpoint** and detect metric saturation/regression (global loop), and force the Designer to explicitly decide between **refining** the current direction vs **pivoting** (Anthropic).
- **Identity & simplicity preservation (`PlayCraft`):** _"Evaluate supporting rules by the learning benefit they add and the complexity they introduce. Consider whether a simpler, more unified design could achieve the same benefit."_ Never change core objectives mid-loop.

### Pattern 5: Explicit Anti-Slop & Pillar-Drift Constraints

- **Weight originality & coherence above baseline competence (`Anthropic`):** LLMs already pass basic technical craft; rubrics must explicitly name and penalize clichés/defaults and reward deliberate structural choices.
- **Core-Loop & Option-Viability Tests (`claude-game-design-suite`):**
  - _Remove-the-reward test:_ Is the core turn action still interesting without points?
  - _Dominant-vs-dead matrix:_ Balance does not mean equal numbers — it means **every option has a context where it is the right choice**, with no strictly dominant or dead picks.
- **Pillar-Drift Gate (`Claude-Code-Game-Studios`):** After playtesting, a Creative Director review checks whether locally "sensible" tweaks eroded the game's core fantasy (`APPROVE` / `CONCERNS` / `REJECT`).

---

## 3. Concrete Application to Labyrinth Life

### 3.1 Where Labyrinth Life Stands Today (Evidence from Code & Audit)

Inspecting [`packages/engine/src/simulate.ts`](../../packages/engine/src/simulate.ts), [`packages/engine/src/ai.ts`](../../packages/engine/src/ai.ts), [`packages/engine/src/ruleset.ts`](../../packages/engine/src/ruleset.ts), [`packages/engine/src/trace.ts`](../../packages/engine/src/trace.ts), and [`docs/ruleset-audit.md`](../ruleset-audit.md) shows that Labyrinth Life already has an unusually strong foundation for agent-driven fun iteration:

- **What already exists (verified in code):**
  - Deterministic headless engine (`createGame`, `applyAction`, `getLegalActions`, `validateStateInvariants`) running at `<15 ms/game` (`ai.ts:205`).
  - Parameterized `RulesetConfig` validated by Valibot (`ruleset.ts`) with 20+ balance levers (`stepsPerMove`, `gustoSteps`, `commandSteps`, `matchPoints`, `mismatchPoints`, `deadEndPenalty`, `allowNegativeScores`, `targetPointsByPlayerCount`, `connectivityMode`, `powerChainMode`, `commandController`, `stealthScoring`, `voidOnEmptyDeck`, `greedChainLimit`, `boardRadiusLimit`, `disabledPowers`).
  - Three calibrated AI tiers (`easy`, `medium`, `hard`) plus `everystate` TLA+ specs (`spec/LabyrinthLife.tla`, `spec/PowerChains.tla`, `spec/DeckExhaustion.tla`) and `everystate conform` trace verification (`trace.ts`).
- **What existing telemetry already flags as fun/balance friction (`docs/ruleset-audit.md`):**
  1. **Low target decisiveness (60–80% Sudden Death in 2P–4P):** Because random tile entry has `-0.30` EV (`+2` on ~23.3% matches vs `-1` on ~76.7% mismatches) plus `-1` dead-ends, most 2P–4P games exhaust the 120-card deck rather than finishing via a thrilling race to `targetPoints`.
  2. **Steep seat-order skew in 3P canonical (`45% / 45% / 10%`):** Seat 3 wins only 10% of 3P canonical games (compared to `38% / 33% / 30%` under `no-negative-scores`).
  3. **Binary skill cliff rather than PlayCraft's 10–30% / 50–70% / 100% curve:** In 2P calibration, `easy` vs `medium` is `0% / 100%` (hard shutout), while `medium` vs `hard` is `13% / 88%`. We currently lack normalized score-efficiency tracking and a `random` baseline to tell whether beginners are learning or just getting crushed into negative scores.
  4. **Choice concentration & fizzle friction:** Tempo/chain powers (`COMMAND`, `GUSTO`, `GREED`, `LUST`, `FAITH`, `STEALTH`) are picked ~2× as often as board-shaping powers (`LUCK`, `CURIOSITY`, `LOGIC`, `PHILOSOPHY`, `BRAWN`), and `STEALTH` fizzles **25.1%** of the time on `'fork'` sectors.
  5. **Unmeasured fun dimensions in `SimulationReport`:** `simulate.ts` tracks turns, final win score, seat win rates, dead-ends, voids, Sudden Death/Armageddon counts, and per-power use/fizzle/win-lift — **it does not yet measure agency, drama/uncertainty, lead-lock timing, comeback rate, runaway-leader rate, board coverage, or a non-compensatory composite score.**

---

### 3.2 Target Architecture: The Labyrinth Life Fun-Iteration Loop

We can combine **GAVEL** (hard gates + harmonic-mean board-game fitness), **Browne & Maire** (drama/uncertainty), **Recursive Game Creator** (coding-native persona policies + blinded reviewer), **PlayCraft** (episodic LLM player + 2-stage design/implement crafter), and **RSIGame** (evolving checklist + checkpoint retention) around our existing engine and `everystate` specs:

```mermaid
flowchart TD
    G0["Gate 0: Formal Safety (everystate TLA+ & conform + validateStateInvariants)"]
    T1["Track A: Fast Headless Cohort (random/easy/medium/hard + Persona Policies)"]
    T2["Track B: Blinded LLM Episodic Player (5-10 games, raw journal + lessons)"]
    M["Fun Telemetry Vector + Harmonic-Mean Fitness (GAVEL + Browne-Maire + PlayCraft)"]
    R["Skeptical Reviewer / CD-PLAYTEST Gate (Blinded A/B vs Best Checkpoint)"]
    D["Crafter: Design Diagnosis (design.md, single hypothesis + mastery forecast)"]
    I["Crafter: Ruleset / Engine Patch (RulesetConfig or scoped change + pnpm check)"]
    H["Human Validation in apps/playtest (Balance Lab)"]

    I --> G0
    G0 -->|"FAIL: reject (-3/-2)"| D
    G0 -->|"PASS"| T1
    G0 -->|"PASS"| T2
    T1 --> M
    T2 --> M
    M --> R
    R -->|"APPROVE & beats checkpoint"| H
    R -->|"CONCERNS / REJECT + checklist update"| D
    D --> I
```

---

### 3.3 Concrete Upgrade Plan (4 Actionable Layers)

#### Layer 1: Extend `SimulationReport` (`packages/engine/src/simulate.ts`) with Computable Fun Metrics

Add per-turn snapshots inside `runSingleGame()` (cost: negligible, still `<20 ms/game`) to compute a normalized `[0.01, 1]` fun vector alongside existing stats:

| Metric                              | Inspiration                         | Exact Computation in `@labyrinth-life/engine`                                                                                                                                                                                                                                                                                                                                        | Target Signal                                                                               |
| ----------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------- |
| **Target Decisiveness**             | GAVEL / Browne–Maire                | Fraction of games ending via `score >= targetPoints` (not Sudden Death timeout or tie).                                                                                                                                                                                                                                                                                              | Raise 2P–4P from `20–40%` toward `70–90%`.                                                  |
| **Seat Balance**                    | GAVEL                               | $1 - (\max_i w_i - \min_i w_i)$ across seats (averaged over `N >= 100` matched seeds).                                                                                                                                                                                                                                                                                               | Penalize 3P `45/45/10%` skew (`0.65`) vs `no-negative-scores` (`0.92`).                     |
| **Agency (Non-Trivial Choices)**    | GAVEL / Core Loop                   | Fraction of decision phases with `getLegalActions(state).length >= 2` _and_ top-2 action evaluations differing by `< delta` (genuine close choices, not forced or trivially dominated moves).                                                                                                                                                                                        | High meaningful decision density; flag auto-pilot turns.                                    |
| **Uncertainty & Drama**             | Browne & Maire (2010)               | Track leader & score margin every turn. Measure: (a) **Lead-Lock Fraction** = `turnWinnerTookFinalLead / totalTurns` (higher = suspense lasts deeper into game); (b) **Comeback Rate** = % of games where eventual winner trailed by `>= 3` pts after turn 5; (c) **Erratic Lead-Change Rate** = lead flips per turn (penalize chaotic flip-flopping separately from comeback arcs). | High lead-lock fraction (`0.55–0.85`) + healthy comeback rate, without chaotic noise.       |
| **Hopeless-Laggard Rate**           | `claude-game-design-suite`          | % of player-turns in the second half of a game where a player trails the leader by `> 60%` of `targetPoints` (or sits at `<= -4` points).                                                                                                                                                                                                                                            | Minimize dead-player-walking turns.                                                         |
| **Power Diversity & Fizzle Health** | `Designing Fun` / Balance Analyst   | Normalized Shannon entropy $H / \ln(16)$ of non-fizzled power selections across the 16 powers, penalized by max single-power fizzle rate (`STEALTH` currently 25.1%).                                                                                                                                                                                                                | Prevent 6 tempo powers from crowding out the 10 spatial/hand powers.                        |
| **Board Spatial Coverage**          | GAVEL                               | Fraction of placed maze tiles entered by `>= 1` explorer during the game.                                                                                                                                                                                                                                                                                                            | Ensures maze building interacts with movement rather than producing dead periphery.         |
| **Skill Gradient & Mastery Curve**  | PlayCraft / `Designing Fun` / GAVEL | Ladder win-rate & normalized score-progress matrix across `random` → `easy` → `medium` → `hard`. Check smooth monotonicity (no flat luck-fest where `random` beats `medium`, and no unrecoverable cliff where `easy` reaches `< 10%` of `hard`'s progress).                                                                                                                          | Smooth progression across tiers; tracks both win rate and PlayCraft-style progress anchors. |
| **Composite Fitness**               | GAVEL                               | Hard gate (`invariantFailures === 0 && gamesTimedOut === 0`), then **harmonic mean** of the normalized metrics above.                                                                                                                                                                                                                                                                | Prevents optimizing one metric (e.g., shorter games) at the expense of balance or depth.    |

#### Layer 2: Add Coding-Native Persona Policies (`packages/engine/src/ai.ts`)

Following **Recursive Game Creator** (`arXiv:2610.08621`) and **Holmgård/Togelius procedural personas**, add 4–5 lightweight heuristic personas (reusing `evaluateStateForPlayer` with distinct weight vectors) plus a `random` baseline:

- **`builder`** — prioritizes goal-matching card placement and clean path extension.
- **`disruptor`** — overweights `COMMAND`, `DEVIANCE`, `BRAWN`, `CHARM`, and opponent-outlook suppression.
- **`chainer`** — hunts `FAITH` / `LUST` / `WIT` / `GREED` combos and high-tempo turns.
- **`nomad`** — embraces voids, `PHILOSOPHY` goal pivots, `CURIOSITY`, and `STEALTH` leaps.

**Why this matters:** Running a round-robin persona matrix immediately implements `claude-game-design-suite`'s **Dominant Strategy vs. Dead Option** test. If `chainer` beats every other persona across all seats and board sizes, chaining is dominant; if `nomad` never wins, goal-pivoting/voids need stronger payoff.

#### Layer 3: Add a Blinded Episodic LLM Playtester (PlayCraft + Learn2Play Bench)

Heeding **Collins et al. (`arXiv:2510.10930`)** — search bots cannot tell you when a rule _feels_ tedious, opaque, or unfair:

- Expose a compact text/JSON turn renderer from `@labyrinth-life/engine` showing _only_ what a human seated at the table sees (public board topology, visible paths/dead-ends/voids, own hand, own secret goal, scores, legal actions, and last turn's event log). **Hide** source code, `RulesetConfig` diffs, and internal AI heuristic weights.
- Run an LLM player against `medium` bots for **5–8 sequential games** (game resets, agent retains **raw recent turn logs + consolidated `lessons[]`**, applying both PlayCraft and Learn2Play Bench's finding that raw traces outperform rule-only summaries).
- Require PlayCraft's 6-field post-game journal (_Starting conditions, Progress, Final result, Decisions, Player's view, Learning_) plus two Labyrinth-Life-specific prompts:
  - _"Which turn felt most tense or rewarding, and why?"_
  - _"Which rule, power, or board state felt confusing, unfair, or like an empty choice?"_
- Track the LLM player's $M_{\text{gain}}$ and $M_{\text{slope}}$ across episodes 1→8 as a **human-like learnability proxy**.

#### Layer 4: Run a 4-Role Agent Iteration Loop With `everystate` as Gate 0

1. **Gate 0 (Formal Invariant Check — automated):** Every candidate ruleset or engine patch must pass `pnpm check`, `pnpm spec:check` (`spec/PowerChains.tla`, `spec/DeckExhaustion.tla`, `spec/LabyrinthLife.tla`), and `everystate conform` on recorded traces. No candidate with a deadlock, card-conservation breach, or infinite chain enters playtesting.
2. **Crafter — Design Pass (`design.md`):** Given the lowest-scoring harmonic-mean dimension, persona matrix, blinded LLM journals, and prior `logs/history`, propose **one focused, testable change** (never kitchen-sink edits). Must state:
   - The target fun bottleneck and evidence.
   - Expected impact on `easy`/`medium`/`hard` + persona matchups.
   - Explicit **identity guardrails** (preserve 120-card unique-loop deck, 16 powers, hexagonal path-building loop; no artificial rubber-banding that ruins strategic clarity).
3. **Crafter — Implement Pass (`implementation.md`):** Implement as a `RulesetConfig` preset (or scoped mechanic/deck tweak), run `N = 100` matched-seed headless simulations across 2P–6P + persona matrix + 5-episode blinded LLM playtest.
4. **Skeptical Reviewer / `CD-PLAYTEST` Gate:** Compare Candidate vs Best Retained Checkpoint **blinded to which is newer**. Enforce:
   - `NOT ASSESSED — NO DATA` if any required simulation or `everystate` check was skipped.
   - Reject if any harmonic-mean sub-metric regresses beyond noise or if LLM journals reveal pillar drift (_"feels like a take-that grief-fest rather than labyrinth navigation"_).
   - Append newly discovered edge cases (e.g., 1-portal perimeter seals) to a persistent **RSIGame-style evolving checklist** so future iterations cannot reintroduce them.
   - Hand off top Pareto rulesets to **human playtesting** in `apps/playtest` (`Balance Lab`), explicitly marked _"Not yet human-verified."_

---

### 3.4 Immediate High-Leverage Experiments to Queue First

Directly combining [`docs/ruleset-audit.md`](../ruleset-audit.md) with the framework above yields five clean, falsifiable experiments already supported (or 1-lever away) in `RulesetConfig`:

| #   | Bottleneck (Observed)                                        | Candidate Lever                                                                                                            | Primary Fun Metric Expected to Move                                          | Pillar / Regression Watch                                                                                |
| --- | ------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| 1   | 60–80% Sudden Death in 2P–4P (deflationary `-0.30` entry EV) | Lower `targetPointsByPlayerCount` (`15/13/11/10/9`) **vs** raise `matchPoints: 3` (`+3 / -1`)                              | **Target Decisiveness** (`20–40% → 75%+`) & **Avg Turns**                    | Ensure games don't end before the maze grows large enough for spatial tactics (`Coverage`, `Lead-Lock`). |
| 2   | 3P Seat-3 wins only 10%; runaway negative spirals            | `allowNegativeScores: false` (already dropped 3P seat skew to `38/33/30%` in audit)                                        | **Seat Balance** & **Hopeless-Laggard Rate**                                 | Check whether flooring at 0 weakens `COMMAND` / dead-end threat (`Drama`, `Strategic Depth`).            |
| 3   | `STEALTH` fizzles 25.1% on `'fork'` tiles                    | Allow `STEALTH` from a fork to step into an adjacent sector's white space, or compare `stealthScoring: 'destination-only'` | **Power Diversity / Fizzle Health**                                          | Verify `STEALTH` doesn't become dominant (`chainer`/`nomad` win rate).                                   |
| 4   | Tempo powers picked ~2× board-shaping powers                 | Test `gustoSteps: 4, commandSteps: 4` and/or `greedChainLimit: 1`, `powerChainMode: 'no-repeat-power'`                     | **Power Entropy** & **Persona Balance** (`builder` vs `chainer`/`disruptor`) | Watch `Avg Winning Score` (audit showed `no-repeat-power-chain` dropped win score from `11.3 → 8.0`).    |
| 5   | 1-portal cards cause Turn-0 / mid-game perimeter seals       | Exclude 1-portal loops in `isAllowedTileLoop()` (`>= 2` outer portals) vs forbid sealing the last open outer portal        | **Agency** & **Zero Fallback Deadlocks**                                     | Check whether removing 1-portal loops weakens `dead-end` trap play (`Drama`, `Dead-Ends/Game`).          |

---

## 4. Open Questions & Uncertainties

- **Proxy-to-Human Calibration (Unverified for Labyrinth Life):** Every cited paper stresses that automated metrics (PlayCraft's $M_{\text{gain}}$, GAVEL's harmonic mean, Browne & Maire's drama, Recursive Game Creator's trajectory preferences) are _filters and hypotheses_, not substitutes for human table play. Once 2–3 Pareto-dominant ruleset presets emerge from the headless + LLM loop, a blind human A/B playtest in `apps/playtest` is required to confirm which metric weights best predict real enjoyment for Labyrinth Life.
- **Turn-Based Adaptation of PlayCraft's Mastery Anchors:** PlayCraft's 10–30% / 50–70% / 100% anchors were calibrated on single-player real-time browser games. For a competitive multiplayer board game like Labyrinth Life, translating those anchors into _expected score velocity_ (points/turn against a fixed `medium` field) and _multi-tier win-rate spacing_ will need one calibration sweep before freezing target thresholds.

---

## References

1. Cheng, W. (2026). _PlayCraft: Designing Engaging Games from Agent Play Experience_. [arXiv:2611.26624](https://arxiv.org/abs/2611.26624) · Code & prompts: [github.com/xt4d/PlayCraft](https://github.com/xt4d/PlayCraft)
2. Chen, J., Wu, H., Jia, M., & Liu, X. (2026). _Recursive Game Creator: An Agentic Product-Level Experience-Oriented Game Harness_. [arXiv:2610.08621](https://arxiv.org/abs/2610.08621)
3. Mao, W., Lin, K. Q., Fang, Z., Chen, D., Mao, D., & Shou, M. Z. (2026). _Play2Evolve: Playfulness as Feedback for Agentic Game Development_. [github.com/showlab/Play2Evolve](https://github.com/showlab/Play2Evolve) · [showlab.github.io/Play2Evolve](https://showlab.github.io/Play2Evolve/)
4. Wu, W., Fu, M., You, J., et al. (2026). _RSIGame: Autonomous Agentic Game Development with Recursive Self-improvement_. [arXiv:2609.39045](https://arxiv.org/abs/2609.39045)
5. Huang, Y., Li, B., Li, N., et al. (2026). _GUI Agents for Continual Game Generation (PlaytestArena & Play2Code)_. [arXiv:2605.28258](https://arxiv.org/abs/2605.28258)
6. Jiang, Y., Hu, J., Xiao, Q., et al. (2026). _OpenGame: Open Agentic Coding for Games_. [arXiv:2604.18394](https://arxiv.org/abs/2604.18394) · [github.com/leigest519/OpenGame](https://github.com/leigest519/OpenGame)
7. Luo, T., Wang, R., Bi, J., et al. (2026). _GameCraft-Bench: Can Agents Build Playable Games End-to-End in a Real Game Engine?_ [arXiv:2606.17861](https://arxiv.org/abs/2606.17861) · [github.com/tongxuluo/gamecraft-bench](https://github.com/tongxuluo/gamecraft-bench)
8. Li, Y., Qiu, J., Zheng, Z., et al. (2026). _Learn2Play Bench: How Well Do LLM Agents Learn from Experience in Unfamiliar Environments?_ [arXiv:2610.08215](https://arxiv.org/abs/2610.08215)
9. Todd, G., Padula, A., Stephenson, M., Piette, É., Soemers, D. J. N. J., & Togelius, J. (2024). _GAVEL: Generating Games Via Evolution and Language Models_. NeurIPS 2024. [arXiv:2407.09388](https://arxiv.org/abs/2407.09388)
10. Collins, K. M., Zhang, C. E., Todd, G., Ying, L., Tenenbaum, J. B., Griffiths, T. L., et al. (2025). _Evaluating Language Models' Evaluations of Games_. [arXiv:2510.10930](https://arxiv.org/abs/2510.10930)
11. Browne, C., & Maire, F. D. (2010). _Evolutionary Game Design_. IEEE Transactions on Computational Intelligence and AI in Games, 2(1), 1–16. [DOI:10.1109/TCIAIG.2010.2041928](https://doi.org/10.1109/TCIAIG.2010.2041928)
12. Xie, Y.-Z., Li, Y.-H., & Tsai, C.-C. (2026). _Designing Fun: LLM-based Game Level Generation via Agent Gameplay Feedback_. [github.com/Yu-Hsuan-1220/RL_Final_Project](https://github.com/Yu-Hsuan-1220/RL_Final_Project)
13. Rajasekaran, P. (2026, Mar 24). _Harness design for long-running application development_. Anthropic Engineering. [anthropic.com/engineering/harness-design-long-running-apps](https://www.anthropic.com/engineering/harness-design-long-running-apps)
14. `baxatron-git`. (2026). _Claude Game Design Suite_ (22 `SKILL.md` modules). [github.com/baxatron-git/claude-game-design-suite](https://github.com/baxatron-git/claude-game-design-suite)
15. `Donchitos`. (2026). _Claude-Code-Game-Studios_. [github.com/Donchitos/Claude-Code-Game-Studios](https://github.com/Donchitos/Claude-Code-Game-Studios)
