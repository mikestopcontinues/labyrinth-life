import { contractAxisDescription } from './axisContract';

export const POWER_HUES: Record<string, string> = {
  deviance: 'var(--pow-deviance)',
  charm: 'var(--pow-charm)',
  philosophy: 'var(--pow-philosophy)',
  brawn: 'var(--pow-brawn)',
  logic: 'var(--pow-logic)',
  creativity: 'var(--pow-creativity)',
  wit: 'var(--pow-wit)',
  greed: 'var(--pow-greed)',
  luck: 'var(--pow-luck)',
  gusto: 'var(--pow-gusto)',
  'know-how': 'var(--pow-know-how)',
  command: 'var(--pow-command)',
  stealth: 'var(--pow-stealth)',
  faith: 'var(--pow-faith)',
  curiosity: 'var(--pow-curiosity)',
  lust: 'var(--pow-lust)',
};

export const PLAYER_COUNT_COLORS: Record<number, string> = {
  2: 'var(--pcount-2)',
  3: 'var(--pcount-3)',
  4: 'var(--pcount-4)',
  5: 'var(--pcount-5)',
  6: 'var(--pcount-6)',
};

export type RuleCategoryKey = 'turn' | 'hazards' | 'void' | 'powers' | 'endgame';

export interface AxisDescriptor {
  readonly key: EditableAxisKey;
  readonly label: string;
  readonly shortLabel: string;
  readonly group: RuleCategoryKey;
  readonly description: string;
  readonly powerSwatch?: (value: string) => string | null;
}

export type EditableAxisKey =
  | 'board'
  | 'turn_order'
  | 'move_steps'
  | 'power_use'
  | 'fresh_hex'
  | 'mid_stride_play'
  | 'two_player_mode'
  | 'hazards'
  | 'hazard_move'
  | 'void_rule'
  | 'goal_swap'
  | 'market_mode'
  | 'luck'
  | 'command'
  | 'sanctuary_slot'
  | 'sanctuary_mode'
  | 'know_how_override'
  | 'side_hustle_mode'
  | 'greed_reinvention'
  | 'creativity_mode'
  | 'faith_mode'
  | 'deck_exhaustion'
  | 'chapters_mode'
  | 'last_lap_finale'
  | 'target_offset';

export const RULE_CATEGORIES: readonly {
  readonly key: RuleCategoryKey;
  readonly label: string;
  readonly axes: readonly EditableAxisKey[];
}[] = [
  {
    key: 'turn',
    label: 'Board & Turn',
    axes: ['board', 'turn_order', 'power_use', 'fresh_hex', 'mid_stride_play', 'two_player_mode'],
  },
  { key: 'hazards', label: 'Hazards', axes: ['hazards', 'hazard_move'] },
  { key: 'void', label: 'Void & Market', axes: ['void_rule', 'goal_swap', 'market_mode'] },
  {
    key: 'powers',
    label: 'Powers',
    axes: [
      'luck',
      'command',
      'sanctuary_slot',
      'sanctuary_mode',
      'know_how_override',
      'side_hustle_mode',
      'greed_reinvention',
      'creativity_mode',
      'faith_mode',
    ],
  },
  {
    key: 'endgame',
    label: 'Endgame',
    axes: ['deck_exhaustion', 'chapters_mode', 'last_lap_finale', 'target_offset'],
  },
];

