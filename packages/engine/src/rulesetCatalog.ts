import * as v from 'valibot';
import { CANONICAL_ONLINE_RULESET, CANONICAL_RULESET, createRuleset } from './ruleset';
import { POWER_NAMES, type PowerName, type RulesetConfig } from './types';

export type RulesetVariationGroup =
  | 'turn-setup'
  | 'movement-hazards'
  | 'powers'
  | 'scoring-endgame'
  | 'table-playmat';

export type RulesetVariationGroupMeta = {
  readonly id: RulesetVariationGroup;
  readonly label: string;
  readonly description: string;
};

export const RULESET_VARIATION_GROUPS: readonly RulesetVariationGroupMeta[] = [
  {
    id: 'turn-setup',
    label: 'Turn & Setup',
    description: 'Turn sequence, opening hand size, and card-play pacing.',
  },
  {
    id: 'movement-hazards',
    label: 'Movement & Hazards',
    description: 'Explorer steps, dead-ends, voids, goal swaps, and fresh-hex scoring.',
  },
  {
    id: 'powers',
    label: 'Powers',
    description: 'Power variants, Sanctuary protection, chains, and optional power activation.',
  },
  {
    id: 'scoring-endgame',
    label: 'Scoring & Endgame',
    description: 'Points per match/hazard, score floor, reshuffles, and deck exhaustion.',
  },
  {
    id: 'table-playmat',
    label: 'Table & Play Mat',
    description: 'Open table vs. 37-hex Play Mat, rim loops, radius limits, and maze connectivity.',
  },
];

export type NonTunableRulesetKey = 'id' | 'name' | 'description' | 'targetPointsByPlayerCount';
export type TunableRulesetKey = Exclude<keyof RulesetConfig, NonTunableRulesetKey>;

export type SelectOptionSpec<V extends string = string> = {
  readonly value: V;
  readonly label: string;
  readonly description: string;
};

export type RulesetVariationSpec =
  | {
      readonly key: TunableRulesetKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'select';
      readonly options: readonly SelectOptionSpec[];
    }
  | {
      readonly key: TunableRulesetKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'boolean';
    }
  | {
      readonly key: TunableRulesetKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'number';
      readonly min: number;
      readonly max: number;
      readonly step?: number;
      readonly unit?: string;
    }
  | {
      readonly key: TunableRulesetKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'nullable-number';
      readonly min: number;
      readonly max: number;
      readonly nullLabel: string;
      readonly unit?: string;
    }
  | {
      readonly key: TunableRulesetKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'power-list';
    };

/**
 * Single source of truth mapping every tunable `RulesetConfig` key to its UI presentation,
 * group, bounds, and plain-English explanations.
 *
 * Exhaustively typed over `TunableRulesetKey` so adding any new variation to the engine
 * without declaring its catalog metadata fails TypeScript type-checking immediately.
 */
