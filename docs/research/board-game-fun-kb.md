# Board Game Design Knowledge Base for Labyrinth Life

## Purpose and Boundaries

This document is a durable, primary-source-backed design reference for iterating on **Labyrinth Life**—a 2–6 player hexagonal tile-laying, directional path-navigation, and card-power board game. It synthesizes established tabletop design theory, comparative mechanics from classic spatial/path games, scaling mathematics, asymmetric power-balancing patterns, and a quantitative + qualitative diagnostic playbook tailored to our engine and Balance Lab.

**Authoritative boundaries:**
- **Formal ruleset invariants and baseline empirical telemetry** live in [`docs/ruleset-audit.md`](../ruleset-audit.md).
- **Executable ruleset toggles and presets** live in [`packages/engine/src/ruleset.ts`](../../packages/engine/src/ruleset.ts).
- **AI evaluation heuristics and simulation metrics** live in [`packages/engine/src/ai.ts`](../../packages/engine/src/ai.ts) and [`packages/engine/src/simulate.ts`](../../packages/engine/src/simulate.ts).
- This document owns **design rationale, theoretical frameworks, cross-game lessons, and testable hypotheses**—not decided rule changes. Proposed rules tweaks remain hypotheses until validated via Balance Lab simulations, `everystate` specs, and human playtests.

---

## 1. Core Pillars of Great Board Games

### 1.1 Fun as Pattern Learning, Chunking, and Grokking
- **Primary source:** Raph Koster, *A Theory of Fun for Game Design* (2005).
- **Core principle:** Fun is the neurochemical reward for decoding patterns that sit between **unreadable noise** (frustration) and **solved predictability** (boredom). Players internalize complex rules through **chunking** (compressing low-level operations into a single mental unit) until they **grok** the system (intuitive mastery). Once a game is fully grokked with no deeper layer left to discover, the *Mastery Paradox* kicks in and fun evaporates.
- **Failure modes:**
  - *Noise wall:* Too many disconnected micro-rules or opaque probabilities prevent beginners from forming reliable chunks.
  - *Flat ceiling:* Once a single dominant heuristic solves every turn, veterans stop learning.
- **Labyrinth Life lens:** Pairing 58 hex path topologies with $C(16,2) = 120$ two-power cards guarantees the board never becomes statically solvable. The real risk is on the *noise* side: counting 5 stepping-stone portals across twisted sectors (`wall`, `loop`, `east`, `west`, `fork`) while tracking 2 Goal powers and 16 card powers can overwhelm early chunking unless visual affordances and heuristics stay crisp.

