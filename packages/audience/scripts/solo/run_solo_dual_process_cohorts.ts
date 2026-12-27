import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const SCRATCH_DIR = '/Users/mike/.gemini/antigravity/brain/3ad82ad2-1db0-4b42-95f1-b86cfaaa2e67/scratch';

const round3 = (x: number): number => Math.round(x * 1000) / 1000;

function runProcess(
  cmd: string,
  args: readonly string[],
  label: string,
  timeoutMs = 150_000,
): Promise<string> {
  return new Promise((resolve, reject) => {
    const child = spawn(cmd, [...args], {
      cwd: os.tmpdir(),
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let stdout = '';
    let stderr = '';
    const timer = setTimeout(() => {
      child.kill('SIGTERM');
      reject(new Error(`${label} timed out after ${String(timeoutMs)}ms`));
    }, timeoutMs);
    child.stdout.on('data', (c: Buffer) => {
      stdout += c.toString('utf8');
    });
    child.stderr.on('data', (c: Buffer) => {
      stderr += c.toString('utf8');
    });
    child.on('error', (e) => {
      clearTimeout(timer);
      reject(e);
    });
    child.on('close', (code) => {
      clearTimeout(timer);
      if (code !== 0) {
        reject(new Error(`${label} exited ${String(code)}: ${stderr.slice(0, 500)}`));
      } else {
        resolve(stdout);
      }
    });
  });
}

interface SoloStimulus {
  readonly code: string; // Blind neutral label
  readonly id: string;
  readonly archetype: string;
  readonly variantLabel: string;
  readonly titleInternal: string;
  readonly summary: string;
  readonly setupAndClock: string;
  readonly coreRulesAndWinLoss: string;
  readonly printedCharmCommandMapping: string;
  readonly upkeepAndPlaytestTelemetry: string;
}

// 9 blind neutral solo candidates covering all 7 archetypes + the 2 key mechanical forks
const STIMULI: readonly SoloStimulus[] = [
  {
    code: 'Mode_A',
    id: 'other-you/p1-q3-e2-l4-d42',
    archetype: 'the-other-you',
    variantLabel: 'The Other You (Synchronized Dual-Explorer, Quota 3 each, 2-hit Goals, Tether <= 4)',
    titleInternal: 'The Other You (Dual-Explorer Tethered Solitaire)',
    summary:
      'Pilot two Explorer pawns (Pawn A and Pawn B) across one shared growing hex maze toward two separate face-up Goal cards.',
    setupAndClock:
      '7-card starting flower, Pawn A and Pawn B on opposite edges, 2 face-up Goals (Goal A, Goal B), 3-card hand, 4 spare pawns as Shared Lives, 42-card Draw Deck (no reshuffle; Deck-as-Clock). Zero cards removed from the 120-card deck.',
    coreRulesAndWinLoss:
      'Each turn: play 1 hex card + optional 1 power, then BOTH Pawn A and Pawn B move 5 portal-steps (Lead pawn chooses order). Scoring 2 fresh matching entries on Goal A (or B) banks that Goal face-down and draws a replacement — but neither pawn may ever bank more than 1 Goal ahead of the other (|A - B| <= 1), and they must finish every turn within 4 hexes of each other (violating tether costs 1 Life). Restless Labyrinth: ending a move on your exact starting hex without hitting a hazard costs 1 Life. Win: bank 3 Goals each (6 total) before the 42-card deck runs out or 4 Lives are lost.',
    printedCharmCommandMapping:
      '100% verbatim printed card text: CHARM ("reorient other") turns your partner Explorer in place; COMMAND ("move other") moves your partner Explorer 3 bonus steps; SANCTUARY forgives 1 hazard or tether penalty this turn.',
    upkeepAndPlaytestTelemetry:
      'End-of-turn upkeep: ~2 seconds (zero bot phase; Goal stack height shows |A-B|<=1 at a glance). Measured playtest telemetry: ~22 min, 23.8 turns, 50% casual-club win rate / 63% expert win rate / 94% oracle seed solvability, 28% clutch finishes, 24% single-hex rotary turns.',
  },
  {
    code: 'Mode_B',
    id: 'usurpers-wake/base',
    archetype: 'usurpers-wake',
    variantLabel: "The Usurper's Wake (3-Slot Contract Market + Bouncing Rival Denial + Wake Collapse)",
    titleInternal: "The Usurper's Wake (Market Denial + Wake Collapse)",
    summary:
      'Race a single bouncing Rival pawn seated above a 3-card public Contract row while every hex you score on crumbles into a Void behind you.',
    setupAndClock:
      '7-card starting flower, 1 Explorer at center, 3 face-up Contract cards in a row ([Slot 1] [Slot 2] [Slot 3]) with 1 Rival pawn perched on Slot 1, 3-card hand, 48-card Draw Deck (no reshuffle). Zero cards removed from the 120-card deck.',
    coreRulesAndWinLoss:
      'Entering a hex matching powers on 1 or 2 face-up Contracts claims them into your score pile (max 2 claims/turn), and Wake Collapse immediately discards that maze hex into a Void as soon as you step off it. End of turn: if the Rival pawn is on an unclaimed Contract, the Rival steals it into the Rival pile! Empty slots refill, and the Rival pawn bounces 1 slot ([1]->[2]->[3]->[2]->[1]). Hazards add +1 Rival debt. Win: finish (or hit net +10) with more claimed Contracts than the Rival + debt.',
    printedCharmCommandMapping:
      'Market-pawn mapping: CHARM ("reorient other") reverses the Rival pawn\'s bounce direction and nudges it 1 slot; COMMAND ("move other") places the Rival pawn onto any slot (optionally swapping the other two Contracts); SANCTUARY embargoes the Rival\'s current slot from being stolen this turn.',
    upkeepAndPlaytestTelemetry:
      'End-of-turn upkeep: ~3.5 seconds (slide 1 stolen Contract if unclaimed, refill empty slots, nudge Rival pawn 1 slot). Measured playtest telemetry: ~17 min, 22.0 turns, 41% club win rate / 66% expert win rate / 100% oracle seed solvability, 66% nail-biter clutch finishes, 28% single-hex rotary turns.',
  },
  {
    code: 'Mode_C',
    id: 'shadow-hunt/p1-wallhalf-t12-e2-d42',
    archetype: 'shadow-hunt',
    variantLabel: 'Shadow Hunt — Variant C1 (0.5-Hex/Turn Wall-Phasing Stalker Pawn)',
    titleInternal: 'Shadow Hunt (Half-Speed Wall-Phasing Stalker)',
    summary:
      'A single relentless Hunter pawn stalks you across the maze at 1 hex every 2nd turn (ignoring walls), devouring tiles and striking your Torches.',
    setupAndClock:
      '7-card starting flower, Explorer at center, 1 Hunter pawn on an outer card, 3 spare pawns as Torches (Lives), 1 Goal card (banks every 2nd fresh match), 3-card hand, 42-card Draw Deck (no reshuffle). Zero cards removed.',
    coreRulesAndWinLoss:
      'Every 2nd end-of-turn (tracked by flipping a Torch/cadence marker or even turns), the Hunter slides 1 occupied hex directly toward you (ignoring maze walls) and devours the uninhabited hex it left if unstuck. Colliding with the Hunter loses 1 Torch, -1 pt, and relocates the Hunter farthest away. Win: reach 12 pts (4 banked Goals) before the 42-card deck empties or 3 Torches go out.',
    printedCharmCommandMapping:
      '100% verbatim printed card text on the Hunter pawn: CHARM ("reorient other") turns the Hunter pawn; COMMAND ("move other") marches the Hunter 5 portal-steps along printed corridors away from you (devouring tiles along its path!); SANCTUARY blocks 1 Hunter strike and shields adjacent tiles this turn.',
    upkeepAndPlaytestTelemetry:
      'End-of-turn upkeep: ~3 seconds (move Hunter 1 hex toward you every other turn). Measured playtest telemetry: ~22 min, 31.1 turns, 34% club win rate / 66% expert win rate / 88% oracle seed solvability, 44% clutch finishes.',
  },
  {
    code: 'Mode_D',
    id: 'shadow-hunt/p1-pm9-3-5-t12-e2-d42',
    archetype: 'shadow-hunt',
    variantLabel: 'Shadow Hunt — Variant C2 (Path-Following 3/5-Step Corridor Predator on PM9)',
    titleInternal: 'Shadow Hunt (Corridor-Following 3/5-Step Predator)',
    summary:
      'A single Hunter pawn chases you through the actual printed gray maze corridors — creeping 3 portal-steps on quiet turns, or surging 5 portal-steps whenever you score big or chain fast powers.',
    setupAndClock:
      '7-card starting flower on the 37-hex PM9 Playmat, Explorer at center, 1 Hunter pawn on an outer card facing In, 3 Torches (Lives), 1 Goal (banks every 2nd fresh match), 42-card Draw Deck (no reshuffle). Zero cards removed.',
    coreRulesAndWinLoss:
      'End of turn: if your turn was Quiet (scored <= 1 and didn\'t use Gusto/Greed/Stealth), trace the Hunter 3 portal-steps along printed gray paths (bouncing off dead-ends; at forks, take Outer if that neighbor hex is closer to you, otherwise turn clockwise), discarding uninhabited hexes it exits. On Loud/Greedy turns, it surges 5 portal-steps! If trapped in a 1-hex loop for 2 turns or hitting a Void, it teleports (Hunger Ambush) to the closest Goal-matching hex. Win: reach 12 pts before deck runs dry or 3 Torches go out.',
    printedCharmCommandMapping:
      '100% verbatim printed card text on the Hunter pawn: CHARM ("reorient other") flips the Hunter\'s facing in the corridor (sending its next 3–5 steps backward!); COMMAND ("move other") steers the Hunter 5 steps down a corridor of your choice; SANCTUARY absorbs 1 strike.',
    upkeepAndPlaytestTelemetry:
      'End-of-turn upkeep: ~6–7 seconds (manually tracing 3 or 5 portal-steps of Hunter movement through rotated hex forks + clockwise tiebreak + Hunger Ambush checks). Measured playtest telemetry: ~24 min, 30.2 turns, 28% club win rate / 56% expert win rate / 79% oracle seed solvability, 38% clutch finishes.',
  },
  {
    code: 'Mode_E',
    id: 'devils-arithmetic/base',
    archetype: 'devils-arithmetic',
    variantLabel: "The Devil's Arithmetic (Exact-Tribute 3/4/5 Poison Contracts + 1-Life Overpay + Wake Collapse)",
    titleInternal: "The Devil's Arithmetic (Exact-Tribute Poison Contracts)",
    summary:
      'Assign 3, 4, and 5 face-down tribute cards beneath 3 simultaneous Contracts; entering a matching hex mandatorily pays 1 tribute off every matching Contract, and entering a hex matching an already-zeroed Contract poisons you for 1 Life.',
    setupAndClock:
      '7-card starting flower, 1 Explorer, 3-card hand, 3 spare pawns as Lives, 30-card Draw Deck (no reshuffle). Reveal 3 Contract cards and choose how to assign stacks of 3, 4, and 5 face-down tribute cards beneath them. Zero cards removed.',
    coreRulesAndWinLoss:
      'Entering any hex sharing >= 1 power with a Contract mandatorily slides 1 tribute off EVERY matching Contract, and Wake Collapse discards that hex into a Void when you step off it. Once a Contract reaches 0 tribute, any hex sharing either of its 2 powers becomes radioactive Overpayment Poison (entering costs 1 Life; note an optional hard variant makes overpay instant-loss). Win: reduce all 3 Contracts to exact 0 tribute before the 30-card deck empties or 3 Lives are lost.',
    printedCharmCommandMapping:
      'Mode-specific rule overrides (no second pawn on board): CHARM ("reorient other" printed) instead swaps the remaining tribute stacks of two non-zero Contracts (or reorients self); COMMAND ("move other" printed) instead lets you split/pivot your own 5-step move mid-stride; PHILOSOPHY swaps a Contract with a hand card keeping its tribute stack; SANCTUARY grants 1 turn of Overpayment Poison immunity.',
    upkeepAndPlaytestTelemetry:
      'End-of-turn upkeep: ~3 seconds (slide physical tribute cards; discard exited paying hex). Measured playtest telemetry: ~15 min, 18–22 turns, 72% club win rate / 94% expert win rate / 100% oracle solvability on 1-Life overpay (59% club / 81% expert / 81% oracle on Instant-Loss overpay), BUT players/AI spend ~40–44% of move turns spinning in place inside safe single-hex rotary tiles to avoid stepping onto poisoned power colors while waiting for hand tech.',
  },
  {
    code: 'Mode_F',
    id: 'no-honor/p1-abyssal-b8-e3-l3-d40',
    archetype: 'no-honor-among-thieves',
    variantLabel: 'No Honor Among Thieves — Variant F1 (Abyssal Wager Point-Delve + Origin Return Cash-Out)',
    titleInternal: 'No Honor Among Thieves (Abyssal Wager Delve)',
    summary:
      'Push-your-luck combinatorial delve: end-of-turn flips stack unique-power cards into an unbanked Wager — any duplicate power across your Wager busts you — and you must physically navigate back to Origin (0,0) to spend an Escape and bank.',
    setupAndClock:
      '7-card starting flower, Explorer at (0,0), 1 Goal card, 3 spare pawns as Escapes, 3 as Lives, 40-card Draw Deck (no reshuffle). Zero cards removed.',
    coreRulesAndWinLoss:
      'Scoring a fresh Goal match turns your Goal sideways (Cased). End of turn: flip 1 card (or reveal 2 & pick 1 if Cased) into your face-up Haul/Wager. Because the 120-card deck has all C(16,2) power pairs, if the flipped card shares ANY power with cards already in your Haul, you Bust (lose Haul + 1 Life; probability rises 0% -> 23.5% -> 44.1% -> 61.5%). Returning to Origin (0,0) spends 1 Escape pawn to bank your Haul points. Win: bank >= 8 points within 3 Escapes, 3 Lives, and 40 cards.',
    printedCharmCommandMapping:
      'Mode-specific rule overrides (no second pawn): CHARM ("reorient other" printed) conceals 1 power in your Haul from triggering a Bust (or peeks top 2 deck cards); COMMAND ("move other" printed) gives yourself a 3-step sprint ignoring Dead Ends; SANCTUARY skips this turn\'s risky end-of-turn flip.',
    upkeepAndPlaytestTelemetry:
      'End-of-turn upkeep: ~4 seconds (flip 1–2 cards and scan corner icons against your 1–4 card Haul). Measured playtest telemetry: ~15 min, 20.3 turns, 34% club win rate / 63% expert win rate / 88% oracle seed solvability, 56% high-drama clutch finishes, 34% rotary turns.',
  },
  {
    code: 'Mode_G',
    id: 'no-honor/p1-bank7-e3-l3-d36',
    archetype: 'no-honor-among-thieves',
    variantLabel: 'No Honor Among Thieves — Variant F2 (Heroic Void-Leap Extraction Heist, Bank 7)',
    titleInternal: 'No Honor Among Thieves (Void-Leap Cash-Out Heist)',
    summary:
      'Same C(16,2) blackjack Haul tension, except the ONLY way to bank your Haul is to deliberately leap off an open maze edge into the Void!',
    setupAndClock:
      '7-card starting flower, Explorer at (0,0), 1 Goal card, 3 Escapes, 3 Lives, 36-card Draw Deck (no reshuffle). Zero cards removed.',
    coreRulesAndWinLoss:
      'Build a non-overlapping power Haul each end-of-turn (Casing lets you reveal 2 & pick 1). Instead of returning to (0,0), stepping off ANY open corridor edge into the empty table Void while holding Haul >= 1 spends 1 Escape pawn, banks your entire Haul face-down, respawns your Explorer at (0,0), and swaps your Goal! Win: bank >= 7 cards across <= 3 Void Escapes before running out of Lives or the 36-card deck.',
    printedCharmCommandMapping:
      'Mode-specific rule overrides (no second pawn): CHARM peeks/conceals against Haul bust; COMMAND gives yourself a 3-step getaway sprint ignoring Dead Ends; SANCTUARY skips this turn\'s Theft flip.',
    upkeepAndPlaytestTelemetry:
      'End-of-turn upkeep: ~4.5 seconds. Measured playtest telemetry: crisp ~11 min, 13.3 turns, 34% club win rate / 47% expert win rate / 94% oracle seed solvability, 47% clutch finishes, 83% unique hexes visited (28% rotary).',
  },
  {
    code: 'Mode_H',
    id: 'ferryman/quota-3',
    archetype: 'the-ferryman',
    variantLabel: 'The Ferryman (Self-Authored Spatial Pickup, Goal Validation & Mandatory-Placement Next Destination)',
    titleInternal: 'The Ferryman (Self-Authored Pickup & Delivery)',
    summary:
      'Pick up a Passenger pawn, validate the fare on a Goal-matching hex, and deliver to a Destination pawn — where the card you just placed on the board becomes your NEXT Destination.',
    setupAndClock:
      '7-card starting flower, Explorer at center, 1 spare pawn as Passenger, 1 spare pawn as Destination (min hex distance >= 2), 36-card Draw Deck (no reshuffle), Travel Allowance counter of 6 turns per fare. Zero cards removed.',
    coreRulesAndWinLoss:
      'Step onto Passenger to embark -> step onto a hex matching either Goal power to Validate -> step onto Destination within 6 turns (Travel Allowance) to Deliver! Whenever you deliver, your mandatory card placement (at distance >= 2) becomes the NEXT Destination. Win: complete 3 deliveries before the 36-card deck runs out or Travel Allowance expires.',
    printedCharmCommandMapping:
      'Token-relocation overrides: CHARM ("reorient other" printed) nudges the Passenger or Destination marker 1 adjacent hex; COMMAND ("move other" printed) shifts the Passenger or Destination marker up to 2 hexes; SANCTUARY extends Travel Allowance / shields hazards.',
    upkeepAndPlaytestTelemetry:
      'End-of-turn upkeep: ~3.5 seconds (track 6-turn Travel Allowance + Passenger/Validated/Destination state). Measured playtest telemetry: ~20 min, 28.1 turns, 63% club win rate / 69% expert win rate / 75% oracle seed solvability (25% of seeds bottleneck on separation/allowance), 97% unique spatial traversal, 25% clutch finishes.',
  },
  {
    code: 'Mode_I',
    id: 'ouroboros/allow-revisit-no-filter',
    archetype: 'ouroboros-hex',
    variantLabel: 'Ouroboros-Hex (Closed Directional Loop Through 3 Fixed Ring-2 Gates in <= 14 Hex Cards)',
    titleInternal: 'Ouroboros-Hex (Closed Topological Circuit)',
    summary:
      'Construct a continuous closed directional maze circuit passing through 3 fixed Ring-2 Gate cards and returning to your exact starting hex AND exact starting portal facing within <= 14 distinct hex cards.',
    setupAndClock:
      '7-card starting flower + 3 fixed Gate cards placed at Radius-2 corners (distance 4 apart), 1 Explorer, 2 Lives, 36-card Draw Deck (no reshuffle). Zero cards removed.',
    coreRulesAndWinLoss:
      'Spend turns building, rotating, and swapping maze cards (Goal matches grant a free 60-deg card rotation), then verify/traverse a closed directional loop from Origin through all 3 Gates and back to Origin\'s exact starting portal & facing in <= 14 distinct cards (1 non-Gate hex revisit permitted). Win: close the 3-Gate directional circuit before the 36-card deck empties or 2 Lives are lost.',
    printedCharmCommandMapping:
      'Gate-engineering overrides: CHARM ("reorient other" printed) rotates one of the otherwise-locked fixed Gate cards by 60 deg; COMMAND ("move other" printed) teleports your Explorer to an outer portal of a Gate card; SANCTUARY protects against hazard loss.',
    upkeepAndPlaytestTelemetry:
      'End-of-turn upkeep: ~3 seconds (plus visually tracing whether a 12-to-14 card directional portal loop closes across 3 Gates). Measured playtest telemetry: ~22 min, 30.6 turns, ONLY 3% club win rate / 25% expert win rate / 19% 384-sim oracle win rate (punishingly tight topological constraint; 49% of turns spent spinning in place on a rotary hex while sculpting tiles before attempting the circuit).',
  },
];

interface SoloCohortSpec {
  readonly cohortId: string;
  readonly name: string;
  readonly marketWeight: number;
  readonly bggGrounding: string;
  readonly behavioralProfile: string;
  readonly frictionAndBounceBudget: string;
}

const SOLO_COHORTS: readonly SoloCohortSpec[] = [
  {
    cohortId: 'S1_brisk_spatial_solitaire_addicts',
    name: 'Brisk Spatial-Card Solitaire Addicts',
    marketWeight: 0.28,
    bggGrounding:
      '[verified] Grounded in BGG 1P reviewers of Sprawlopolis, ROVE, Cascadia (1P), Grove, Harmonies (1P), Bullet♥, and A Gentle Rain (smoothSolo +0.35, brisk 15-25m window, allergic to >5s bot upkeep).',
    behavioralProfile:
      'Plays 1P after work at the kitchen table specifically because setup is under 2 minutes, turns snap in 30 seconds, and the spatial tile/card puzzle gives a crisp 15-22 minute win/loss arc that makes you immediately reshuffle for "one more game." Loves tactile multi-use cards and clever spatial geometry.',
    frictionAndBounceBudget:
      'Hard ceiling: 25 minutes and <= 4 seconds/turn of admin. Will immediately bounce or dock points if end-of-turn requires tracing a multi-step bot flowchart through rotated corridors, tracking fiddly sub-counters, or spending half the game stalling in place inside one tile.',
  },
  {
    cohortId: 'S2_tactical_combo_threat_battlers',
    name: 'High-Agency Tactical Combo & Threat Battlers',
    marketWeight: 0.24,
    bggGrounding:
      '[verified] Grounded in BGG 1P reviewers of Spirit Island, Final Girl, Under Falling Skies, Warp\'s Edge, and Imperium (addictive_clutch_tension +0.57 pts t=6.09, demands real counterplay and active threat pressure).',
    behavioralProfile:
      'Wants a 1P mode with real teeth, drama, and tactical combo outs — where chaining powers (Charm, Command, Sanctuary, Logic, Brawn, Greed, Stealth) feels like outsmarting an active threat or razor-edge spatial predicament rather than calm point-salad efficiency.',
    frictionAndBounceBudget:
      'Tolerates moderate weight (2.0-2.5W) and tough win rates (45-65%), PROVIDED losses feel earned rather than unwinnable seed bricks (bounces when oracle solvability < 80% or casual play hits a 3% brick wall) and provided powers feel diegetic rather than arbitrary rule patches.',
  },
  {
    cohortId: 'S3_euro_contract_deduction_optimizers',
    name: 'Tight Euro Contract & Spatial Optimizers',
    marketWeight: 0.20,
    bggGrounding:
      '[verified] Grounded in BGG 1P reviewers of Hadrian\'s Wall, Turing Machine, Cartographers, Calico, and Nusfjord (unwinnable_draw_swing -0.61 pts t=-2.51, prizes multi-turn planning and clean spatial constraints).',
    behavioralProfile:
      'Loves multi-horizon planning, asymmetric self-chosen constraints, synchronized balancing acts, and spatial route optimization where clever positioning solves two constraints at once.',
    frictionAndBounceBudget:
      'Allergic to pure card-flip Russian roulette busts without deterministic mitigation, allergic to spinning in place waiting for top-deck draws, and annoyed if a single step mistake causes an instant game-over after 20 minutes of careful building.',
  },
  {
    cohortId: 'S4_push_your_luck_emergent_delvers',
    name: 'Push-Your-Luck & Emergent Story Delvers',
    marketWeight: 0.16,
    bggGrounding:
      '[verified] Grounded in BGG 1P reviewers of Iron Helm, Friday, Coffee Roaster, Deep Space D-6, and Port Royal/Quacks solo (loves escalating risk-reward arcs, clutch escapes, and thematic humor).',
    behavioralProfile:
      'Plays solo for tension spikes, gut-check "do I push one more turn or cash out?" drama, and charming satirical flavor (loves Labyrinth Life\'s ironic roles like "minotaur jackson" and "the maze pope" sparking little table stories during escapes or chases).',
    frictionAndBounceBudget:
      'Gets bored fast by dry, static geometry homework or 30-turn exercises with a 3-20% win rate. Forgives some card luck as long as you choose your own risk level and get thrilling last-turn clutch escapes.',
  },
  {
    cohortId: 'S5_multiplayer_box_solo_skeptics',
    name: 'Skeptical Multiplayer-Box Solo Guardrail',
    marketWeight: 0.12,
    bggGrounding:
      '[verified] Grounded in critical BGG 1P poll "Not Recommended" voters on 2-6P games (tacked_on_unadapted_cards -1.58 pts, fiddly_bot_or_admin -0.38 pts t=-2.66).',
    behavioralProfile:
      'Bought or demoed Labyrinth Life primarily as a 2-6P game and tests the 1P mode expecting a tacked-on marketing checkbox. Scrutinizes whether the printed cards ("CHARM: reorient other", "COMMAND: move other") actually work naturally or require memorizing awkward mode-specific errata, and immediately calls out degenerate stalling loops.',
    frictionAndBounceBudget:
      'Zero charity for bolted-on rules: docks heavily for printed-card text contradictions ("why does a card printed \'move other\' mean \'teleport to a gate\' or \'sprint ignoring dead-ends\'?"), rotary single-hex stalling exploits, or tedious bot movement rules.',
  },
];

const HUMANLM_RESPONSE_SCHEMA = {
  type: 'object',
  additionalProperties: false,
  required: ['evaluations', 'topChoiceCode', 'hardRejectCodes'],
  properties: {
    evaluations: {
      type: 'array',
      minItems: 9,
      maxItems: 9,
      items: {
        type: 'object',
        additionalProperties: false,
        required: [
          'code',
          'belief',
          'goal',
          'value',
          'stance',
          'emotion',
          'actionPolicy',
          'bggReviewReaction',
        ],
        properties: {
          code: { type: 'string', enum: STIMULI.map((s) => s.code) },
          belief: { type: 'string' },
          goal: { type: 'string' },
          value: { type: 'string' },
          stance: { type: 'string' },
          emotion: { type: 'string' },
          actionPolicy: {
            type: 'string',
            enum: [
              'enthusiastic_replay_staple',
              'recommend_at_1p',
              'occasional_curiosity_only',
              'vote_1p_not_recommended',
              'hard_bounce_mid_game',
            ],
          },
          bggReviewReaction: { type: 'string' },
        },
      },
    },
    topChoiceCode: { type: 'string', enum: STIMULI.map((s) => s.code) },
    hardRejectCodes: {
      type: 'array',
      items: { type: 'string', enum: STIMULI.map((s) => s.code) },
    },
  },
} as const;

// Anthropic schema omits minItems/maxItems if unsupported on output_config
const HUMANLM_ANTHROPIC_SCHEMA = {
  type: 'object',
  additionalProperties: false,
  required: ['evaluations', 'topChoiceCode', 'hardRejectCodes'],
  properties: {
    evaluations: {
      type: 'array',
      items: HUMANLM_RESPONSE_SCHEMA.properties.evaluations.items,
    },
    topChoiceCode: HUMANLM_RESPONSE_SCHEMA.properties.topChoiceCode,
    hardRejectCodes: HUMANLM_RESPONSE_SCHEMA.properties.hardRejectCodes,
  },
} as const;

function buildCohortPrompt(cohort: SoloCohortSpec, orderedStimuli: readonly SoloStimulus[]): string {
  const stimText = orderedStimuli
    .map(
      (s, i) => `### Candidate ${String(i + 1)}: \`${s.code}\`
- **Concept:** ${s.summary}
- **Physical Setup & Clock:** ${s.setupAndClock}
- **Core Rules & Win/Loss:** ${s.coreRulesAndWinLoss}
- **How Printed \`CHARM ("reorient other")\` & \`COMMAND ("move other")\` Work:** ${s.printedCharmCommandMapping}
- **Tabletop Upkeep & Honest Playtest Telemetry:** ${s.upkeepAndPlaytestTelemetry}`,
    )
    .join('\n\n');

  return `You are simulating a real BoardGameGeek 1-Player (Solo) board gamer from an empirically grounded behavioral cohort (**NOT** a polite AI assistant, **NOT** a game-design consultant).

## Shared Physical Game Context (*Labyrinth Life*)
*Labyrinth Life* is an abstract spatial & card-chaining game of 120 unique double-sided hexagonal maze cards (each card has gray maze corridors/forks/loops/dead-ends, a satirical human character role in the center hexagon, and 2 of 16 powers on its corner pentagons, covering all C(16,2) = 120 pairs), 6 directional Explorer pawns in the box, and an optional 37-hex PM9 Playmat.
- Note on physical cards: Every card with \`CHARM\` literally prints **"CHARM / reorient other"** on its corner pentagon; every card with \`COMMAND\` literally prints **"COMMAND / move other"** on its corner pentagon (29 of the 120 cards carry Charm or Command).
- Note on corridor physics: Moving 5 portal-steps crosses 1–2 hex cards; ~22.5% of the deck are pure \`{Loop, Fork}^6\` rotary tiles where a pawn can spin inside 1 hex without exiting unless a rule or incentive discourages stalling.

## Your Behavioral Cohort Grounding & Friction Budget
- **Cohort:** ${cohort.name}
- **Empirical BGG Basis:** ${cohort.bggGrounding}
- **How You Actually Play & Judge Solo Games:** ${cohort.behavioralProfile}
- **Your Hard Friction & Abandonment Budget:** ${cohort.frictionAndBounceBudget}

## Instructions (HumanLM 6-Axis Pre-Commitment — Override Polite Assistant Priors!)
Evaluate all 9 blind candidate 1P modes (\`Mode_A\` .. \`Mode_I\`, presented below in counterbalanced order).
- Do NOT grade on a polite curve and do NOT try to praise everything. Real BGG solo players regularly vote \`Not Recommended at 1P\` or bounce mid-game when upkeep drags, rules contradict printed cards, win rates hit a 3–25% brick wall, or optimal play stalls in a 1-hex rotary loop.
- For EACH mode, commit first to your 6 latent states (\`belief\`, \`goal\`, \`value\`, \`stance\` surfacing any concrete trade-off tension, \`emotion\` — keep each latent field to 1 concise sentence — and discrete \`actionPolicy\`), then write \`bggReviewReaction\` (2 blunt, authentic BGG solo-comment sentences in your natural player voice — never reciting your cohort bio, no numeric X/10 score in text).
- Finally pick your single \`topChoiceCode\` (the #1 solo mode you would actually keep hitting the table with) and \`hardRejectCodes\` (any modes you would abandon or vote \`Not Recommended at 1P\`).

${stimText}`;
}

interface HumanLmEvalItem {
  readonly code: string;
  readonly belief: string;
  readonly goal: string;
  readonly value: string;
  readonly stance: string;
  readonly emotion: string;
  readonly actionPolicy:
    | 'enthusiastic_replay_staple'
    | 'recommend_at_1p'
    | 'occasional_curiosity_only'
    | 'vote_1p_not_recommended'
    | 'hard_bounce_mid_game';
  readonly bggReviewReaction: string;
}

interface HumanLmSessionOutput {
  readonly evaluations: readonly HumanLmEvalItem[];
  readonly topChoiceCode: string;
  readonly hardRejectCodes: readonly string[];
}

const SOLO_APPEAL_RUBRIC_1_TO_5 = [
  '1 — Hard reject / Not Recommended at 1P: bounces over tedious upkeep, tacked-on card overrides, degenerate rotary stalling, or frustratingly unwinnable brick-wall difficulty.',
  '2 — Lukewarm / flawed solo variant: intriguing hook on paper, but friction, repetitive stalling, swinginess, or clunky rule overrides keep it from hitting the table.',
  '3 — Competent occasional 1P mode: playable and functional solo puzzle for 1–2 plays, though noticeable caveats hold it back from dedicated solo staples.',
  '4 — Strong Recommended 1P mode: genuinely engaging, low-friction solo puzzle or threat race with clear tension, smart use of the 120-card deck, and repeat play value.',
  '5 — Standout 1P keeper ("Best at 1P" / shuffle-and-play-again staple): effortless kitchen-table flow, razor-sharp spatial/card decisions, thrilling finishes, and natural card integration.',
];

async function callFableSession(prompt: string, anthropicKey: string): Promise<HumanLmSessionOutput> {
  const res = await fetch('https://api.anthropic.com/v1/messages', {
    method: 'POST',
    headers: {
      'x-api-key': anthropicKey,
      'anthropic-version': '2023-06-01',
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      model: 'claude-fable-5-2',
      max_tokens: 12000,
      output_config: {
        format: {
          type: 'json_schema',
          schema: HUMANLM_ANTHROPIC_SCHEMA,
        },
      },
      messages: [{ role: 'user', content: prompt }],
    }),
  });
  if (!res.ok) {
    throw new Error(`Fable HTTP ${String(res.status)}: ${(await res.text()).slice(0, 300)}`);
  }
  const payload = (await res.json()) as { content?: Array<{ type?: string; text?: string }> };
  const txt = payload.content?.find((b) => b.type === 'text' && typeof b.text === 'string')?.text ?? '{}';
  return JSON.parse(txt) as HumanLmSessionOutput;
}

async function callCarbonSession(prompt: string, geminiKey: string): Promise<HumanLmSessionOutput> {
  const res = await fetch(
    'https://generativelanguage.googleapis.com/v1beta/models/gemini-4-carbon:generateContent',
    {
      method: 'POST',
      headers: { 'x-goog-api-key': geminiKey, 'Content-Type': 'application/json' },
      body: JSON.stringify({
        contents: [{ role: 'user', parts: [{ text: prompt }] }],
        generationConfig: {
          maxOutputTokens: 12000,
          responseMimeType: 'application/json',
          responseJsonSchema: HUMANLM_RESPONSE_SCHEMA,
        },
      }),
    },
  );
  if (!res.ok) {
    throw new Error(`Carbon HTTP ${String(res.status)}: ${(await res.text()).slice(0, 300)}`);
  }
  const payload = (await res.json()) as {
    candidates?: Array<{ content?: { parts?: Array<{ text?: string }> } }>;
  };
  const txt = payload.candidates?.[0]?.content?.parts?.find((p) => typeof p.text === 'string')?.text ?? '{}';
  return JSON.parse(txt) as HumanLmSessionOutput;
}

async function callAstraSession(prompt: string): Promise<HumanLmSessionOutput> {
  const td = fs.mkdtempSync(path.join(os.tmpdir(), 'astra-solo-cohort-'));
  const schemaPath = path.join(td, 'schema.json');
  const outPath = path.join(td, 'out.json');
  fs.writeFileSync(schemaPath, JSON.stringify(HUMANLM_RESPONSE_SCHEMA, null, 2));
  try {
    await runProcess(
      'codex',
      [
        'exec',
        '--skip-git-repo-check',
        '-C',
        td,
        '-s',
        'read-only',
        '--ephemeral',
        '--no-subagents',
        '-m',
        'gpt-6.3-astra',
        '-c',
        'model_reasoning_effort="low"',
        '--output-schema',
        schemaPath,
        '-o',
        outPath,
        prompt,
      ],
      'astra_solo_cohort',
      180_000,
    );
    return JSON.parse(fs.readFileSync(outPath, 'utf8')) as HumanLmSessionOutput;
  } finally {
    fs.rmSync(td, { recursive: true, force: true });
  }
}

async function scoreReactionWithDecision2(
  item: HumanLmEvalItem,
  cohortName: string,
  geminiKey: string,
): Promise<{ readonly expected1To5: number; readonly bggEquiv10: number; readonly pRecommend1P: number; readonly pBounce: number }> {
  const res = await fetch('https://generativelanguage.googleapis.com/v1beta/decisions', {
    method: 'POST',
    headers: { 'x-goog-api-key': geminiKey, 'Content-Type': 'application/json' },
    body: JSON.stringify({
      model: 'gemini-decision-2',
      input: [
        {
          type: 'text',
          text: `BoardGameGeek 1-Player (Solo) playtester reaction (${cohortName}):\nStance: ${item.stance}\nEmotion: ${item.emotion}\nReview: "${item.bggReviewReaction}"`,
        },
      ],
      questions: {
        solo_mode_appeal: {
          type: 'score',
          instructions:
            'Based strictly on this solo player\'s reaction and stance, where does their 1-Player verdict land on the 1-to-5 solo appeal scale?',
          criteria: SOLO_APPEAL_RUBRIC_1_TO_5,
        },
      },
    }),
  });
  if (!res.ok) {
    throw new Error(`Decision-2 HTTP ${String(res.status)}: ${(await res.text()).slice(0, 240)}`);
  }
  const payload = (await res.json()) as {
    answers?: Record<string, { score?: number; probabilities?: Record<string, number> }>;
  };
  const ans = payload.answers?.solo_mode_appeal;
  let exp1To5 = ans?.score ?? 3.0;
  let pRec = 0;
  let pBnc = 0;
  if (ans?.probabilities) {
    let s = 0;
    let pSum = 0;
    for (let i = 0; i < 5; i++) {
      const prob = Number(ans.probabilities[String(i)] ?? 0);
      const lvl = i + 1;
      pSum += prob;
      s += lvl * prob;
      if (lvl >= 4) pRec += prob;
      else if (lvl === 3) pRec += 0.5 * prob;
      if (lvl === 1) pBnc += prob;
      else if (lvl === 2) pBnc += 0.6 * prob;
    }
    if (pSum > 0.5) exp1To5 = s / pSum;
  } else {
    pRec = exp1To5 >= 3.6 ? 0.8 : exp1To5 >= 2.8 ? 0.45 : 0.1;
    pBnc = exp1To5 <= 2.2 ? 0.75 : 0.1;
  }
  // Map 1..5 Decision-2 rubric expectation onto BGG solo reviewer scale [4.6 .. 8.4]
  const bggEquiv10 = 4.6 + 0.95 * (exp1To5 - 1);
  return {
    expected1To5: round3(exp1To5),
    bggEquiv10: round3(bggEquiv10),
    pRecommend1P: round3(pRec),
    pBounce: round3(pBnc),
  };
}

async function runPool<T, R>(items: readonly T[], concurrency: number, fn: (item: T) => Promise<R>): Promise<R[]> {
  const results = new Array<R>(items.length);
  let cursor = 0;
  const workers = Array.from({ length: Math.min(concurrency, items.length) }, async () => {
    while (true) {
      const idx = cursor++;
      if (idx >= items.length) break;
      results[idx] = await fn(items[idx]!);
    }
  });
  await Promise.all(workers);
  return results;
}

function deterministicPermute(stimuli: readonly SoloStimulus[], seedIdx: number): SoloStimulus[] {
  // Latin-square / counterbalanced cyclic + reverse order across the 15 sessions so every mode sees early/mid/late positions
  const n = stimuli.length;
  const shift = (seedIdx * 4) % n;
  const rev = seedIdx % 2 === 1;
  const base = rev ? [...stimuli].toReversed() : [...stimuli];
  return Array.from({ length: n }, (_, k) => base[(k + shift) % n]!);
}

async function main() {
  const t0 = Date.now();
  const geminiKey =
    process.env.GEMINI_API_KEY?.trim() ||
    (await runProcess('op', ['read', 'op://Ethership/gemini-api/credential'], 'op_gemini')).trim();
  const anthropicKey =
    process.env.ANTHROPIC_API_KEY?.trim() ||
    (await runProcess('op', ['read', 'op://Ethership/anthropic-api/credential'], 'op_anthropic')).trim();

  const sessionJobs: Array<{
    readonly sessionIndex: number;
    readonly cohort: SoloCohortSpec;
    readonly modelFamily: 'fable' | 'carbon' | 'astra';
    readonly orderedStimuli: readonly SoloStimulus[];
  }> = [];

  let sIdx = 0;
  for (const cohort of SOLO_COHORTS) {
    for (const modelFamily of ['fable', 'carbon', 'astra'] as const) {
      const idx = sIdx++;
      sessionJobs.push({
        sessionIndex: idx,
        cohort,
        modelFamily,
        orderedStimuli: deterministicPermute(STIMULI, idx),
      });
    }
  }

  console.log(`[Dual-Process Solo] Launching ${String(sessionJobs.length)} isolated counterbalanced HumanLM sessions across Fable 5.2, Carbon, and Astra 6.3...`);

  const sessionResults = await runPool(sessionJobs, 8, async (job) => {
    const prompt = buildCohortPrompt(job.cohort, job.orderedStimuli);
    const invokeOnce = () =>
      job.modelFamily === 'fable'
        ? callFableSession(prompt, anthropicKey)
        : job.modelFamily === 'carbon'
          ? callCarbonSession(prompt, geminiKey)
          : callAstraSession(prompt);
    let out: HumanLmSessionOutput;
    try {
      out = await invokeOnce();
    } catch (err) {
      console.warn(`  ! Retrying [${job.modelFamily}] ${job.cohort.cohortId} after error: ${String(err)}`);
      out = await invokeOnce();
    }
    console.log(
      `  ✓ [${job.modelFamily.padEnd(6)}] ${job.cohort.cohortId.padEnd(36)} -> top=${out.topChoiceCode} rejects=[${out.hardRejectCodes.join(',')}]`,
    );
    return { ...job, output: out };
  });

  // Flatten all 15 * 9 = 135 evaluations and score every single one with live System-1 gemini-decision-2!
  const flatItems: Array<{
    readonly cohort: SoloCohortSpec;
    readonly modelFamily: 'fable' | 'carbon' | 'astra';
    readonly evalItem: HumanLmEvalItem;
    readonly isTopChoice: boolean;
    readonly isHardReject: boolean;
  }> = [];

  for (const sr of sessionResults) {
    const rejectSet = new Set(sr.output.hardRejectCodes);
    for (const ev of sr.output.evaluations) {
      flatItems.push({
        cohort: sr.cohort,
        modelFamily: sr.modelFamily,
        evalItem: ev,
        isTopChoice: sr.output.topChoiceCode === ev.code,
        isHardReject: rejectSet.has(ev.code),
      });
    }
  }

  console.log(`[Dual-Process Solo] Scoring all ${String(flatItems.length)} HumanLM reactions via live System-1 gemini-decision-2 PMFs...`);

  const d2Scores = await runPool(flatItems, 15, async (entry) =>
    scoreReactionWithDecision2(entry.evalItem, entry.cohort.name, geminiKey),
  );

  // Aggregate across cohorts (market-weighted across the 5 BGG solo cohorts) and per model family
  const actionScoreMap: Record<HumanLmEvalItem['actionPolicy'], number> = {
    enthusiastic_replay_staple: 1.0,
    recommend_at_1p: 0.8,
    occasional_curiosity_only: 0.45,
    vote_1p_not_recommended: 0.1,
    hard_bounce_mid_game: 0.0,
  };

  const quantData = JSON.parse(
    fs.readFileSync(path.join(SCRATCH_DIR, 'solo_bgg_quantitative_calibration.json'), 'utf8'),
  ) as {
    phase1Evaluation: {
      rankedVariants: Array<{
        label: string;
        soloScore: number;
        soloCqrBgg: number;
        cqr80: [number, number];
        p1ApprovalPct: number;
        p1BestPct: number;
      }>;
    };
  };
  const quantByLabel = new Map(quantData.phase1Evaluation.rankedVariants.map((r) => [r.label, r]));

  const modeSummaries = STIMULI.map((stim) => {
    const matching = flatItems
      .map((fi, idx) => ({ ...fi, d2: d2Scores[idx]! }))
      .filter((x) => x.evalItem.code === stim.code);

    let weightedD2_1To5 = 0;
    let weightedBggEquiv = 0;
    let weightedPRec = 0;
    let weightedPBounce = 0;
    let weightedActionApp = 0;
    let weightedTopPick = 0;
    let weightedHardReject = 0;
    let wTotal = 0;

    const byModel: Record<'fable' | 'carbon' | 'astra', number> = { fable: 0, carbon: 0, astra: 0 };
    const byModelW: Record<'fable' | 'carbon' | 'astra', number> = { fable: 0, carbon: 0, astra: 0 };
    const byCohort: Record<string, { score1To5: number; actionApp: number; sampleQuotes: string[] }> = {};

    for (const c of SOLO_COHORTS) {
      const cRows = matching.filter((m) => m.cohort.cohortId === c.cohortId);
      const mean1To5 = cRows.reduce((a, b) => a + b.d2.expected1To5, 0) / Math.max(1, cRows.length);
      const meanAct =
        cRows.reduce((a, b) => a + actionScoreMap[b.evalItem.actionPolicy], 0) / Math.max(1, cRows.length);
      byCohort[c.cohortId] = {
        score1To5: round3(mean1To5),
        actionApp: round3(meanAct * 100),
        sampleQuotes: cRows.map((r) => `[${r.modelFamily}] ${r.evalItem.bggReviewReaction}`),
      };
    }

    for (const m of matching) {
      const w = m.cohort.marketWeight / 3;
      wTotal += w;
      weightedD2_1To5 += w * m.d2.expected1To5;
      weightedBggEquiv += w * m.d2.bggEquiv10;
      weightedPRec += w * m.d2.pRecommend1P;
      weightedPBounce += w * m.d2.pBounce;
      weightedActionApp += w * actionScoreMap[m.evalItem.actionPolicy];
      weightedTopPick += w * (m.isTopChoice ? 1 : 0);
      weightedHardReject += w * (m.isHardReject ? 1 : 0);
      byModel[m.modelFamily] += m.cohort.marketWeight * m.d2.expected1To5;
      byModelW[m.modelFamily] += m.cohort.marketWeight;
    }

    const qRow = quantByLabel.get(stim.id);
    const quantSoloCqr = qRow?.soloCqrBgg ?? 7.0;
    const quantP1App = qRow?.p1ApprovalPct ?? 70.0;
    const avatarBgg10 = weightedBggEquiv / wTotal;
    const avatarAppPct = (0.55 * (weightedPRec / wTotal) + 0.45 * (weightedActionApp / wTotal)) * 100;

    // Unified Dual-Evidence 1P BGG Forecast (65% Empirical Catalog+FWL SoloCQR + 35% Blind Counterbalanced Cohort PMF)
    const unifiedSoloBgg = 0.65 * quantSoloCqr + 0.35 * avatarBgg10;
    const unified1PApprovalPct = 0.6 * quantP1App + 0.4 * avatarAppPct;

    return {
      code: stim.code,
      id: stim.id,
      archetype: stim.archetype,
      variantLabel: stim.variantLabel,
      aiSoloScore: qRow?.soloScore ?? 0,
      quantSoloCqrBgg: round3(quantSoloCqr),
      quantCqr80: qRow?.cqr80 ?? [6.4, 7.6],
      quant1PApprovalPct: round3(quantP1App),
      avatarDecision2Mean1To5: round3(weightedD2_1To5 / wTotal),
      avatarBggEquiv10: round3(avatarBgg10),
      avatar1PApprovalPct: round3(avatarAppPct),
      avatarBouncePct: round3((weightedPBounce / wTotal) * 100),
      topChoiceSharePct: round3((weightedTopPick / wTotal) * 100),
      hardRejectSharePct: round3((weightedHardReject / wTotal) * 100),
      unifiedSoloBgg: round3(unifiedSoloBgg),
      unified1PApprovalPct: round3(unified1PApprovalPct),
      byModel1To5: {
        fable: round3(byModel.fable / byModelW.fable),
        carbon: round3(byModel.carbon / byModelW.carbon),
        astra: round3(byModel.astra / byModelW.astra),
      },
      byCohort,
    };
  });

  modeSummaries.sort((a, b) => b.unifiedSoloBgg - a.unifiedSoloBgg);

  // Sycophancy & Variance Audit (per user-avatars skill §4)
  const all1To5 = d2Scores.map((d) => d.expected1To5);
  const meanAll = all1To5.reduce((a, b) => a + b, 0) / all1To5.length;
  const sdAll = Math.sqrt(all1To5.reduce((a, x) => a + (x - meanAll) ** 2, 0) / all1To5.length);
  const totalHardRejects = flatItems.filter((x) => x.isHardReject).length;
  const totalNotRecPolicies = flatItems.filter(
    (x) =>
      x.evalItem.actionPolicy === 'vote_1p_not_recommended' ||
      x.evalItem.actionPolicy === 'hard_bounce_mid_game',
  ).length;

  const finalStudy = {
    studyId: 'labyrinth-life-1p-solo-bgg-calibration-v1',
    generatedAt: new Date().toISOString(),
    elapsedSec: round3((Date.now() - t0) / 1000),
    sycophancyAndVarianceAudit: {
      totalEvaluations: flatItems.length,
      decision2Mean1To5: round3(meanAll),
      decision2Sd1To5: round3(sdAll),
      min1To5: round3(Math.min(...all1To5)),
      max1To5: round3(Math.max(...all1To5)),
      totalHardRejectCitations: totalHardRejects,
      totalBounceOrNotRecActions: totalNotRecPolicies,
      passedAntiSycophancyGate: sdAll >= 0.65 && totalNotRecPolicies >= 18,
    },
    rankedSoloModes: modeSummaries,
    rawSessions: sessionResults.map((s) => ({
      sessionIndex: s.sessionIndex,
      cohortId: s.cohort.cohortId,
      modelFamily: s.modelFamily,
      orderPresented: s.orderedStimuli.map((x) => x.code),
      output: s.output,
    })),
  };

  const outFile = path.join(SCRATCH_DIR, 'solo_bgg_dual_process_study.json');
  fs.writeFileSync(outFile, JSON.stringify(finalStudy, null, 2));

  console.log('\n=== SYCOPHANCY & VARIANCE AUDIT ===');
  console.log(finalStudy.sycophancyAndVarianceAudit);

  console.log('\n=== UNIFIED 1P SOLO BGG RANKING (EMPIRICAL CATALOG CQR + 5-COHORT 4-MODEL DUAL-PROCESS) ===');
  for (const [idx, m] of modeSummaries.entries()) {
    console.log(
      `#${String(idx + 1)} ${m.id.padEnd(36)} | UnifiedBGG=${m.unifiedSoloBgg.toFixed(3)} (Quant=${m.quantSoloCqrBgg.toFixed(3)}, Avatar=${m.avatarBggEquiv10.toFixed(3)}) | 1P_App=${m.unified1PApprovalPct.toFixed(1)}% | TopPick=${m.topChoiceSharePct.toFixed(1)}% | Reject=${m.hardRejectSharePct.toFixed(1)}% | Fable/Carbon/Astra=${m.byModel1To5.fable.toFixed(2)}/${m.byModel1To5.carbon.toFixed(2)}/${m.byModel1To5.astra.toFixed(2)} | AI_Solo=${m.aiSoloScore.toFixed(1)}`,
    );
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