export const RULESET_VARIATION_CATALOG = {
  turnOrderMode: {
    key: 'turnOrderMode',
    group: 'turn-setup',
    label: 'Turn order',
    description: 'Order of moving your explorer and playing a card each turn.',
    control: 'select',
    options: [
      {
        value: 'choice-per-turn',
        label: 'Choice each turn',
        description: 'Pick Move-then-Play or Play-then-Move at the start of every turn.',
      },
      {
        value: 'move-then-play',
        label: 'Move then Play',
        description: 'Move your explorer first, then place a card and use a power.',
      },
      {
        value: 'play-then-move',
        label: 'Play then Move',
        description: 'Place a card and resolve its power before moving your explorer.',
      },
      {
        value: 'play-move-power',
        label: 'Play, Move, then Power',
        description: 'Place a card first, move your explorer, then resolve the card power.',
      },
    ],
  },
  initialHandSize: {
    key: 'initialHandSize',
    group: 'turn-setup',
    label: 'Opening hand size',
    description: 'Cards dealt during setup (1 becomes your Goal, 1 your starting tile).',
    control: 'number',
    min: 3,
    max: 7,
    unit: 'cards',
  },
  optionalPower: {
    key: 'optionalPower',
    group: 'powers',
    label: 'Optional power activation',
    description: 'Allow declining both powers on a played card instead of being forced to use one.',
    control: 'boolean',
  },
  stepsPerMove: {
    key: 'stepsPerMove',
    group: 'movement-hazards',
    label: 'Move steps',
    description: 'Stepping-stone tiles your explorer moves on a standard Move action.',
    control: 'number',
    min: 1,
    max: 12,
    unit: 'steps',
  },
  hazardMoveMode: {
    key: 'hazardMoveMode',
    group: 'movement-hazards',
    label: 'Hazard movement',
    description: 'How movement behaves when hitting a dead-end wall or open void.',
    control: 'select',
    options: [
      {
        value: 'stop-on-hazard',
        label: 'Stop on hazard',
        description: 'Reorient and end remaining steps immediately on walls and voids.',
      },
      {
        value: 'ricochet',
        label: 'Ricochet off hazards',
        description: 'Bounce back and continue spending remaining steps after walls and voids.',
      },
      {
        value: 'ricochet-walls-stop-void',
        label: 'Bounce walls, stop on void',
        description: 'Ricochet off dead-end walls but stop immediately when entering a void.',
      },
    ],
  },
  voidBehavior: {
    key: 'voidBehavior',
    group: 'movement-hazards',
    label: 'Void goal rule',
    description: 'What happens to your Goal card when your explorer steps into the Void.',
    control: 'select',
    options: [
      {
        value: 'optional-swap',
        label: 'Optional goal swap',
        description: 'Choose whether to keep your current Goal or swap for a new one.',
      },
      {
        value: 'replace-goal',
        label: 'Forced goal swap',
        description: 'Always discard your Goal and draw a replacement from the deck.',
      },
      {
        value: 'keep-goal',
        label: 'Always keep goal',
        description: 'Reorient without changing your Goal card.',
      },
    ],
  },
  goalSwapMode: {
    key: 'goalSwapMode',
    group: 'movement-hazards',
    label: 'Void goal draw',
    description: 'How a replacement Goal card is selected when swapping at a Void.',
    control: 'select',
    options: [
      {
        value: 'blind-top',
        label: 'Blind top card',
        description: 'Draw the top card of the deck as your new Goal.',
      },
      {
        value: 'draw2-pick1',
        label: 'Draw 2, pick 1',
        description: 'Reveal 2 cards from the deck, keep 1 as your new Goal, discard the other.',
      },
      {
        value: 'crossroads3',
        label: 'Crossroads (pick 1 of 3)',
        description: 'Choose from a shared 3-card Crossroads display of face-up Goals.',
      },
    ],
  },
  freshHexMode: {
    key: 'freshHexMode',
    group: 'movement-hazards',
    label: 'Fresh-hex scoring',
    description: 'Controls whether re-entering the same card in one turn can score again.',
    control: 'select',
    options: [
      {
        value: 'off',
        label: 'Standard (every entry)',
        description: 'Every card entry during movement scores normally.',
      },
      {
        value: 'once-per-turn',
        label: 'Once per hex per turn',
        description: 'Each board card can score positive points at most once per turn.',
      },
      {
        value: 'exclude-turn-start',
        label: 'Exclude starting hex',
        description: 'Same as once-per-turn, and your starting hex cannot score this turn.',
      },
    ],
  },
  reorientMustFlip: {
    key: 'reorientMustFlip',
    group: 'movement-hazards',
    label: 'Reorient must flip facing',
    description: 'Curiosity and Charm must reverse facing rather than leaving direction unchanged.',
    control: 'boolean',
  },
  devianceMode: {
    key: 'devianceMode',
    group: 'powers',
    label: 'Deviance power',
    description: 'Whether Deviance swaps two maze cards or activates a Sanctuary shield.',
    control: 'select',
    options: [
      {
        value: 'sanctuary',
        label: 'Sanctuary shield',
        description: 'Replaces Deviance with a protective Sanctuary until your next turn.',
      },
      {
        value: 'swap-cards',
        label: 'Swap two cards (printed)',
        description: 'Swap two uninhabited board cards and optionally rotate them.',
      },
    ],
  },
  knowHowMode: {
    key: 'knowHowMode',
    group: 'powers',
    label: 'Know-How power',
    description: 'Whether Know-How removes a card, removes + draws, or becomes Sanctuary.',
    control: 'select',
    options: [
      {
        value: 'remove-only',
        label: 'Remove card (printed)',
        description: 'Discard one uninhabited card from the maze.',
      },
      {
        value: 'remove-and-draw',
        label: 'Remove card & draw 1',
        description: 'Remove an uninhabited card, then draw 1 card and trim to 3.',
      },
      {
        value: 'sanctuary',
        label: 'Sanctuary shield',
        description: 'Replaces Know-How with a protective Sanctuary until your next turn.',
      },
    ],
  },
  sanctuaryMode: {
    key: 'sanctuaryMode',
    group: 'powers',
    label: 'Sanctuary scope',
    description: 'What a Sanctuary shield protects until the caster’s next turn.',
    control: 'select',
    options: [
      {
        value: 'perimeter-and-inhabitants',
        label: '7-card ring + explorers inside',
        description:
          'Shields the 7-card neighborhood around you and every explorer standing in it.',
      },
      {
        value: 'perimeter-only',
        label: '7-card ring only',
        description: 'Shields the 7-card neighborhood from board mutations (no explorer shield).',
      },
      {
        value: 'self-and-perimeter',
        label: 'Self + 7-card ring',
        description: 'Shields both your explorer and the 7-card neighborhood around you.',
      },
      {
        value: 'self-only',
        label: 'Self only',
        description: 'Protects only your explorer from Charm and Command.',
      },
      {
        value: 'self-or-perimeter',
        label: 'Choose self OR ring',
        description: 'Pick either explorer protection or 7-card ring protection each time.',
      },
    ],
  },
  luckMode: {
    key: 'luckMode',
    group: 'powers',
    label: 'Luck power',
    description: 'How the Luck power refreshes your hand or resolves from the deck.',
    control: 'select',
    options: [
      {
        value: 'draw3-keep3',
        label: 'Draw 3, keep 3',
        description: 'Draw 3 cards, then discard down to a 3-card hand.',
      },
      {
        value: 'draw2-keep3',
        label: 'Draw 2, keep 3',
        description: 'Draw 2 cards, then discard down to a 3-card hand.',
      },
      {
        value: 'discard-and-draw',
        label: 'Replace hand (printed)',
        description: 'Discard your entire hand and draw fresh cards.',
      },
      {
        value: 'top-deck-power',
        label: 'Flip top card power',
        description: 'Flip the top card of the deck and immediately use either of its powers.',
      },
    ],
  },
  luckDrawCount: {
    key: 'luckDrawCount',
    group: 'powers',
    label: 'Luck replace-hand draw count',
    description: 'Cards drawn when Luck uses the Replace Hand rule.',
    control: 'number',
    min: 1,
    max: 7,
    unit: 'cards',
  },
  commandMode: {
    key: 'commandMode',
    group: 'powers',
    label: 'Command scoring',
    description: 'How points and hazards resolve when moving another player with Command.',
    control: 'select',
    options: [
      {
        value: 'canonical',
        label: 'Standard',
        description: 'Target scores and suffers hazards normally while pushed.',
      },
      {
        value: 'positional-only',
        label: 'Positional only (no hazards)',
        description: 'Target still scores matches, but dead-end and void penalties are waived.',
      },
      {
        value: 'hijack-score',
        label: 'Hijack score',
        description: 'The Command caster scores the walk against their own Goal.',
      },
    ],
  },
  commandController: {
    key: 'commandController',
    group: 'powers',
    label: 'Command fork control',
    description: 'Who picks intersections when an opponent is moved by Command.',
    control: 'select',
    options: [
      {
        value: 'target-player',
        label: 'Target picks forks',
        description: 'The pushed player chooses their own turns at forks.',
      },
      {
        value: 'active-player',
        label: 'Caster picks forks',
        description: 'The player who used Command steers the target through forks.',
      },
    ],
  },
  commandSteps: {
    key: 'commandSteps',
    group: 'powers',
    label: 'Command steps',
    description: 'Steps another player’s explorer is moved when targeted by Command.',
    control: 'number',
    min: 1,
    max: 12,
    unit: 'steps',
  },
  commandCanWinOnOtherTurn: {
    key: 'commandCanWinOnOtherTurn',
    group: 'powers',
    label: 'Command can trigger win',
    description: 'A pushed player reaching target points during Command wins immediately.',
    control: 'boolean',
  },
  gustoSteps: {
    key: 'gustoSteps',
    group: 'powers',
    label: 'Gusto steps',
    description: 'Bonus tiles moved when activating Gusto.',
    control: 'number',
    min: 1,
    max: 12,
    unit: 'steps',
  },
  stealthScoring: {
    key: 'stealthScoring',
    group: 'powers',
    label: 'Stealth scoring',
    description:
      'Whether Stealth scores every card crossed across white space or only the landing.',
    control: 'select',
    options: [
      {
        value: 'all-entered',
        label: 'All crossed cards',
        description: 'Score every card entered during the Stealth jump.',
      },
      {
        value: 'destination-only',
        label: 'Destination only',
        description: 'Score only the card where the Stealth jump lands.',
      },
    ],
  },
  stealthAllowRevisitCard: {
    key: 'stealthAllowRevisitCard',
    group: 'powers',
    label: 'Stealth allows card revisits',
    description: 'Allow a Stealth shortcut to cross through the same card more than once.',
    control: 'boolean',
  },
  powerChainMode: {
    key: 'powerChainMode',
    group: 'powers',
    label: 'Power chain loop rule',
    description: 'Prevents infinite loops across Faith, Wit, and Lust power chains.',
    control: 'select',
    options: [
      {
        value: 'no-repeat-power',
        label: 'Repeats vanish (canonical)',
        description: 'Once a power is used in a chain, it cannot be picked again in that chain.',
      },
      {
        value: 'no-repeat-source',
        label: 'No repeat source card',
        description: 'A chain cannot invoke the same source card twice.',
      },
      {
        value: 'max-depth',
        label: 'Hard depth cap',
        description: 'Allow repeats up to a fixed chain depth.',
      },
    ],
  },
  maxChainDepth: {
    key: 'maxChainDepth',
    group: 'powers',
    label: 'Max chain depth',
    description: 'Hard depth limit for power chains when using Max Depth mode.',
    control: 'nullable-number',
    min: 1,
    max: 20,
    nullLabel: 'Unlimited',
    unit: 'links',
  },
  greedChainLimit: {
    key: 'greedChainLimit',
    group: 'powers',
    label: 'Greed chain cap',
    description: 'Optional maximum number of extra Greed plays allowed in a single turn.',
    control: 'nullable-number',
    min: 0,
    max: 10,
    nullLabel: 'Unlimited',
    unit: 'plays',
  },
  disabledPowers: {
    key: 'disabledPowers',
    group: 'powers',
    label: 'Disabled powers',
    description: 'Force selected powers to fizzle for custom house rules or balance tests.',
    control: 'power-list',
  },
  sabotageCooldownTurns: {
    key: 'sabotageCooldownTurns',
    group: 'powers',
    label: 'Sabotage cooldown',
    description: 'Rounds of immunity granted automatically after being hit by Charm or Command.',
    control: 'number',
    min: 0,
    max: 5,
    unit: 'rounds',
  },
  avatarSinglePowerGoal: {
    key: 'avatarSinglePowerGoal',
    group: 'powers',
    label: 'Avatar 1-power goal',
    description: 'Experimental: Goal cards score only on their primary Avatar power.',
    control: 'boolean',
  },
  avatarAbilityCharges: {
    key: 'avatarAbilityCharges',
    group: 'powers',
    label: 'Avatar ability charges',
    description: 'Experimental: Per-game active Avatar ability charges per player.',
    control: 'number',
    min: 0,
    max: 5,
    unit: 'charges',
  },
  matchPoints: {
    key: 'matchPoints',
    group: 'scoring-endgame',
    label: 'Goal match points',
    description: 'Points earned when stepping onto a card sharing a power with your Goal.',
    control: 'number',
    min: 1,
    max: 10,
    unit: 'pts',
  },
  mismatchPoints: {
    key: 'mismatchPoints',
    group: 'scoring-endgame',
    label: 'Non-match points',
    description: 'Points (0 or penalty) when entering a card that does not match your Goal.',
    control: 'number',
    min: -5,
    max: 0,
    unit: 'pts',
  },
  deadEndPenalty: {
    key: 'deadEndPenalty',
    group: 'scoring-endgame',
    label: 'Dead-end wall penalty',
    description: 'Points lost when walking into a dead-end wall.',
    control: 'number',
    min: -5,
    max: 0,
    unit: 'pts',
  },
  voidPoints: {
    key: 'voidPoints',
    group: 'scoring-endgame',
    label: 'Void penalty',
    description: 'Points gained or lost when stepping off the maze into the Void.',
    control: 'number',
    min: -5,
    max: 5,
    unit: 'pts',
  },
  allowNegativeScores: {
    key: 'allowNegativeScores',
    group: 'scoring-endgame',
    label: 'Allow negative scores',
    description: 'Let player scores dip below 0 instead of clamping at a 0 floor.',
    control: 'boolean',
  },
  overdriveMode: {
    key: 'overdriveMode',
    group: 'scoring-endgame',
    label: 'Reshuffle overdrive',
    description: 'Optional endgame acceleration triggered after the first deck reshuffle.',
    control: 'select',
    options: [
      {
        value: 'none',
        label: 'Off',
        description: 'Scoring and targets stay constant across reshuffles.',
      },
      {
        value: 'bonus-match-point',
        label: '+1 match point',
        description: 'Goal matches award +1 extra point after the first reshuffle.',
      },
      {
        value: 'lower-target-by-two',
        label: 'Target −2 points',
        description: 'Lowers the winning target by 2 points after the first reshuffle.',
      },
    ],
  },
  deckExhaustionMode: {
    key: 'deckExhaustionMode',
    group: 'scoring-endgame',
    label: 'Empty deck rule',
    description: 'How the game continues when the draw pile runs out of cards.',
    control: 'select',
    options: [
      {
        value: 'reshuffle-then-sudden-death',
        label: 'Reshuffle, then Sudden Death',
        description: 'Reshuffle discards first; if both piles empty, enter Sudden Death.',
      },
      {
        value: 'reshuffle-discard',
        label: 'Reshuffle discard (draw if empty)',
        description: 'Reshuffle discards; end in a tie if deck, discard, and hands all empty.',
      },
      {
        value: 'sudden-death-only',
        label: 'Immediate Sudden Death',
        description: 'Discards stay out; enter Sudden Death as soon as the draw pile empties.',
      },
      {
        value: 'no-reshuffle-draw',
        label: 'No reshuffle (tie on empty)',
        description: 'Discards stay out; play remaining hands then end in a draw.',
      },
      {
        value: 'armageddon-only',
        label: 'Auto Armageddon',
        description: 'Reclaim all uninhabited board cards and discards into a fresh deck.',
      },
      {
        value: 'sudden-death-or-armageddon',
        label: 'Leader chooses (PDF Classic)',
        description: 'The score leader chooses Sudden Death or Armageddon when the deck empties.',
      },
    ],
  },
  voidOnEmptyDeck: {
    key: 'voidOnEmptyDeck',
    group: 'scoring-endgame',
    label: 'Void when deck is empty',
    description: 'Fallback when a player swaps their Goal at a Void with no draw cards left.',
    control: 'select',
    options: [
      {
        value: 'keep-goal',
        label: 'Keep current goal',
        description: 'Keep your existing Goal card when no replacement can be drawn.',
      },
      {
        value: 'draw-discard',
        label: 'Draw from discard',
        description: 'Take the top card of the discard pile as a new Goal.',
      },
      {
        value: 'no-goal',
        label: 'Clear goal',
        description: 'Play without an active Goal until a card becomes available.',
      },
    ],
  },
  deadlockMode: {
    key: 'deadlockMode',
    group: 'scoring-endgame',
    label: 'Sealed-maze deadlock',
    description: 'How to resolve a board where no legal card placement exists.',
    control: 'select',
    options: [
      {
        value: 'draw-tie',
        label: 'End in tie',
        description: 'Immediately end the game in a deadlock draw.',
      },
      {
        value: 'fallback-place',
        label: 'Allow fallback placement',
        description: 'Permit an unconstrained placement to reopen the maze.',
      },
    ],
  },
  infinitePlaymat: {
    key: 'infinitePlaymat',
    group: 'table-playmat',
    label: '37-Hex Play Mat',
    description: 'Play on the bounded 37-hex mat with rim U-turn loops and card replacement.',
    control: 'boolean',
  },
  playmatRimMode: {
    key: 'playmatRimMode',
    group: 'table-playmat',
    label: 'Play Mat rim loops',
    description: 'Perimeter connector loop density around the 37-hex Play Mat.',
    control: 'select',
    options: [
      {
        value: 'half9-loops',
        label: '9 alternating loops (PM9)',
        description: '9 rim U-turn loops alternating with 15 open rim voids.',
      },
      {
        value: 'full18-loops',
        label: '18 full loops (PM18)',
        description: '18 smooth rim U-turn loops with 6 corner voids.',
      },
      {
        value: 'six-loops',
        label: '6 centered loops',
        description: '1 centered rim U-turn loop on each side of the mat.',
      },
      {
        value: 'no-loops',
        label: '0 loops (open rim)',
        description: 'Bounded 37-hex mat with open voids along the entire perimeter.',
      },
    ],
  },
  boardRadiusLimit: {
    key: 'boardRadiusLimit',
    group: 'table-playmat',
    label: 'Board radius cap',
    description: 'Limit how many hex rings outward from center the maze may expand.',
    control: 'nullable-number',
    min: 1,
    max: 10,
    nullLabel: 'Unbounded table',
    unit: 'rings',
  },
  connectivityMode: {
    key: 'connectivityMode',
    group: 'table-playmat',
    label: 'Maze connectivity',
    description: 'Path connection requirement when placing, rotating, or removing cards.',
    control: 'select',
    options: [
      {
        value: 'touched-only',
        label: 'Touched cards connected',
        description: 'Only cards touched by the action must connect to another path.',
      },
      {
        value: 'all-cards',
        label: 'No isolated cards',
        description: 'No card anywhere on the board may be left with zero connections.',
      },
      {
        value: 'single-component',
        label: 'Single connected maze',
        description: 'The entire maze must remain one contiguous connected component.',
      },
    ],
  },
  placementOverflowMode: {
    key: 'placementOverflowMode',
    group: 'table-playmat',
    label: 'Bounded board overflow',
    description: 'How cards are played once a bounded table has no empty legal hex slots.',
    control: 'select',
    options: [
      {
        value: 'replace-to-discard',
        label: 'Replace to discard',
        description: 'Replace an uninhabited card and send the old card to the discard pile.',
      },
      {
        value: 'stack',
        label: 'Skyscraper stack',
        description: 'Bury the old card underneath in a stack.',
      },
    ],
  },
  boardModifyScope: {
    key: 'boardModifyScope',
    group: 'table-playmat',
    label: 'Board-mutation reach',
    description:
      'Which board cards may be targeted by Logic, Brawn, Deviance, Know-How, Creativity.',
    control: 'select',
    options: [
      {
        value: 'any-board',
        label: 'Any uninhabited card',
        description: 'Target any uninhabited, unshielded card on the table.',
      },
      {
        value: 'adjacent-to-any-player',
        label: 'Adjacent to any explorer',
        description: 'Only modify cards adjacent to an explorer.',
      },
      {
        value: 'adjacent-to-self',
        label: 'Adjacent to your explorer',
        description: 'Only modify cards adjacent to your own explorer.',
      },
    ],
  },
  placementScope: {
    key: 'placementScope',
    group: 'table-playmat',
    label: 'Placement reach',
    description: 'Where new cards may be placed relative to explorers.',
    control: 'select',
    options: [
      {
        value: 'any-board',
        label: 'Anywhere adjacent to maze',
        description: 'Place into any legal slot connected to the maze.',
      },
      {
        value: 'adjacent-to-any-player',
        label: 'Near any explorer',
        description: 'Place only into slots adjacent to an explorer.',
      },
      {
        value: 'adjacent-to-self',
        label: 'Near your explorer',
        description: 'Place only into slots adjacent to your own explorer.',
      },
    ],
  },
} as const satisfies Record<TunableRulesetKey, RulesetVariationSpec>;