export const EDITABLE_AXES: readonly AxisDescriptor[] = [
  {
    key: 'board',
    label: 'Board',
    shortLabel: 'Board',
    group: 'turn',
    description: contractAxisDescription('board'),
  },
  {
    key: 'turn_order',
    label: 'Turn order',
    shortLabel: 'Turn',
    group: 'turn',
    description: contractAxisDescription('turn_order'),
  },
  {
    key: 'power_use',
    label: 'Power activation',
    shortLabel: 'Power',
    group: 'turn',
    description: contractAxisDescription('power_use'),
  },
  {
    key: 'fresh_hex',
    label: 'Fresh-hex scoring',
    shortLabel: 'Fresh hex',
    group: 'turn',
    description: contractAxisDescription('fresh_hex'),
  },
  {
    key: 'mid_stride_play',
    label: 'Mid-stride play',
    shortLabel: 'Mid-stride',
    group: 'turn',
    description: contractAxisDescription('mid_stride_play'),
  },
  {
    key: 'two_player_mode',
    label: '2P mode',
    shortLabel: '2P mode',
    group: 'turn',
    description: contractAxisDescription('two_player_mode'),
  },
  {
    key: 'move_steps',
    label: 'Move steps',
    shortLabel: 'Steps',
    group: 'turn',
    description: 'Base steps per Move action (and Gusto move steps): fixed at 5.',
  },
  {
    key: 'hazards',
    label: 'Hazard penalties',
    shortLabel: 'Hazards',
    group: 'hazards',
    description: contractAxisDescription('hazards'),
  },
  {
    key: 'hazard_move',
    label: 'Hazard movement',
    shortLabel: 'Movement',
    group: 'hazards',
    description: contractAxisDescription('hazard_move'),
  },
  {
    key: 'void_rule',
    label: 'Void goal rule',
    shortLabel: 'Void',
    group: 'void',
    description: contractAxisDescription('void_rule'),
  },
  {
    key: 'goal_swap',
    label: 'Void goal swap',
    shortLabel: 'Goal swap',
    group: 'void',
    description: contractAxisDescription('goal_swap'),
  },
  {
    key: 'market_mode',
    label: 'Open market',
    shortLabel: 'Market',
    group: 'void',
    description: contractAxisDescription('market_mode'),
  },
  {
    key: 'luck',
    label: 'Luck',
    shortLabel: 'Luck',
    group: 'powers',
    description: contractAxisDescription('luck'),
    powerSwatch: () => POWER_HUES.luck ?? null,
  },
  {
    key: 'command',
    label: 'Command',
    shortLabel: 'Command',
    group: 'powers',
    description: contractAxisDescription('command'),
    powerSwatch: () => POWER_HUES.command ?? null,
  },
  {
    key: 'sanctuary_slot',
    label: 'Sanctuary',
    shortLabel: 'Sanctuary',
    group: 'powers',
    description: contractAxisDescription('sanctuary_slot'),
    powerSwatch: (v) => (v === 'none' ? null : (POWER_HUES[v] ?? null)),
  },
  {
    key: 'sanctuary_mode',
    label: 'Sanctuary scope',
    shortLabel: 'Scope',
    group: 'powers',
    description: contractAxisDescription('sanctuary_mode'),
  },
  {
    key: 'know_how_override',
    label: 'Know-How',
    shortLabel: 'Know-How',
    group: 'powers',
    description: contractAxisDescription('know_how_override'),
    powerSwatch: () => POWER_HUES['know-how'] ?? null,
  },
  {
    key: 'side_hustle_mode',
    label: 'Side hustle',
    shortLabel: 'Side hustle',
    group: 'powers',
    description: contractAxisDescription('side_hustle_mode'),
  },
  {
    key: 'greed_reinvention',
    label: 'Greed reinvention',
    shortLabel: 'Greed+',
    group: 'powers',
    description: contractAxisDescription('greed_reinvention'),
    powerSwatch: () => POWER_HUES.greed ?? null,
  },
  {
    key: 'creativity_mode',
    label: 'Creativity source',
    shortLabel: 'Creativity',
    group: 'powers',
    description: contractAxisDescription('creativity_mode'),
    powerSwatch: () => POWER_HUES.creativity ?? null,
  },
  {
    key: 'faith_mode',
    label: 'Faith fallback',
    shortLabel: 'Faith',
    group: 'powers',
    description: contractAxisDescription('faith_mode'),
    powerSwatch: () => POWER_HUES.faith ?? null,
  },
  {
    key: 'deck_exhaustion',
    label: 'Empty deck',
    shortLabel: 'Empty deck',
    group: 'endgame',
    description: contractAxisDescription('deck_exhaustion'),
  },
  {
    key: 'chapters_mode',
    label: 'Chapters of life',
    shortLabel: 'Chapters',
    group: 'endgame',
    description: contractAxisDescription('chapters_mode'),
  },
  {
    key: 'last_lap_finale',
    label: 'Last lap finale',
    shortLabel: 'Last lap',
    group: 'endgame',
    description: contractAxisDescription('last_lap_finale'),
  },
  {
    key: 'target_offset',
    label: 'Point targets',
    shortLabel: 'Targets',
    group: 'endgame',
    description: 'Point target curve by player count (2P–5P).',
  },
];