### 1.2 Interesting Decisions, Heuristics, and Incentive Alignment
- **Primary sources:** Sid Meier ("a series of interesting decisions"); George Skaff Elias, Richard Garfield, and K. Robert Gutschera, *Characteristics of Games* (2012); Mark Rosewater, *Twenty Years, Twenty Lessons* (GDC 2016).
- **Core principles:**
  - **State vs. directional heuristics** (*Characteristics of Games*): Good games let beginners quickly form *state heuristics* ("am I ahead or in trouble?") and *directional heuristics* ("what generally improves my position?"), then let experts discover when to break those heuristics.
  - **Make the fun part also the correct strategy to win** (Rosewater, Lesson #13): Players implicitly trust that striving to win will lead them to the game's best moments. If optimal play is stalling, avoiding risk, or spamming a repetitive denial loop, players will do it—and blame the game for being boring.
  - **Fighting against human nature is a losing battle** (Rosewater, Lesson #1): Design around how humans naturally behave (immediacy bias, wanting to trigger cool combos, disliking dead turns) rather than scolding them with rules to play "properly."
  - **Restrictions breed creativity** (Rosewater, Lesson #18): Tight constraints produce sharper, faster, more creative turns than wide-open sandboxes.
  - **Don't confuse "interesting" with "fun"** (Rosewater, Lesson #5) and **Your audience is good at recognizing problems and bad at solving them** (Lesson #19): Intellectual elegance (or a tester's suggested patch) does not automatically translate into tabletop joy.
- **Failure mode:** A mathematically clever card-power matrix whose optimal strategy turns out to be "never sculpt the maze; just spam `COMMAND` on whoever is ahead until Sudden Death."

### 1.3 Scoring Systems as Behavioral Engines
- **Primary source:** Reiner Knizia (*"When playing a game, the goal is to win, but it is the goal that is important, not the winning"*); case studies *Tigris & Euphrates* (1997) and *Indigo* (2012).
- **Core principle:** The scoring function *is* the strategy. Rather than bolting on rules to forbid undesirable behavior, reshape the scoring gradient so the desired behavior is naturally rewarded. In *Tigris & Euphrates*, scoring only your *weakest* color turns abundant points in one color into a warning sign and relieves late-game AP by clarifying priorities. In *Indigo*, shared exit gates force relational math—you cannot score without deciding *which* opponent you are willing to help.
- **Labyrinth Life lens (observed math):** Each of the 16 powers appears on 15 cards out of 120. Removing a player's 2-power Goal card leaves 119 cards: $14 + 14 = 28$ cards share a power with that Goal ($28/119 \approx 23.53\%$), and 91 cards do not ($76.47\%$). Under canonical `+2` match / `-1` mismatch scoring:
  $$\text{EV}_{\text{random entry}} = 0.2353(+2) + 0.7647(-1) = -0.294\text{ pts/card}$$
  before even counting `-1` dead-end penalties! That deflationary baseline explains why **60%–80% of canonical 2P–4P games exhaust the 120-card deck into Sudden Death** before anyone reaches `21 / 18 / 15` (`docs/ruleset-audit.md`). Mechanically, the scoring gradient currently makes movement feel like **penalty avoidance** unless a player already sits inside a curated Goal cluster.

### 1.4 Loss Aversion, Endowment, and Framing
- **Primary sources:** Geoff Engelstein, *Achievement Relocked: Loss Aversion and Game Design* (2020); Geoff Engelstein & Isaac Shalev, *Building Blocks of Tabletop Game Design* (2019).
- **Core principles:**
  - **Loss aversion:** Psychologically, losing 1 point hurts roughly twice as much as gaining 1 point feels good.
  - **Endowment effect:** Once players possess points, hand cards, or a carefully built route, having them stripped away generates disproportionate resentment.
  - **Framing:** Presenting a neutral event as "you lose `-1` point" feels radically harsher than framing an equivalent mathematical spread as "`+0` on mismatch, `+3` on match."
  - **Feedback loops:** *Positive feedback* (rich-get-richer) accelerates resolution but risks early runaway leaders and hopeless trailing players. *Negative feedback* (rubber-banding / leader punishment) preserves drama but, if over-tuned, triggers regret and stretches games into a slog.
- **Labyrinth Life lens:** Canonical rules combine `-1` on ~76.5% of random card entries, `-1` on dead-ends, and uncapped negative scores (`allowNegativeScores: true`). In human play, dropping from `2` to `-3` in a single unlucky turn creates intense loss-aversion sting—even when mathematically recoverable. Notably, in `docs/ruleset-audit.md`, simply clamping scores at `0` (`no-negative-scores`) reduced 3P average turns (`85.4 → 80.3`) and flattened seat win-rate skew (`45/45/10% → 38/33/30%`) without inflating winning scores (`11.3`).

### 1.5 Input vs. Output Randomness and Productive Variance
- **Primary sources:** Geoff Engelstein (*GameTek* / *Ludology* / GDC); Richard Garfield (*Luck vs. Skill* lectures at NYU Game Center & ITU Copenhagen; *Characteristics of Games*).
- **Core principles:**
  - **Input randomness** occurs *before* the player decides (drawing a hand of 3 cards, board setup). It supports agency: players feel clever solving the puzzle they were dealt.
  - **Output randomness** occurs *after* the player commits (rolling dice to see if an attack hits, or stepping into the Void and drawing a blind Goal card from the deck). Unmitigated output randomness creates suspense and stories, but too much undermines strategic planning.
  - **Luck and skill are orthogonal, not zero-sum** (Garfield): Good variance increases replayability, lowers mental fatigue, and lets underdogs upset veterans occasionally—unlike **"Rando-Chess"** (late-game arbitrary randomness that erases prior skill).
- **Labyrinth Life lens:** Hand draws and card pairings are healthy *input randomness*. Stepping into the Void and blindly drawing a new Goal is *output randomness*—thrilling when you are escaping a dead board, punishing if a `COMMAND` forces you into the Void right before winning and replaces a rich Goal with a zero-match brick. Offering a small mitigation (e.g., *draw 2 Goal cards, pick 1, discard the other*—turning Void redraw into light input randomness) preserves drama while protecting agency.

### 1.6 Emotional Arc, Pacing, and the "Jerk Limit"
- **Primary source:** Rob Daviau (*Legacy* GDC talks, *Board Game Design Lab*, *SeaFall* post-mortems).
- **Core principles:**
  - **Micro-arc within one session:** A memorable tabletop session needs a distinct opening (orientation & exploration), escalating mid-game (board density & tactical entanglement), and a decisive sprint to the climax—*before* cognitive fatigue sets in.
  - **Mechanical simplicity fuels drama:** Keep the base loop lean so players spend mental energy reading the table and savoring twists rather than consulting edge-case rules.
  - **Controlling the "jerk limit":** Limit how freely players can repeatedly grief a single opponent; unbounded take-that turns interpersonal tension into resentment and stalls the session arc.

### 1.7 Multiplayer Politics: Bash-the-Leader vs. Intentional Kingmaking
- **Primary sources:** Elias, Garfield & Gutschera (*Characteristics of Games*); Cole Wehrle, *"King Me": A Defense of King-Making in Board Game Design* (GDC 2019; *Root*, *Pax Pamir*, *Oath*).
- **Core principles:**
  - **Bash-the-leader** emerges automatically in free-for-all games with transparent scores and targeted disruption. Used lightly, it is an organic catch-up mechanism; left unchecked, it creates crab-bucket equilibrium where whoever peaks first gets dogpiled until a random second-place player slips across the line.
  - **Kingmaking** (a mathematically eliminated player deciding the winner) is treated as a flaw in Euro-style optimization games, whereas Wehrle reframes it as a *feature* in explicitly political games—giving trailing players ongoing agency as power brokers *if* the social contract prepares players for negotiation and betrayal.
- **Labyrinth Life lens:** Because Labyrinth Life has completely open scores, open Goals, and direct leader-disruption (`COMMAND`, `CHARM`), it naturally invites playful mischief and light bash-the-leader. The danger is **stalling without politics**: if bashing the leader (`COMMAND` for `-3` or `-4`) is *more efficient* than advancing yourself (because random movement EV is negative!), the whole table plays crab-bucket defense until Sudden Death. Keep advancement **strictly higher EV than pure sabotage** so targeting the leader is a tactical spice, not the dominant strategy.

### Summary Matrix: Core Pillars

| Pillar | Primary Source | Classic Failure Mode | Labyrinth Life Diagnostic |
|---|---|---|---|
| **Pattern & Chunking** | Koster (*Theory of Fun*) | Visual/rule noise blocks intuition; or flat solved meta | Can novices trace 5 steps & spot a Goal play in `< 10s`? |
| **Incentive Alignment** | Rosewater (*20 Lessons* #1, #13, #18) | Optimal play is defensive/boring | Is sculpting the maze as optimal as spamming `COMMAND`/`GUSTO`? |
| **Scoring as Strategy** | Knizia (*Tigris*, *Indigo*) | Scoring rewards turtling or punishes core verb | Canonical entry EV is `-0.294` → movement feels punitive |
| **Loss Aversion** | Engelstein (*Achievement Relocked*) | Constant `-1` ticks cause frustration & early quits | Track negative-turn % and negative-score spirals |
| **Randomness & Agency** | Engelstein; Garfield (*Luck vs. Skill*) | "Rando-Chess" invalidates prior play | Void blind Goal draw is unmitigated output randomness |
| **Pacing & Jerk Limit** | Daviau (GDC / *Legacy* talks) | Dragged-out ending; repeated leader griefing | Sudden Death triggers in 60%–80% of 2P–4P games |
| **Multiplayer Politics** | Elias et al.; Wehrle (*King Me*) | Endless crab-bucket stall with no decisive finish | Advancement EV must exceed pure disruption EV |

---

## 2. Tile-Laying & Spatial Path Games: What Makes Them Sing (and What Kills Fun)

### 2.1 Lessons from Canonical Reference Games

| Reference Game | Core Spatial Verb | Why It Sings | Primary Failure Mode / AP Trigger | Direct Lesson for Labyrinth Life |
|---|---|---|---|---|
| ***Tsuro*** (Tom McMurchie) | Place tile ahead of token; follow continuous paths immediately | Escalating spatial dread; tiny hand (3) keeps turns brisk; shrinking space forces dramatic climax | Tracing multi-tile cascades 2–3 turns ahead | **Immediate spatial payoff** (place *then* glide) makes every placement visceral; finite space accelerates endgame tension. |
| ***Carcassonne*** (Klaus-Jürgen Wrede) | Draw 1 tile, place to match edges, commit limited worker | Irrevocable commitment + **shared-edge dilemma** (your castle is my target); Draw-1 eliminates hand-comparison AP | Counting optimal multi-feature farm/city placements on huge boards | Shared infrastructure creates interactive tension without cruel "take that." Limit per-turn placement search space. |
| ***Indigo*** (Reiner Knizia) | Lay hex path tiles to route gems to **shared** edge gates | Pure hex-flow elegance; every tile solves two problems (advance yours, deflect theirs); zero-sum sniping feels clever, not mean | Calculating opponent counter-tiles on shared routes | Hex path tiles shine when **one placement creates dual-purpose spatial interaction** (offense + defense in a single tile). |
| ***Cascadia*** (Randy Flynn) | Draft habitat + wildlife pair into private hex tableau | Deep pattern satisfaction; open market lets players plan during opponents' turns | Multi-variable optimization paralysis (comparing 4 scoring rules) | **Pre-turn planning** cuts perceived downtime dramatically, provided the board doesn't invalidate your plan every single turn. |
| ***Labyrinth*** (Max Kobbert) | **Shift a row/column BEFORE moving** your explorer | Electric "aha!" turnarounds—one board shift turns a dead end into a clear sprint to treasure *on the same turn* | Visually verifying whether a shift connects a winding path | **Order of operations is destiny:** shifting the maze *before* moving rewards spatial creativity immediately. |
| ***Saboteur*** (Frédéric Moyersoen) | Lay tunnel cards + sabotage tools/dead-ends | Playful spatial mischief (routing around a dead-end T-junction) | "Broken tool" lockouts skip turns and feel un-fun | **Spatial mischief** (redirecting paths) is hilarious; **turn-denial / fizzle** feels awful. |
| ***Root*** (Cole Wehrle) | Asymmetric factions sharing a tight clearing map | High spatial friction forces constant cross-player entanglement and memorable table stories | Rules overhead; table-balance dependence | Spatial proximity creates drama automatically; unbounded sprawl dilutes interaction. |

### 2.2 What Makes Spatial Path Games Sing
1. **Immediate spatial causality (the *Tsuro* / *Labyrinth* principle):** The peak tactile joy of a path game is modifying geometry and *watching your piece immediately ride the new path*. In Labyrinth Life's canonical turn sequence (**Move 5 → Play Card → Activate Power**), your explorer moves *before* you place a card or trigger `LOGIC`/`BRAWN`/`DEVIANCE`. Your spatial craftsmanship sits exposed for an entire round before paying off. Reversing or splitting the sequence (e.g., **Play Card → Move → Power**, or letting board-shaping powers trigger *before* movement) is one of the highest-leverage design levers to test.
2. **Dual-purpose placements (the *Indigo* / *Carcassonne* principle):** Great tile turns don't force a dry binary between "help myself" and "hurt someone else." When explorers share tight corridors, placing a single hex card can simultaneously open a Goal-matching lane for you and turn an opponent's fork into a dead end.
3. **Legible spatial chunking:** Players must be able to read a 5-step trajectory at a glance. Clear visual contrast between `fork` hubs, `loop` rebounds, `east`/`west` curves, and `wall` dead-ends (plus hover path-preview in `apps/playtest`, and high-contrast stepping stones on physical print cards) keeps Koster's chunking smooth.
4. **Escalating spatial entanglement (Infinite Playmat vs. Bounded Table):**
   - **Open / Infinite Playmat (`boardRadiusLimit: null`):** Maximizes organic exploration and tabletop spectacle, and avoids forced skyscraper rules. *Risk:* At 2P–3P, explorers drift into separate wings of the maze, turning a lively interactive game into parallel solitaire while making perimeter Voids easy to reach.
   - **Tight Bounded Playmat (`boardRadiusLimit: 2`, Skyscraper Mode):** Forces intense spatial overlap. *Observed risk (`docs/ruleset-audit.md`):* At radius 2 in 3P, `tight-board-skyscraper` exploded Voids/game from `4.8` to `17.6`, stretched average turns from `85.4` to `94.7`, and spiked Player 1 win rate to `60%`! Why? A 2-ring hex board (19 spaces) has a huge perimeter-to-interior ratio (12 of 19 hexes are on the rim!), so explorers constantly bounce into the Void, churning their Goals faster than they can score.
   - **Design synthesis:** An **adaptive soft boundary** (e.g., radius `3` = 37 hexes for 2P–4P, radius `4` = 61 hexes for 5P–6P—which fits neatly on a standard dining table!) preserves interior routing while keeping explorers entangled enough for dual-purpose placements and late-game skyscraper drama.

### 2.3 What Kills Fun in Tile-Laying Games (and Concrete Mitigations)
1. **Combinatorial Analysis Paralysis (AP):**
   - *Math of the trap:* With 3 hand cards × 20 open perimeter portals × 6 rotations = **360 legal placements**, followed by 2 power choices, followed by global board targets (`DEVIANCE` can choose $\binom{n}{2} \times 36$ swap+rotation pairs!), a perfectionist player can freeze for minutes.
   - *Mitigations:*
     - **Proximity/locality constraints** (Rosewater Lesson #18: *restrictions breed creativity*): e.g., test restricting `play-card` to within radius 1–2 of an explorer (or any edge adjacent to an inhabited card or its neighbors) once the board exceeds a threshold, or scoping `LOGIC`/`BRAWN`/`DEVIANCE` to cards within distance 2 of *any* explorer. Fewer irrelevant far-corner options = faster, punchier, more interactive turns!
     - **Heuristic-friendly scoring:** When intuitive plays are within ~90% of mathematically exhaustive plays, players play briskly by instinct.
     - **Pre-turn planning:** Keep end-of-turn draw (already canonical) so players hold their 3 cards during opponents' turns.
2. **Irrelevant far-board clutter:** On large open tables, cards placed 4 hexes away from all explorers become dead visual noise. Encouraging play near active explorers—or allowing `Armageddon` / skyscraper stacking to prune stale outer rings—keeps the live play area tight and legible.
3. **Interactive mischief vs. un-fun lockout:** Redirecting an opponent onto a `fork` or spinning a card with `LOGIC` creates laughs and memorable table stories (*Saboteur* tunneling). Forcing repeated `-1` bleeding, negative scores, or `25%` power fizzles (`STEALTH` on forks) feels like administrative punishment.

---

## 3. Scaling Duration & Tension Consistently Across 2P–6P

### 3.1 The Scaling Equation: Total Turns, Turns per Player, and Downtime
Drawing on Jamey Stegmaier's Stonemaier scaling guidelines and *Characteristics of Games*:
- **Wall-clock duration** scales with **Total Table Turns**: $T_{\text{total}} = R \times N$, where $R$ is rounds per player and $N$ is player count.
- **Individual engine/arc satisfaction** scales with **Rounds per Player** ($R = T_{\text{total}} / N$). Too few rounds ($R < 6$) feels abrupt; too many ($R > 25$) feels repetitive.
- **Perceived downtime** scales with $(N - 1) \times t_{\text{turn}}$. Moving from 2P to 6P multiplies downtime by **5×** if turn length stays constant!

### 3.2 Why Canonical 2P–6P Scaling Currently Diverges
In Labyrinth Life, the **120-card deck acts as a fixed shared turn clock**. Setup deals 5 cards per player (1 Goal + 1 Setup Card + 3 Hand), leaving $120 - 5N$ cards in the draw pile:

| Players ($N$) | Remaining Draw Pile | Canonical Target | Observed Avg Turns (`docs/ruleset-audit.md`) | Avg Rounds / Player | Avg Win Score | Sudden Death Rate |
|---:|---:|---:|---:|---:|---:|---:|
| 2P | 110 | 21 | 79.3 (51–95) | ~39.7 | 15.4 | **60%** |
| 3P | 105 | 18 | 85.6 (41–151) | ~28.5 | 11.3 | **80%** |
| 4P | 100 | 15 | 73.7 (35–89) | ~18.4 | 10.0 | **73%** |
| 5P | 95 | 12 | 74.4 (39–98) | ~14.9 | 10.3 | **60%** |
| 6P | 90 | 9 | 49.2 (27–89) | ~8.2 | 8.8 | **27%** |

Look closely at what this table reveals:
1. **The deck clock, not the point race, is ending 2P–5P games.** Because random card entry is deflationary (`-0.294` EV) and leader-bashing (`COMMAND`) suppresses frontrunners, players score far too slowly to hit `21 / 18 / 15 / 12` before ~75–85 total turns drain the deck. Only 6P (`target = 9`) routinely finishes by points—and as a result, **6P is actually 43% shorter in total turns than 3P** (`49.2` vs `85.6`)!
2. **2P–3P drags to 30–40 rounds per player**, with extreme variance (`41–151` turns at 3P when `Armageddon` recycles the deck).
3. **Board-setup survival decays as $1/N$:** At 2P, only 1 opponent acts before your next turn; at 6P, 5 opponents alter the board, drop `COMMAND`/`CHARM` on the leader, and burn through cards between your turns.
4. **First-player / early-seat advantage is pronounced:** In 3P canonical (`docs/ruleset-audit.md`), Seat 1 / Seat 2 / Seat 3 win rates were `45% / 45% / 10%` (and `60% / 25% / 15%` in `tight-board-skyscraper`). Without equal-turns endgame resolution or minor late-seat compensation, whoever triggers `targetPoints` (or benefits from Sudden Death tiebreaks) first gains a structural edge.

### 3.3 Five Concrete Levers for Consistent 2P–6P Duration & Tension
1. **Make Point Races Win ≥ 80% of Games (Fix Scoring EV First):**
   - Raise net movement EV into mildly positive territory so skilled routing reliably climbs toward the finish line (e.g., `+3` match / `-1` mismatch → random EV `+0.06`, skilled routing `+1.5` to `+2.5`/turn; or `+2` match / `0` mismatch with `-1` dead-end penalty only).
   - Treat Deck Exhaustion (`Sudden Death` / `Armageddon`) as a rare dramatic safety valve (`< 15–20%` of games), not the standard ending.
2. **Target a Consistent Total-Turn Envelope Across 2P–6P:**
   - Pick a target tabletop duration—for example, **30–45 minutes** (roughly **36–54 total table turns** assuming ~40–50 seconds/turn):
     - 2P: ~36–44 turns (~18–22 rounds/player)
     - 3P: ~42–51 turns (~14–17 rounds/player)
     - 4P: ~44–52 turns (~11–13 rounds/player)
     - 5P: ~45–55 turns (~9–11 rounds/player)
     - 6P: ~42–54 turns (~7–9 rounds/player)
   - Empirically measure average leader points-per-turn $r(N)$ under the updated scoring economy in Balance Lab, then solve directly for $\text{Target}(N)$ so all five player counts land inside the same total-turn band (rather than using a linear `-3` step formula `21/18/15/12/9` that ignores bash-the-leader nonlinearity).
3. **Scale the Shared Deck / Setup Density by $N$ (When Needed):**
   - Just as *Ticket to Ride*, *7 Wonders*, and *Dominion* trim decks/supplies at lower player counts, if 2P–3P games still stall on rare low-scoring seeds, capping the 2P/3P draw pile (e.g., removing a balanced random 24–30 cards at 2P so the clock tightens proportionally) guarantees a crisp upper bound on session length without harming the $C(16,2)$ feel.
4. **Add Out-of-Turn Engagement to Slash 5P–6P Downtime (Stegmaier / *Monopoly* Principle):**
   - The best cure for 6P downtime is making *other players' turns* matter to you. Candidate mechanics to prototype:
     - **Target-controlled `COMMAND` (`commandController: 'target-player'`):** You force an opponent to move 5 tiles, *they* choose intersections and dead-end flips—keeping them actively engaged off-turn while softening "take that" feel-bads.
     - **Sympathy / Resonance Micro-Trigger (exploratory):** Whenever *another* player places a card matching one of your Goal powers (or moves onto your Goal card's twin), you can optionally reorient your explorer or gain a small bonus—turning every 6P turn into a moment everyone watches!
5. **Equal-Turns Final Round & Late-Seat Balance:**
   - When a player hits `targetPoints`, test finishing the current round so every seat gets equal turns (highest score wins, tiebreak by earliest to reach or fewest dead-ends), OR grant later seats a minor setup perk (e.g., draw 6 keep 5 at setup for seats 3–6, or choose setup explorer placement order in snake draft: `1 → N` for card placement, `N → 1` for explorer placement!). Snake-draft setup is zero-overhead, zero-component, and battle-tested across modern Eurogames (*Catan*, *Terra Mystica*, *Brass*).

---

## 4. Balancing Asymmetric & Situational Powers

### 4.1 Diagnosing the 2× Pick-Rate Gap in Labyrinth Life
From the 40-game canonical 3P sweep in `docs/ruleset-audit.md`, the 16 powers split cleanly into two usage tiers—yet their win rates tell a surprising story:

| Tier & Family | Powers | Uses / Game | Fizzle % | Winner-Use Rate (33.3% baseline) | Structural Role |
|---|---|---:|---:|---:|---|
| **Tier 1A: Zero-Latency Tempo** | `command`, `gusto`, `greed`, `stealth` | `8.35 – 10.25` | `0% – 25.1%` | `33.0% – 35.6%` | Immediate points, immediate disruption, or extra turn *right now* |
| **Tier 1B: Meta-Chaining / Flexibility** | `lust`, `faith`, `wit` | `7.85 – 8.75` | `3.1% – 10.7%` | `31.5% – 33.6%` | Converts into Tier 1A tempo or best available option |
| **Tier 2A: Explorer Reorientation** | `charm`, `curiosity` | `5.03 – 7.20` | `0.0%` | `34.5% – 36.7%` | Highest win rate (`curiosity` **36.7%**) despite lowest pick rate! |
| **Tier 2B: Board Manipulation** | `creativity`, `know-how`, `deviance`, `brawn`, `logic` | `5.35 – 6.53` | `0.0% – 0.9%` | `33.7% – 36.2%` | High clutch impact (`deviance` **36.2%**), but 1-round payoff latency |
| **Tier 2C: Hand / Goal Filtering** | `philosophy`, `luck` | `4.97 – 5.47` | `0.9% – 1.0%` | `32.4% – 33.0%` | Purely indirect setup; zero immediate board/score swing |

**Critical engineering finding—separate structural causes from measurement artifacts:**
1. **Real structural cause (1-round latency):** Because canonical turns execute **Move → Play Card → Activate Power**, Tier 1A powers (`GUSTO`, `COMMAND`, `GREED`, `STEALTH`) cash out **synchronously this turn** with zero interruption risk. Tier 2B board-shaping powers (`LOGIC`, `BRAWN`, `DEVIANCE`, `KNOW-HOW`, `CREATIVITY`) only alter *next turn's* path, exposing the setup to $N - 1$ opponents before it pays off. Humans suffer from the exact same temporal discounting and loss-aversion bias!
2. **AI heuristic artifact (`packages/engine/src/ai.ts`):** Three biases in the current `medium` AI artificially amplify the 2× gap:
   - `POWER_BASE_UTILITY` hardcodes a prior preference for tempo powers (`gusto: 3.4, greed: 3.2, stealth: 2.9, command: 2.7` vs. `brawn: 1.8, logic: 1.5, deviance: 1.4, luck: 1.3`).
   - `evaluateStateAfterResolution()` scores `GUSTO`/`COMMAND` movement outlook at `×10 / ×9` immediate weight, while next-turn board setups are weighted only `×3.5` on `medium` (and `medium` completely omits `sumOtherOutlook`, so offensive board sabotage via `LOGIC`/`BRAWN`/`DEVIANCE` is invisible to `medium` AI!).
   - `pruneCandidateActions()` caps `medium` AI power-resolution search to only **14 sampled actions** out of 100+ legal `DEVIANCE`/`BRAWN`/`LOGIC` board mutations, frequently missing the best spatial combo!
   - **Rule of thumb:** Always audit and debias the simulator's policy before rebalancing game rules off AI pick rates.

### 4.2 Six Proven Design Patterns to Make Board-Shaping & Utility Powers Sing

#### Pattern 1: Modal / Split-Card Framing (Leverage Labyrinth Life's Built-In Superpower)
- **Primary source:** Mark Rosewater on *Magic: The Gathering* split cards and modal spells.
- **Principle:** Because every Labyrinth Life card carries **two powers**, situational utilities do *not* need equal raw pick rates to be great design! A situational power like `CURIOSITY` or `PHILOSOPHY` behaves like the clutch half of a split card: you pass on it 65% of the time, and the 35% of the time it rescues you from a `-4` dead-end spiral or pivots your Goal onto a rich cluster, it feels *heroic*.
- **Target band:** Healthy modal powers should be chosen **~30%–70%** of the time when offered on a played card (not 50% flat, and never `< 15%`).

#### Pattern 2: Turn-Order Reversal ("Shape-Then-Move")
- **Primary source:** Max Kobbert's *Labyrinth* + Rosewater Lesson #13 (*Make the fun part the correct strategy*).
- **Principle:** If players **Play Card (and optionally trigger board-shaping) → Move 5** instead of **Move 5 → Play Card → Power**, every spatial manipulation (`LOGIC`, `BRAWN`, `DEVIANCE`, `CREATIVITY`, `KNOW-HOW`, `CURIOSITY`) drops from **1-round latency to zero latency**! You rotate a tile, align a Goal-matching highway, and *immediately* sprint down it for `+6` points before anyone can touch it.
- **Tradeoff to test:** Placing before moving makes `play-card` immediately rewarding (stronger *Tsuro*/*Labyrinth* feel), while `GUSTO` becomes a true "double move" and `COMMAND` stays crisp. Check whether `Move → Play` vs `Play → Move` increases or decreases AP (since players can test placements directly against their own 5-step route right now).

#### Pattern 3: Cantrip / Tempo Riders (Action-Economy Equalization)
- **Primary source:** *Magic: The Gathering* cantrips; modern action-economy balancing (*Dune: Imperium*, *Wingspan*, *Terraforming Mars*).
- **Principle:** Pure setup/filtering powers feel slow when they consume your entire turn's power slot for zero immediate tempo. Attaching a **small, thematic tempo rider** eliminates the "wasted turn" tax without turning utility into raw damage:
  - `LOGIC` (rotate uninhabited card) → *+ optionally reorient your explorer* **or** *+ move 2 tiles*.
  - `BRAWN` (move uninhabited card) → *+ move 2 tiles* (or allow moving an **inhabited** card with its explorer riding along!).
  - `CURIOSITY` (reorient self) → *+ move 2–3 tiles immediately* (turns a defensive turnaround into an instant counterattack!).
  - `LUCK` (discard hand, draw 3) → *draw 4, discard 1* (selection > blind replacement) **or** *immediately gain a `GREED`-lite bonus play of a drawn card with no power*.
  - `PHILOSOPHY` (swap goal from hand + draw) → *if standing on a card matching your new Goal, immediately score `+2`* (rewards timing the philosophical epiphany spatially!).
- **Guardrail:** *Never* attach free draw/tempo riders to already-dominant Tier 1A powers (`GUSTO`, `COMMAND`, `GREED`), or you amplify snowballing.

#### Pattern 4: Lenticular Upgrades (Simple Text, Deep Tactical Ceiling)
- **Primary source:** Mark Rosewater (*Lenticular Design*).
- **Principle:** Raise a power's ceiling and excitement *without* adding rules paragraphs by unlocking deeper spatial interactions from the same crisp verb:
  - What if `LOGIC` can rotate **any** card—including an **inhabited** card (spinning an opponent's or your own explorer around on a turntable!)? One-word rule change ("any maze card" instead of "uninhabited"), zero extra complexity, massive *Labyrinth*-style joy!
  - What if `KNOW-HOW` (discard an uninhabited card) lets you **put it into your hand** (then discard down to 3) instead of sending it straight to the discard pile? Suddenly `KNOW-HOW` is simultaneously maze demolition *and* targeted hand-sculpting!

#### Pattern 5: Fix High-Fizzle Friction Points
- **Primary source:** Rosewater Lesson #1 (*Don't fight human nature*) and Lesson #14 (*Don't be afraid to be blunt*).
- **Observed pain points (`docs/ruleset-audit.md`):**
  - `STEALTH` fizzles **25.1%** of the time because `'fork'` sectors have zero adjacent unmarked white space. *Clean fix:* Allow `STEALTH` from a `fork` to step through any adjacent sector's white space, or grant a fallback 2-tile move so players never feel cheated by tile geometry.
  - `FAITH` (`10.7%`) and `WIT` (`7.0%`) fizzle when chain guards block self-loops. *Clean fix:* In rules/UI, clearly disallow choosing a power that has no legal non-loop target (or grant a `+1` step / reorient fallback if both powers on Goal/inhabited tile are locked).

#### Pattern 6: Soften Dominant Tempo/Disruption Outliers Precisely
- Rather than gutting beloved explosive powers (`GUSTO`, `COMMAND`, `GREED`), tune their amplitude:
  - Test `gustoSteps = 4` and `commandSteps = 4` (already showed tighter balance and shorter turns in `nerf-gusto-command-4`).
  - Test `commandController: 'target-player'` (reduces un-counterable leader-bashing while keeping `COMMAND` tactically potent for pushing opponents off setups or into tight corners).
  - Keep `greedChainLimit = 1` or `2` so `GREED` delivers a thrilling surge without solitaire turn-hogging.

---

## 5. Diagnostic Checklist & Telemetry Playbook for Labyrinth Life

Use this checklist whenever evaluating a ruleset change in `pnpm simulate`, `BalanceLabModal.tsx`, `everystate`, and live human playtests.

### 5.1 Quantitative Telemetry Targets (Balance Lab & `packages/engine/src/simulate.ts`)

| Metric | Status in Engine | Current Canonical Baseline (3P / 2P–6P) | Target Healthy Band | What Violation Signals |
|---|---|---|---|---|
| **Target-Victory Rate** (`1 - suddenDeathRate`) | Available (`suddenDeathGames`) | `20%–40%` (2P–5P), `73%` (6P) | **`≥ 80%`** across all 2P–6P | Deck clock is overriding the point race (scoring EV too low or targets too high) |
| **Cross-Player-Count Duration Ratio** (`max(avgTurns)/min(avgTurns)`) | Derived across 2P–6P sweeps | `85.6 / 49.2 = 1.74×` | **`≤ 1.35×`** (target band `~36–54` total turns) | Inconsistent tabletop feel across player counts |
| **Turn-Length Variance (`SD / Mean`)** | *Proposed addition* | Wide (`41–151` at 3P) | **`CV ≤ 0.25`**, `p95 ≤ 1.5 × median` | Unbounded `Armageddon` / crab-bucket stalls |
| **Seat-Advantage Skew** (`max |seatWinRate - 1/N|`) | Available (`seatWinRates`) | `+11.7%` / `-23.3%` in 3P (`45/45/10%`) | **`≤ 6%`** at $n \ge 100$ games | First-player bias; test equal-turns final round or snake-draft setup |
| **Close-Finish Margin** (`(score_1st - score_2nd) / target`) | *Proposed addition* (currently only full spread `max - min`) | Only `avgScoreSpread` tracked | **Median `≤ 20%`** (1–3 pts) | Blowouts or runaway leaders if `> 35%` |
| **Lead Changes & Midpoint Comeback Rate** | *Proposed addition* | Not yet tracked | **`≥ 2.5` lead changes/game**; **`25%–45%`** winners trailed at turn 50% | Flat runaway snowball (`< 15%` comebacks) or pure chaos (`> 65%` comebacks) |
| **Net Move EV & Punitive-Turn Rate** | *Proposed addition* | Theoretical random EV `-0.294` | **Net move EV `+0.4` to `+1.2`**; **`< 35%`** net-negative turns | Loss-aversion slog (players feel punished for moving) |
| **Conditional Power Pick Rate** (`chosen / offered`) | *Proposed addition* (currently raw `uses/game`) | ~`2×` raw gap (`4.97` vs `10.25`) | **`25%–75%`** when offered (under debiased `hard` AI) | Dead modal half (`< 20%`) or auto-pick outlier (`> 80%`) |
| **Power Conditional Win Lift** (`WR_used - WR_declined`) | Partially available (`winnerUseRate`) | `31.5% – 36.7%` (healthy!) | Within **`±4%`** of `1/N` | Overpowered/underpowered ceiling (separate from pick frequency!) |
| **Power Fizzle Rate** | Available (`fizzleRate`) | `STEALTH 25.1%`, `FAITH 10.7%` | **`< 5%`** for every power | Unintuitive edge-case frustration |
| **AP / Branching Factor Proxy** (`median` / `p95` legal actions) | *Proposed addition* | Up to `250+` capped in AI | Track delta when testing locality constraints | Combinatorial explosion causing human freeze-ups |
| **Skill Gradient** (`hard` vs `medium` vs `easy` WR) | Available via mixed-difficulty sims | 2P: `med > easy` 100%, `hard > med` 88% | **`65%–85%`** across 3P–4P | Too random (`< 55%`, "Rando-Chess") or too punishing for novices (`> 95%`) |
| **Formal Invariant & Conformance Pass** | Available (`everystate`, `validateStateInvariants`) | `0` invariant errors | **`0` errors** on every candidate ruleset | Deadlock, infinite chain, or deck-leak regression |

### 5.2 Qualitative Human-Playtest Lenses (What Bots Cannot Measure)
Simulation optimizes equilibrium; humans experience **emotion, legibility, and social friction**. Check these five lenses in every live table or `apps/playtest` session:
1. **The 5-Second Glance Test (Koster chunking):** Can a first-time player trace their 5-step move and spot a matching Goal card in under 10 seconds without miscounting portals?
2. **The "Ooh!" Moment Count (Daviau micro-arc):** Did the game produce at least 2–3 audible table reactions—a clever spatial redirect, a clutch `CURIOSITY`/`DEVIANCE` turnaround, or a tense race finish?
3. **The 5P–6P Phone Test (Stegmaier downtime):** During a 5- or 6-player game, are inactive players watching the active explorer's path, or checking out until their turn returns?
4. **The Groan vs. Laugh Ratio (Engelstein loss aversion & *Saboteur* mischief):** When players lose points or get disrupted by `COMMAND`/`CHARM`, do they laugh at the spatial twist or groan at bookkeeping attrition?
5. **The Table Footprint & Clutter Test:** At turn 35–45, does the physical maze fit comfortably on a standard table without irrelevant dead wings distracting attention?

### 5.3 Prioritized Experiment Queue for Labyrinth Life

1. **Experiment A — Scoring Economy & Cross-Count Target Calibration (Highest Leverage):**
   - *Hypothesis:* Changing scoring from `+2 / -1` to `+3 / -1` (or `+2 / 0` with `-1` dead-end only) plus `allowNegativeScores: false` will lift Target-Victory Rate from `20%–40%` to `≥ 80%`, shrink loss-aversion drag, and allow calibrated `targetPointsByPlayerCount` to lock 2P–6P into a consistent `36–54` turn envelope.
   - *Verify in:* Balance Lab / `pnpm simulate` across 2P, 3P, 4P, 5P, 6P (100 games each).
2. **Experiment B — Debias AI Evaluator Before Rebalancing Powers:**
   - *Hypothesis:* Flattening `POWER_BASE_UTILITY` priors, enabling `sumOtherOutlook` on `medium`, and increasing `pruneCandidateActions` budget for board-shaping powers in `packages/engine/src/ai.ts` will shrink the artificial portion of the 2× pick-rate gap and reveal the *true* structural gap caused by 1-round latency.
   - *Verify in:* Comparative 100-game 3P & 5P sweeps tracking `chosen / offered` conditional pick rate.
3. **Experiment C — Turn-Order Prototype (`Play Card → Move 5 → Power` or `Play + Power → Move 5`):**
   - *Hypothesis:* Moving *after* placing a card (and/or resolving board-shaping powers) eliminates 1-round setup latency, dramatically boosts board-shaping pick rates (`LOGIC`, `BRAWN`, `DEVIANCE`, `CREATIVITY`), and makes *Labyrinth*-style spatial stunts the optimal and most fun play (Rosewater Lesson #13).
   - *Verify in:* Feature-flagged `RulesetConfig` mode + `everystate` spec check + human playtest in `apps/playtest`.
4. **Experiment D — Targeted Utility Riders & Fizzle Elimination:**
   - *Hypothesis:* Fixing `STEALTH` fork-escapes (`25.1% → < 2%` fizzle) and adding crisp lenticular/tempo upgrades (e.g., `LOGIC` rotates *any* card; `CURIOSITY` reorients + moves 2; `PHILOSOPHY` scores `+2` if already on a match) will lift Tier 2 powers into the healthy `30%–65%` conditional pick band without bloating rules text.
5. **Experiment E — Equal-Turns Endgame, `target-player` `COMMAND`, & Adaptive Board Radius:**
   - *Hypothesis:* Equal-turns final round (or snake-draft explorer setup) cures the 3rd-seat penalty (`10% → ~33%`); `commandController: 'target-player'` cuts 5P–6P downtime and leader-bashing frustration; and `boardRadiusLimit` scaled by player count (`3` for 2P–4P, `4` for 5P–6P) yields spatial entanglement without radius-2's `17.6` Voids/game churn.

---

## 6. Primary Sources & Reference Library

- **Raph Koster**, *A Theory of Fun for Game Design* (2005; 2nd ed. 2013) — pattern recognition, chunking, grokking, Mastery Paradox.
- **George Skaff Elias, Richard Garfield, and K. Robert Gutschera**, *Characteristics of Games* (MIT Press, 2012) — heuristics, downtime, kingmaking, bash-the-leader, multiplayer dynamics, luck vs. skill.
- **Geoff Engelstein and Isaac Shalev**, *Building Blocks of Tabletop Game Design: An Encyclopedia of Mechanisms* (CRC Press, 2019; 2nd ed. 2022) — feedback loops, action economy, end-game triggers, scaling mechanisms.
- **Geoff Engelstein**, *Achievement Relocked: Loss Aversion and Game Design* (MIT Press, 2020) & *GameTek* / *Ludology* lectures — loss aversion, endowment effect, framing, input vs. output randomness.
- **Mark Rosewater**, *"Twenty Years, Twenty Lessons"* (GDC 2016) & *Making Magic* columns — lenticular design, modal/split cards, cantrips, Lesson #1 (human nature), Lesson #13 (fun = optimal strategy), Lesson #18 (restrictions breed creativity), Lesson #19 (players identify problems, not solutions).
- **Richard Garfield**, *"Luck in Games"* / *"Luck vs. Skill"* lectures (NYU Game Center, ITU Copenhagen) — "Rando-Chess," variance as accessibility and comeback engine.
- **Reiner Knizia**, design writings & case studies (*Tigris & Euphrates*, 1997; *Indigo*, 2012) — scoring systems as behavioral engines, weakest-link scoring, shared-incentive hex routing.
- **Cole Wehrle**, *"King Me": A Defense of King-Making in Board Game Design* (GDC 2019) & *Root* / *Pax Pamir* / *Oath* designer diaries — multiplayer agency, social contract, emergent drama.
- **Jamey Stegmaier**, Stonemaier Games design essays & submission guidelines — 2–6P scaling, downtime elimination, out-of-turn engagement, playtest timing rigor.
- **Rob Daviau**, GDC talks & *Board Game Design Lab* interviews (*Risk Legacy*, *Pandemic Legacy*, *SeaFall*) — session micro-arcs, permanence, mechanical simplicity as dramatic foundation, controlling the "jerk limit."
- **Reference Spatial / Path Games:** *Tsuro* (Tom McMurchie), *Carcassonne* (Klaus-Jürgen Wrede), *Indigo* (Reiner Knizia), *Cascadia* (Randy Flynn), *Labyrinth / Das verrückte Labyrinth* (Max J. Kobbert), *Saboteur* (Frédéric Moyersoen), *Root* (Cole Wehrle).