export const isTunableRulesetKey = (key: string): key is TunableRulesetKey =>
  Object.prototype.hasOwnProperty.call(RULESET_VARIATION_CATALOG, key);

export const ALL_TUNABLE_RULESET_KEYS: readonly TunableRulesetKey[] =
  Object.keys(RULESET_VARIATION_CATALOG).filter(isTunableRulesetKey);

export type VariationOnlineGate = {
  readonly enabled: boolean;
  readonly disabledReason?: string;
  readonly disabledOptions?: Readonly<Record<string, string>>;
};

export type OnlineRulesetPolicy = Readonly<Partial<Record<TunableRulesetKey, VariationOnlineGate>>>;

/**
 * Central enable/disable gate controlling which engine variations are live in the online app.
 * Flip any entry here to expose or retire a variation without diverging from the engine schema.
 */
export const ONLINE_RULESET_POLICY: OnlineRulesetPolicy = {
  maxChainDepth: {
    enabled: false,
    disabledReason: 'Retired in favor of the canonical Repeats-Vanish power chain rule.',
  },
  powerChainMode: {
    enabled: true,
    disabledOptions: {
      'max-depth': 'Hard chain depth caps are retired online.',
    },
  },
  sabotageCooldownTurns: {
    enabled: false,
    disabledReason: 'Retired during v8 balance calibration; superseded by Sanctuary shields.',
  },
  boardModifyScope: {
    enabled: false,
    disabledReason: 'Retired during v8 calibration; full-board targeting is canonical.',
  },
  placementScope: {
    enabled: false,
    disabledReason: 'Retired during v8 calibration; standard maze placement is canonical.',
  },
  placementOverflowMode: {
    enabled: true,
    disabledOptions: {
      stack: 'Skyscraper stacking is retired online in favor of replace-to-discard.',
    },
  },
  avatarSinglePowerGoal: {
    enabled: false,
    disabledReason: 'Experimental Avatar mode is currently disabled for online play.',
  },
  avatarAbilityCharges: {
    enabled: false,
    disabledReason: 'Experimental Avatar abilities are currently disabled for online play.',
  },
};

