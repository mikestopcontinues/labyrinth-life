import {
  formatAxisValue,
  HAZARD_MOVE_DISPLAY,
  HAZARD_PENALTY_DISPLAY,
  POWER_HUES,
  SANCTUARY_MODE_DISPLAY,
  type RuleCategoryKey,
} from './ruleset';
import type { NonTargetSweepAxisKey } from './sweepSchemas';

export interface SweepOptionMeta {
  readonly value: string;
  readonly label: string;
  readonly hint: string;
  readonly swatch?: string;
}

export interface SweepAxisMeta {
  readonly key: NonTargetSweepAxisKey;
  readonly group: RuleCategoryKey;
  readonly label: string;
  readonly description: string;
  readonly coreValues: readonly string[];
  readonly options: readonly SweepOptionMeta[];
}

export const SWEEP_AXIS_META: readonly SweepAxisMeta[] = [
  {
    key: 'board',
    group: 'turn',
    label: 'Board Surface',
    description: '',
    coreValues: ['open', 'pm18', 'pm9'],
    options: [
      { value: 'open', label: 'Open table', hint: 'unbounded hex grid' },
      { value: 'pm18', label: 'Play Mat · 18 loops', hint: '37 hexes · 18 rim U-turns' },
      { value: 'pm9', label: 'Play Mat · 9 loops', hint: '37 hexes · 9 alternating U-turns' },
    ],
  },
  {
    key: 'turn_order',
    group: 'turn',
    label: 'Turn Order',
    description: '',
    coreValues: ['choice'],
    options: [
      {
        value: 'choice',
        label: formatAxisValue('turn_order', 'choice'),
        hint: 'pick phase order each turn',
      },
      {
        value: 'move-first',
        label: formatAxisValue('turn_order', 'move-first'),
        hint: 'fixed sequence',
      },
      {
        value: 'play-then-move',
        label: formatAxisValue('turn_order', 'play-then-move'),
        hint: 'fixed sequence',
      },
    ],
  },
  {
    key: 'power_use',
    group: 'turn',
    label: 'Power Activation',
    description: '',
    coreValues: ['mandatory'],
    options: [
      { value: 'mandatory', label: 'Mandatory', hint: 'must activate when legal' },
      { value: 'optional', label: 'Optional', hint: 'may skip activation' },
    ],
  },
  {
    key: 'fresh_hex',
    group: 'turn',
    label: 'Fresh-Hex Scoring',
    description: '',
    coreValues: ['off'],
    options: [
      { value: 'off', label: formatAxisValue('fresh_hex', 'off'), hint: 'hexes may re-score' },
      {
        value: 'once-per-turn',
        label: formatAxisValue('fresh_hex', 'once-per-turn'),
        hint: 'max 1 score per hex/turn',
      },
      {
        value: 'exclude-turn-start',
        label: formatAxisValue('fresh_hex', 'exclude-turn-start'),
        hint: 'starting hex cannot score',
      },
    ],
  },
  {
    key: 'mid_stride_play',
    group: 'turn',
    label: 'Mid-Stride Play',
    description: '',
    coreValues: ['off', 'on'],
    options: [
      { value: 'off', label: 'Full phase', hint: 'finish move before playing card' },
      { value: 'on', label: 'Mid-Stride Play', hint: 'play card & power mid-move' },
    ],
  },
  {
    key: 'two_player_mode',
    group: 'turn',
    label: '2P Mode',
    description: '',
    coreValues: ['standard', 'twin-explorers-sum'],
    options: [
      { value: 'standard', label: 'Standard 2P', hint: '1 pawn per player' },
      { value: 'twin-explorers-min', label: 'Twin Explorers (Min)', hint: '2 pawns · min score' },
      { value: 'twin-explorers-sum', label: 'Twin Explorers (Sum)', hint: '2 pawns · sum score' },
    ],
  },
  {
    key: 'hazards',
    group: 'hazards',
    label: 'Hazard Penalties',
    description: '',
    coreValues: ['physical-only'],
    options: (['physical-only', 'canonical', 'mismatch-only', 'all-three'] as const).map(
      (value) => ({
        value,
        label: HAZARD_PENALTY_DISPLAY[value]!.label,
        hint: HAZARD_PENALTY_DISPLAY[value]!.vector,
      }),
    ),
  },
  {
    key: 'hazard_move',
    group: 'hazards',
    label: 'Hazard Movement',
    description: '',
    coreValues: ['stop', 'ricochet-walls-stop-void', 'ricochet'],
    options: (['stop', 'ricochet-walls-stop-void', 'ricochet'] as const).map((value) => ({
      value,
      label: HAZARD_MOVE_DISPLAY[value]!.label,
      hint: HAZARD_MOVE_DISPLAY[value]!.vector,
    })),
  },
  {
    key: 'void_rule',
    group: 'void',
    label: 'Void Goal Rule',
    description: '',
    coreValues: ['optional-swap', 'auto-replace'],
    options: [
      {
        value: 'optional-swap',
        label: formatAxisValue('void_rule', 'optional-swap'),
        hint: 'may cycle goal in Void',
      },
      {
        value: 'auto-replace',
        label: formatAxisValue('void_rule', 'auto-replace'),
        hint: 'always draw a new goal',
      },
    ],
  },
  {
    key: 'goal_swap',
    group: 'void',
    label: 'Void Goal Swap Mode',
    description: '',
    coreValues: ['blind-top'],
    options: [
      {
        value: 'blind-top',
        label: formatAxisValue('goal_swap', 'blind-top'),
        hint: 'draw top goal blindly',
      },
      {
        value: 'draw2-pick1',
        label: formatAxisValue('goal_swap', 'draw2-pick1'),
        hint: 'peek 2 goals, keep 1',
      },
      {
        value: 'crossroads3',
        label: formatAxisValue('goal_swap', 'crossroads3'),
        hint: 'choose 1 of 3 goals (blind deck only)',
      },
    ],
  },
  {
    key: 'market_mode',
    group: 'void',
    label: 'Open Market',
    description: '',
    coreValues: ['blind-deck', 'open-2', 'open-3'],
    options: [
      { value: 'blind-deck', label: 'Blind deck', hint: 'draw top card blindly' },
      { value: 'open-2', label: 'Open Market (2)', hint: '2 face-up draft cards' },
      { value: 'open-3', label: 'Open Market (3)', hint: '3 face-up draft cards' },
    ],
  },
  {
    key: 'luck',
    group: 'powers',
    label: 'Luck',
    description: '',
    coreValues: ['draw3-keep3', 'draw2-keep3', 'replace-hand'],
    options: [
      {
        value: 'draw3-keep3',
        label: 'Draw 3, keep 3',
        hint: 'draw 3, trim to 3',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'draw2-keep3',
        label: 'Draw 2, keep 3',
        hint: 'draw 2, trim to 3',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'replace-hand',
        label: 'Replace hand',
        hint: 'discard hand, draw 3',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'top-deck-power',
        label: 'Top-deck power',
        hint: 'flip top card, use either power',
        swatch: POWER_HUES.luck,
      },
    ],
  },
  {
    key: 'command',
    group: 'powers',
    label: 'Command',
    description: '',
    coreValues: ['pos5', 'canon5', 'hijack3'],
    options: [
      {
        value: 'canon5',
        label: formatAxisValue('command', 'canon5'),
        hint: 'target scores & hazards apply · 5 steps',
        swatch: POWER_HUES.command,
      },
      {
        value: 'pos5',
        label: formatAxisValue('command', 'pos5'),
        hint: 'zero score or hazard changes · 5 steps',
        swatch: POWER_HUES.command,
      },
      {
        value: 'canon3',
        label: formatAxisValue('command', 'canon3'),
        hint: 'target scores & hazards apply · 3 steps',
        swatch: POWER_HUES.command,
      },
      {
        value: 'pos3',
        label: formatAxisValue('command', 'pos3'),
        hint: 'zero score or hazard changes · 3 steps',
        swatch: POWER_HUES.command,
      },
      {
        value: 'hijack3',
        label: formatAxisValue('command', 'hijack3'),
        hint: 'move opponent 3 · caster claims matches',
        swatch: POWER_HUES.command,
      },
    ],
  },
  {
    key: 'sanctuary_slot',
    group: 'powers',
    label: 'Sanctuary',
    description: '',
    coreValues: ['none', 'know-how', 'luck', 'deviance'],
    options: [
      {
        value: 'none',
        label: formatAxisValue('sanctuary_slot', 'none'),
        hint: 'keep all 16 base powers',
      },
      {
        value: 'know-how',
        label: 'Replaces Know-How',
        hint: 'swap out Know-How',
        swatch: POWER_HUES['know-how'],
      },
      {
        value: 'luck',
        label: 'Replaces Luck',
        hint: 'swap out Luck (clears TrimHand)',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'deviance',
        label: 'Replaces Deviance',
        hint: 'swap out Deviance',
        swatch: POWER_HUES.deviance,
      },
    ],
  },
  {
    key: 'sanctuary_mode',
    group: 'powers',
    label: 'Sanctuary Scope',
    description: '',
    coreValues: ['perim-only', 'perim-inhab', 'self-and-perim', 'self-only'],
    options: [
      {
        value: 'self-only',
        label: SANCTUARY_MODE_DISPLAY['self-only']!,
        hint: 'explorer immune to Charm/Command',
      },
      {
        value: 'perim-only',
        label: SANCTUARY_MODE_DISPLAY['perim-only']!,
        hint: '7-card perimeter shield',
      },
      {
        value: 'self-and-perim',
        label: SANCTUARY_MODE_DISPLAY['self-and-perim']!,
        hint: 'explorer + 7-card perimeter',
      },
      {
        value: 'perim-inhab',
        label: SANCTUARY_MODE_DISPLAY['perim-inhab']!,
        hint: '7-card perimeter & explorers on it',
      },
      {
        value: 'self-or-perim',
        label: SANCTUARY_MODE_DISPLAY['self-or-perim']!,
        hint: 'pick explorer or 7-card ring',
      },
    ],
  },
  {
    key: 'know_how_override',
    group: 'powers',
    label: 'Know-How',
    description: '',
    coreValues: ['remove-only', 'remove-and-draw'],
    options: [
      {
        value: 'remove-only',
        label: formatAxisValue('know_how_override', 'remove-only'),
        hint: 'remove a tile, no draw',
        swatch: POWER_HUES['know-how'],
      },
      {
        value: 'remove-and-draw',
        label: formatAxisValue('know_how_override', 'remove-and-draw'),
        hint: 'remove a tile and draw 1',
        swatch: POWER_HUES['know-how'],
      },
    ],
  },
  {
    key: 'side_hustle_mode',
    group: 'powers',
    label: 'Side Hustle',
    description: '',
    coreValues: ['off', 'luck-only', 'know-how-only', 'greed-only'],
    options: [
      { value: 'off', label: 'Off', hint: 'at most one power per played card' },
      {
        value: 'luck-only',
        label: 'Luck follow-up',
        hint: 'Luck also unlocks paired power',
        swatch: POWER_HUES.luck,
      },
      {
        value: 'know-how-only',
        label: 'Know-How follow-up',
        hint: 'Know-How also unlocks paired power',
        swatch: POWER_HUES['know-how'],
      },
      {
        value: 'greed-only',
        label: 'Greed follow-up',
        hint: 'Greed also unlocks paired power',
        swatch: POWER_HUES.greed,
      },
    ],
  },
  {
    key: 'greed_reinvention',
    group: 'powers',
    label: 'Greed Reinvention',
    description: '',
    coreValues: ['off', 'on'],
    options: [
      {
        value: 'off',
        label: 'Standard Greed',
        hint: 'bonus card play onto maze only',
        swatch: POWER_HUES.greed,
      },
      {
        value: 'on',
        label: 'Greed Reinvention',
        hint: 'bonus play may swap a hand card into Goal',
        swatch: POWER_HUES.greed,
      },
    ],
  },
  {
    key: 'creativity_mode',
    group: 'powers',
    label: 'Creativity Source',
    description: '',
    coreValues: ['board-only'],
    options: [
      {
        value: 'board-only',
        label: 'Board only',
        hint: 'swap hand card with board card',
        swatch: POWER_HUES.creativity,
      },
      {
        value: 'board-or-market',
        label: 'Board or Market',
        hint: 'swap hand card with board or Open Market',
        swatch: POWER_HUES.creativity,
      },
    ],
  },
  {
    key: 'faith_mode',
    group: 'powers',
    label: 'Faith Fallback',
    description: '',
    coreValues: ['own-goal-only'],
    options: [
      {
        value: 'own-goal-only',
        label: 'Own goal only',
        hint: 'channel power from your own Goal card',
        swatch: POWER_HUES.faith,
      },
      {
        value: 'table-goal-fallback',
        label: 'Table fallback',
        hint: 'fallback to another player’s Goal if yours cannot fire',
        swatch: POWER_HUES.faith,
      },
    ],
  },
  {
    key: 'deck_exhaustion',
    group: 'endgame',
    label: 'Empty Deck',
    description: '',
    coreValues: ['reshuffle'],
    options: [
      {
        value: 'reshuffle',
        label: formatAxisValue('deck_exhaustion', 'reshuffle'),
        hint: 'shuffle discard into deck',
      },
      {
        value: 'no-reshuffle-sd',
        label: formatAxisValue('deck_exhaustion', 'no-reshuffle-sd'),
        hint: 'empty deck triggers endgame',
      },
    ],
  },
  {
    key: 'chapters_mode',
    group: 'endgame',
    label: 'Chapters of Life',
    description: '',
    coreValues: ['off', 'midlife-50', 'three-act-33-66'],
    options: [
      { value: 'off', label: 'Off', hint: 'single goal all game' },
      { value: 'midlife-50', label: 'Midlife (50%)', hint: '1 goal twist at 50% of target' },
      { value: 'late-twist-66', label: 'Late twist (66%)', hint: '1 goal twist at 66% of target' },
      {
        value: 'three-act-33-66',
        label: 'Three Acts (33%/66%)',
        hint: '2 goal twists at 33% and 66%',
      },
    ],
  },
  {
    key: 'last_lap_finale',
    group: 'endgame',
    label: 'Last Lap Finale',
    description: '',
    coreValues: ['off', 'on'],
    options: [
      { value: 'off', label: 'Sudden win', hint: 'game ends immediately at target' },
      { value: 'on', label: 'Last Lap Finale', hint: 'finish equal turns in final round' },
    ],
  },
];