export const HAZARD_PENALTY_DISPLAY: Record<
  string,
  { readonly label: string; readonly vector: string }
> = {
  'physical-only': { label: 'Walls & Void', vector: '0 / −1 / −1' },
  canonical: { label: 'Mismatch & Walls', vector: '−1 / −1 / 0' },
  'mismatch-only': { label: 'Mismatch', vector: '−1 / 0 / 0' },
  'all-three': { label: 'Mismatch, Walls, & Void', vector: '−1 / −1 / −1' },
};

export const HAZARD_MOVE_DISPLAY: Record<
  string,
  { readonly label: string; readonly vector: string }
> = {
  stop: { label: 'Stop', vector: 'Stop / Stop' },
  'ricochet-walls-stop-void': { label: 'Bounce Walls', vector: 'Bounce / Stop' },
  ricochet: { label: 'Bounce Both', vector: 'Bounce / Bounce' },
};

export const SANCTUARY_MODE_DISPLAY: Record<string, string> = {
  none: 'Off',
  'self-only': 'Self',
  'perim-only': 'Ring',
  'self-and-perim': 'Self & Ring',
  'perim-inhab': 'Ring & Pawns',
  'self-or-perim': 'Self or Ring',
};

export const VALUE_LABELS: Record<string, Record<string, string>> = {
  board: {
    open: 'Open table',
    pm18: 'Play Mat · 18 loops',
    pm9: 'Play Mat · 9 loops',
  },
  turn_order: {
    choice: 'Choice',
    'move-first': 'Move → Play → Power',
    'play-then-move': 'Play → Power → Move',
  },
  move_steps: {
    '5': '5 steps',
  },
  power_use: {
    mandatory: 'Mandatory power',
    optional: 'Optional power',
  },
  hazards: {
    'physical-only': `${HAZARD_PENALTY_DISPLAY['physical-only']!.label} (${HAZARD_PENALTY_DISPLAY['physical-only']!.vector})`,
    canonical: `${HAZARD_PENALTY_DISPLAY.canonical!.label} (${HAZARD_PENALTY_DISPLAY.canonical!.vector})`,
    'mismatch-only': `${HAZARD_PENALTY_DISPLAY['mismatch-only']!.label} (${HAZARD_PENALTY_DISPLAY['mismatch-only']!.vector})`,
    'all-three': `${HAZARD_PENALTY_DISPLAY['all-three']!.label} (${HAZARD_PENALTY_DISPLAY['all-three']!.vector})`,
  },
  void_rule: {
    'auto-replace': 'Auto-replace',
    'optional-swap': 'Optional swap',
  },
  goal_swap: {
    'blind-top': 'Blind top (1)',
    'draw2-pick1': 'Draw 2, pick 1',
    crossroads3: 'Crossroads (3)',
  },
  fresh_hex: {
    off: 'Re-score hexes',
    'once-per-turn': 'Once / turn',
    'exclude-turn-start': 'Exclude start',
  },
  hazard_move: {
    stop: `${HAZARD_MOVE_DISPLAY.stop!.label} (${HAZARD_MOVE_DISPLAY.stop!.vector})`,
    'ricochet-walls-stop-void': `${HAZARD_MOVE_DISPLAY['ricochet-walls-stop-void']!.label} (${HAZARD_MOVE_DISPLAY['ricochet-walls-stop-void']!.vector})`,
    ricochet: `${HAZARD_MOVE_DISPLAY.ricochet!.label} (${HAZARD_MOVE_DISPLAY.ricochet!.vector})`,
  },
  luck: {
    'replace-hand': 'Replace hand',
    'draw2-keep3': 'Draw 2, keep 3',
    'draw3-keep3': 'Draw 3, keep 3',
    'top-deck-power': 'Top-deck power',
    sanctuary: 'Sanctuary',
  },
  sanctuary_slot: {
    none: 'No Sanctuary',
    'know-how': 'Know-How',
    luck: 'Luck',
    deviance: 'Deviance',
  },
  sanctuary_mode: SANCTUARY_MODE_DISPLAY,
  command: {
    canon5: 'Canonical (5)',
    pos5: 'Positional (5)',
    canon3: 'Canonical (3)',
    pos3: 'Positional (3)',
    hijack3: 'Hijack (3)',
  },
  know_how_override: {
    default: 'Standard',
    'remove-only': 'Remove only',
    'remove-and-draw': 'Remove & draw',
  },
  deck_exhaustion: {
    reshuffle: 'Reshuffle',
    'no-reshuffle-sd': 'Sudden Death',
  },
  market_mode: {
    'blind-deck': 'Blind deck',
    'open-2': 'Open Market (2)',
    'open-3': 'Open Market (3)',
  },
  chapters_mode: {
    off: 'No chapters',
    'midlife-50': 'Midlife (50%)',
    'late-twist-66': 'Late twist (66%)',
    'three-act-33-66': 'Three Acts (33%/66%)',
  },
  side_hustle_mode: {
    off: 'Off',
    'luck-only': 'Luck follow-up',
    'know-how-only': 'Know-How follow-up',
    'greed-only': 'Greed follow-up',
  },
  greed_reinvention: {
    off: 'Standard Greed',
    on: 'Greed Reinvention',
  },
  last_lap_finale: {
    off: 'Sudden win',
    on: 'Last Lap Finale',
  },
  mid_stride_play: {
    off: 'Full phase',
    on: 'Mid-Stride Play',
  },
  creativity_mode: {
    'board-only': 'Board only',
    'board-or-market': 'Board or Market',
  },
  faith_mode: {
    'own-goal-only': 'Own goal only',
    'table-goal-fallback': 'Table fallback',
  },
  two_player_mode: {
    standard: 'Standard 2P',
    'twin-explorers-min': 'Twin Explorers (Min)',
    'twin-explorers-sum': 'Twin Explorers (Sum)',
  },
};