export const isVariationEnabledOnline = (
  key: TunableRulesetKey,
  policy: OnlineRulesetPolicy = ONLINE_RULESET_POLICY,
): boolean => policy[key]?.enabled !== false;

export const getVariationDisabledReason = (
  key: TunableRulesetKey,
  policy: OnlineRulesetPolicy = ONLINE_RULESET_POLICY,
): string | undefined => (policy[key]?.enabled === false ? policy[key]?.disabledReason : undefined);

export const getOptionDisabledReason = (
  key: TunableRulesetKey,
  optionValue: string,
  policy: OnlineRulesetPolicy = ONLINE_RULESET_POLICY,
): string | undefined => {
  const gate = policy[key];
  if (!gate) return undefined;
  if (!gate.enabled) return gate.disabledReason ?? 'Disabled for online play.';
  return gate.disabledOptions?.[optionValue];
};

export const getEffectiveRulesetValue = (
  rs: RulesetConfig,
  key: TunableRulesetKey,
): RulesetConfig[TunableRulesetKey] => {
  const val = rs[key];
  if (val !== undefined) return val;
  switch (key) {
    case 'playmatRimMode':
      return 'full18-loops';
    case 'overdriveMode':
      return 'none';
    case 'devianceMode':
      return 'swap-cards';
    case 'knowHowMode':
      return 'remove-only';
    case 'sanctuaryMode':
      return 'self-or-perimeter';
    case 'luckMode':
      return 'discard-and-draw';
    case 'commandMode':
      return 'canonical';
    case 'voidBehavior':
      return 'replace-goal';
    case 'hazardMoveMode':
      return 'stop-on-hazard';
    case 'voidPoints':
      return 0;
    case 'luckDrawCount':
      return 3;
    case 'turnOrderMode':
      return 'move-then-play';
    case 'boardModifyScope':
    case 'placementScope':
      return 'any-board';
    case 'sabotageCooldownTurns':
    case 'avatarAbilityCharges':
      return 0;
    case 'avatarSinglePowerGoal':
    case 'optionalPower':
      return false;
    case 'freshHexMode':
      return 'off';
    case 'goalSwapMode':
      return 'blind-top';
    default:
      return CANONICAL_RULESET[key];
  }
};

const valuesEqual = (a: unknown, b: unknown): boolean => {
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((item, idx) => item === b[idx]);
  }
  return a === b;
};

export type RulesetDiffEntry = {
  readonly key: TunableRulesetKey;
  readonly label: string;
  readonly group: RulesetVariationGroup;
  readonly currentValue: unknown;
  readonly baseValue: unknown;
};

export const diffRulesetFromBase = (
  ruleset: RulesetConfig,
  base: RulesetConfig = CANONICAL_ONLINE_RULESET,
): readonly RulesetDiffEntry[] => {
  const diffs: RulesetDiffEntry[] = [];
  for (const key of ALL_TUNABLE_RULESET_KEYS) {
    const currentValue = getEffectiveRulesetValue(ruleset, key);
    const baseValue = getEffectiveRulesetValue(base, key);
    if (!valuesEqual(currentValue, baseValue)) {
      const spec = RULESET_VARIATION_CATALOG[key];
      diffs.push({
        key,
        label: spec.label,
        group: spec.group,
        currentValue,
        baseValue,
      });
    }
  }
  return diffs;
};

export type OnlinePolicyViolation = {
  readonly key: TunableRulesetKey;
  readonly label: string;
  readonly value: unknown;
  readonly reason: string;
};

export type OnlineRulesetValidation =
  | { readonly ok: true }
  | { readonly ok: false; readonly violations: readonly OnlinePolicyViolation[] };