export const BOARD_OPTIONS: readonly { readonly value: string; readonly label: string }[] = [
  { value: 'open', label: 'Open table' },
  { value: 'pm18', label: 'Play Mat · 18 loops' },
  { value: 'pm9', label: 'Play Mat · 9 loops' },
];

export const CANONICAL_AXIS_VALUES: Record<EditableAxisKey, readonly string[]> = {
  board: Object.keys(VALUE_LABELS.board!),
  turn_order: Object.keys(VALUE_LABELS.turn_order!),
  move_steps: Object.keys(VALUE_LABELS.move_steps!),
  power_use: Object.keys(VALUE_LABELS.power_use!),
  hazards: Object.keys(VALUE_LABELS.hazards!),
  void_rule: Object.keys(VALUE_LABELS.void_rule!),
  goal_swap: Object.keys(VALUE_LABELS.goal_swap!),
  fresh_hex: Object.keys(VALUE_LABELS.fresh_hex!),
  hazard_move: Object.keys(VALUE_LABELS.hazard_move!),
  luck: Object.keys(VALUE_LABELS.luck!),
  sanctuary_slot: Object.keys(VALUE_LABELS.sanctuary_slot!),
  sanctuary_mode: Object.keys(VALUE_LABELS.sanctuary_mode!),
  command: Object.keys(VALUE_LABELS.command!),
  know_how_override: Object.keys(VALUE_LABELS.know_how_override!),
  deck_exhaustion: Object.keys(VALUE_LABELS.deck_exhaustion!),
  market_mode: Object.keys(VALUE_LABELS.market_mode!),
  chapters_mode: Object.keys(VALUE_LABELS.chapters_mode!),
  side_hustle_mode: Object.keys(VALUE_LABELS.side_hustle_mode!),
  greed_reinvention: Object.keys(VALUE_LABELS.greed_reinvention!),
  last_lap_finale: Object.keys(VALUE_LABELS.last_lap_finale!),
  mid_stride_play: Object.keys(VALUE_LABELS.mid_stride_play!),
  creativity_mode: Object.keys(VALUE_LABELS.creativity_mode!),
  faith_mode: Object.keys(VALUE_LABELS.faith_mode!),
  two_player_mode: Object.keys(VALUE_LABELS.two_player_mode!),
  target_offset: ['0'],
};