/**
 * Validates that a ruleset does not activate any variation or option disabled by `ONLINE_RULESET_POLICY`.
 * Disabled variations remain valid as long as they stay at their canonical baseline value.
 */
export const validateOnlineRuleset = (
  ruleset: RulesetConfig,
  policy: OnlineRulesetPolicy = ONLINE_RULESET_POLICY,
  canonicalBase: RulesetConfig = CANONICAL_ONLINE_RULESET,
): OnlineRulesetValidation => {
  const violations: OnlinePolicyViolation[] = [];

  for (const key of ALL_TUNABLE_RULESET_KEYS) {
    const gate = policy[key];
    if (!gate) continue;
    const currentValue = getEffectiveRulesetValue(ruleset, key);
    const baseValue = getEffectiveRulesetValue(canonicalBase, key);
    const spec = RULESET_VARIATION_CATALOG[key];

    if (!gate.enabled) {
      if (!valuesEqual(currentValue, baseValue)) {
        violations.push({
          key,
          label: spec.label,
          value: currentValue,
          reason: gate.disabledReason ?? `${spec.label} is not available online.`,
        });
      }
      continue;
    }

    const disabledOptReason =
      typeof currentValue === 'string' ? gate.disabledOptions?.[currentValue] : undefined;
    if (disabledOptReason) {
      violations.push({
        key,
        label: spec.label,
        value: currentValue,
        reason: disabledOptReason,
      });
    }
  }

  return violations.length === 0 ? { ok: true } : { ok: false, violations };
};

const powerPicklist = v.picklist(POWER_NAMES);

const serializeToken = (val: unknown): string => {
  if (val === null) return 'null';
  if (Array.isArray(val)) return val.join('+');
  if (typeof val === 'string' || typeof val === 'number' || typeof val === 'boolean') {
    return String(val);
  }
  return '';
};

const parseTokenForSpec = (
  spec: RulesetVariationSpec,
  raw: string,
): { readonly ok: true; readonly value: unknown } | { readonly ok: false } => {
  switch (spec.control) {
    case 'boolean':
      if (raw === '1' || raw === 'true') return { ok: true, value: true };
      if (raw === '0' || raw === 'false') return { ok: true, value: false };
      return { ok: false };
    case 'number': {
      const n = Number(raw);
      if (!Number.isInteger(n) || n < spec.min || n > spec.max) return { ok: false };
      return { ok: true, value: n };
    }
    case 'nullable-number': {
      if (raw === 'null' || raw === '') return { ok: true, value: null };
      const n = Number(raw);
      if (!Number.isInteger(n) || n < spec.min || n > spec.max) return { ok: false };
      return { ok: true, value: n };
    }
    case 'select': {
      const match = spec.options.find((opt) => opt.value === raw);
      return match ? { ok: true, value: match.value } : { ok: false };
    }
    case 'power-list': {
      if (raw === '' || raw === 'none') return { ok: true, value: [] };
      const parts = raw.split('+').filter(Boolean);
      const out: PowerName[] = [];
      for (const part of parts) {
        const parsed = v.safeParse(powerPicklist, part);
        if (!parsed.success) return { ok: false };
        if (!out.includes(parsed.output)) out.push(parsed.output);
      }
      return { ok: true, value: out };
    }
    default: {
      const exhaustive: never = spec;
      return exhaustive;
    }
  }
};

/**
 * Encodes only ruleset keys that differ from `base` into a compact, readable URL string
 * (`key:value,key:value`), returning `undefined` when identical to `base`.
 */
export const encodeRulesetOverridesParam = (
  ruleset: RulesetConfig,
  base: RulesetConfig = CANONICAL_ONLINE_RULESET,
): string | undefined => {
  const diffs = diffRulesetFromBase(ruleset, base);
  if (diffs.length === 0) return undefined;
  return diffs.map((d) => `${d.key}:${serializeToken(d.currentValue)}`).join(',');
};

/**
 * Decodes a `rules` URL query param (`key:value,...`) onto `base` without throwing.
 * Invalid tokens are reported in `invalidTokens` rather than silently dropped.
 */
export const decodeRulesetOverridesParam = (
  raw: string | undefined,
  base: RulesetConfig = CANONICAL_ONLINE_RULESET,
): {
  readonly ruleset: RulesetConfig;
  readonly invalidTokens: readonly string[];
} => {
  if (!raw || raw.trim().length === 0) {
    return { ruleset: base, invalidTokens: [] };
  }
  const patch: Record<string, unknown> = {};
  const invalidTokens: string[] = [];

  for (const part of raw.split(',')) {
    const trimmed = part.trim();
    if (!trimmed) continue;
    const sep = trimmed.indexOf(':');
    if (sep <= 0) {
      invalidTokens.push(trimmed);
      continue;
    }
    const rawKey = trimmed.slice(0, sep).trim();
    const rawVal = trimmed.slice(sep + 1).trim();
    if (!isTunableRulesetKey(rawKey)) {
      invalidTokens.push(trimmed);
      continue;
    }
    const spec = RULESET_VARIATION_CATALOG[rawKey];
    const parsed = parseTokenForSpec(spec, rawVal);
    if (!parsed.ok) {
      invalidTokens.push(trimmed);
      continue;
    }
    patch[rawKey] = parsed.value;
  }

  if (Object.keys(patch).length === 0) {
    return { ruleset: base, invalidTokens };
  }

  const merged = createRuleset({
    ...base,
    ...(patch as Partial<RulesetConfig>),
    id: base.id,
    name: base.name,
    description: base.description,
    targetPointsByPlayerCount: base.targetPointsByPlayerCount,
  });
  return { ruleset: merged, invalidTokens };
};
