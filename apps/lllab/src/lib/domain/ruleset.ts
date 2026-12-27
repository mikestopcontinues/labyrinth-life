import type { ConfigAxes } from './schemas';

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
    description: 'Open unbounded table vs. 37-hex Play Mat with 18 or 9 rim U-turn loops.',
  },
  {
    key: 'turn_order',
    label: 'Turn order',
    shortLabel: 'Turn',
    group: 'turn',
    description: 'Whether players pick phase order each turn or follow a fixed sequence.',
  },
  {
    key: 'power_use',
    label: 'Power activation',
    shortLabel: 'Power',
    group: 'turn',
    description: 'Whether activating a power each turn is mandatory or optional (may decline).',
  },
  {
    key: 'fresh_hex',
    label: 'Fresh-hex scoring',
    shortLabel: 'Fresh hex',
    group: 'turn',
    description:
      'Whether each hex can score repeatedly, once per turn, or excluding your turn-start tile.',
  },
  {
    key: 'mid_stride_play',
    label: 'Mid-stride play',
    shortLabel: 'Mid-stride',
    group: 'turn',
    description: 'Allow playing your card & power mid-move, then resuming remaining steps.',
  },
  {
    key: 'two_player_mode',
    label: '2P mode',
    shortLabel: '2P mode',
    group: 'turn',
    description: 'Standard 1 pawn/player vs. Twin Explorers (2 pawns each, Min or Sum score).',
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
    description: 'Which hazards cost −1 point: Mismatch, Walls, and/or Void.',
  },
  {
    key: 'hazard_move',
    label: 'Hazard movement',
    shortLabel: 'Movement',
    group: 'hazards',
    description: 'Stop on hazard, bounce walls and stop in Void, or bounce both.',
  },
  {
    key: 'void_rule',
    label: 'Void goal rule',
    shortLabel: 'Void',
    group: 'void',
    description: 'Forced goal replacement vs. optional swap when landing in a Void.',
  },
  {
    key: 'goal_swap',
    label: 'Void goal swap',
    shortLabel: 'Goal swap',
    group: 'void',
    description:
      'Under optional goal swap: blind top card, draw 2 pick 1, or Crossroads (pick 1 of 3).',
  },
  {
    key: 'market_mode',
    label: 'Open market',
    shortLabel: 'Market',
    group: 'void',
    description: 'Blind deck draw vs. 2- or 3-card face-up drafting market.',
  },
  {
    key: 'luck',
    label: 'Luck',
    shortLabel: 'Luck',
    group: 'powers',
    description: 'Card draw & 3-card trim rule (or Sanctuary when Luck holds Sanctuary).',
    powerSwatch: () => POWER_HUES.luck ?? null,
  },
  {
    key: 'command',
    label: 'Command',
    shortLabel: 'Command',
    group: 'powers',
    description: 'Who picks forks and max movement steps when pushing with Command.',
    powerSwatch: () => POWER_HUES.command ?? null,
  },
  {
    key: 'sanctuary_slot',
    label: 'Sanctuary',
    shortLabel: 'Sanctuary',
    group: 'powers',
    description: 'Which power slot Sanctuary replaces (or none).',
    powerSwatch: (v) => (v === 'none' ? null : (POWER_HUES[v] ?? null)),
  },
  {
    key: 'sanctuary_mode',
    label: 'Sanctuary scope',
    shortLabel: 'Scope',
    group: 'powers',
    description: 'What Sanctuary protects: Self, Ring, and/or Pawns.',
  },
  {
    key: 'know_how_override',
    label: 'Know-How',
    shortLabel: 'Know-How',
    group: 'powers',
    description: 'Standard remove-and-draw vs. strict remove-only variant.',
    powerSwatch: () => POWER_HUES['know-how'] ?? null,
  },
  {
    key: 'side_hustle_mode',
    label: 'Side hustle',
    shortLabel: 'Side hustle',
    group: 'powers',
    description: 'Single-power +1 bonus scoring when activating that designated power.',
  },
  {
    key: 'greed_reinvention',
    label: 'Greed reinvention',
    shortLabel: 'Greed+',
    group: 'powers',
    description: 'Allow Greed to optionally swap your Goal card in addition to drawing.',
    powerSwatch: () => POWER_HUES.greed ?? null,
  },
  {
    key: 'creativity_mode',
    label: 'Creativity source',
    shortLabel: 'Creativity',
    group: 'powers',
    description: 'Move tiles from board only vs. board or Open Market.',
    powerSwatch: () => POWER_HUES.creativity ?? null,
  },
  {
    key: 'faith_mode',
    label: 'Faith fallback',
    shortLabel: 'Faith',
    group: 'powers',
    description: 'Own goal tiles only vs. table-goal fallback when none on board.',
    powerSwatch: () => POWER_HUES.faith ?? null,
  },
  {
    key: 'deck_exhaustion',
    label: 'Empty deck',
    shortLabel: 'Empty deck',
    group: 'endgame',
    description: 'Reshuffle discard pile vs. Sudden Death once the 120-card deck runs dry.',
  },
  {
    key: 'chapters_mode',
    label: 'Chapters of life',
    shortLabel: 'Chapters',
    group: 'endgame',
    description: 'Proportional one-way goal-change checkpoints (50%, 66%, or 33%/66% of target).',
  },
  {
    key: 'last_lap_finale',
    label: 'Last lap finale',
    shortLabel: 'Last lap',
    group: 'endgame',
    description: 'Equal-turns final round once any player reaches the point target.',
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
    canon5: 'Free Path (5)',
    pos5: 'Fixed Path (5)',
    canon3: 'Free Path (3)',
    pos3: 'Fixed Path (3)',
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
    'luck-only': 'Luck (+1)',
    'know-how-only': 'Know-How (+1)',
    'greed-only': 'Greed (+1)',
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

export function extractTargetLadderFromKey(recordKey?: string): string | null {
  if (!recordKey) return null;
  const lastSeg = recordKey.split('|').at(-1) ?? '';
  if (lastSeg === 'opt') return 'opt';
  const match = /-to-(.+)$/.exec(lastSeg);
  return match?.[1] ? match[1] : null;
}

export function readAxisValue(axes: ConfigAxes, key: EditableAxisKey, recordKey?: string): string {
  switch (key) {
    case 'board':
      return axes.board;
    case 'turn_order':
      return axes.turn_order;
    case 'move_steps':
      return '5';
    case 'power_use':
      return axes.power_use === 'optional' ? 'optional' : 'mandatory';
    case 'hazards':
      return axes.hazards;
    case 'void_rule':
      return axes.void_rule;
    case 'goal_swap':
      if (axes.void_rule !== 'optional-swap') return 'blind-top';
      return axes.goal_swap === 'draw2-pick1' || axes.goal_swap === 'crossroads3'
        ? axes.goal_swap
        : 'blind-top';
    case 'fresh_hex':
      return axes.fresh_hex === 'once-per-turn' || axes.fresh_hex === 'exclude-turn-start'
        ? axes.fresh_hex
        : 'off';
    case 'hazard_move':
      return axes.hazard_move;
    case 'luck':
      return axes.luck;
    case 'sanctuary_slot':
      return axes.sanctuary_slot;
    case 'sanctuary_mode':
      return axes.sanctuary_mode;
    case 'command':
      return axes.command;
    case 'know_how_override':
      return axes.know_how_override || 'default';
    case 'deck_exhaustion':
      return axes.deck_exhaustion || 'reshuffle';
    case 'market_mode':
      return axes.market_mode || 'blind-deck';
    case 'chapters_mode':
      return axes.chapters_mode || 'off';
    case 'side_hustle_mode':
      return axes.side_hustle_mode || 'off';
    case 'greed_reinvention':
      return axes.greed_reinvention || 'off';
    case 'last_lap_finale':
      return axes.last_lap_finale || 'off';
    case 'mid_stride_play':
      return axes.mid_stride_play || 'off';
    case 'creativity_mode':
      return axes.creativity_mode || 'board-only';
    case 'faith_mode':
      return axes.faith_mode || 'own-goal-only';
    case 'two_player_mode':
      return axes.two_player_mode || 'standard';
    case 'target_offset': {
      const ladder = extractTargetLadderFromKey(recordKey);
      if (ladder) return ladder;
      return String(axes.target_offset ?? 0);
    }
    default: {
      const exhaustive: never = key;
      return exhaustive;
    }
  }
}

export function readRecordAxisValue(
  record: { readonly key: string; readonly axes: ConfigAxes },
  key: EditableAxisKey,
): string {
  return readAxisValue(record.axes, key, record.key);
}

const NUMERIC_OFFSET_RE = /^-?\d+$/;

export function compareTargetAxisValues(a: string, b: string): number {
  if (a === 'opt' && b === 'opt') return 0;
  if (a === 'opt') return -1;
  if (b === 'opt') return 1;
  const aNum = NUMERIC_OFFSET_RE.test(a);
  const bNum = NUMERIC_OFFSET_RE.test(b);
  if (aNum && bNum) return Number(a) - Number(b);
  if (aNum) return -1;
  if (bNum) return 1;
  return a.localeCompare(b, undefined, { numeric: true });
}

export function formatAxisValue(key: EditableAxisKey, raw: string): string {
  if (key === 'target_offset') {
    if (raw === 'opt') return 'Auto-optimized (2P–5P)';
    if (NUMERIC_OFFSET_RE.test(raw)) {
      const n = Number(raw);
      return n === 0 ? 'T+0 (base)' : n > 0 ? `T+${n}` : `T${n}`;
    }
    const parts = raw.split('-').map((seg) => {
      const m = /^(\d+)p(\d+)$/i.exec(seg);
      return m ? `${m[1]}P=${m[2]}` : seg;
    });
    return parts.join(' · ');
  }
  return VALUE_LABELS[key]?.[raw] ?? raw;
}

export function formatCompactAxisValue(key: EditableAxisKey, raw: string): string {
  if (key === 'target_offset') {
    if (raw === 'opt') return 'Auto T*';
    if (NUMERIC_OFFSET_RE.test(raw)) {
      const n = Number(raw);
      return n === 0 ? 'T+0' : n > 0 ? `T+${n}` : `T${n}`;
    }
    const nums = raw.split('-').map((seg) => {
      const m = /^\d+p(\d+)$/i.exec(seg);
      return m ? m[1]! : seg;
    });
    return nums.join('/');
  }
  if (key === 'hazards') {
    return HAZARD_PENALTY_DISPLAY[raw]?.vector ?? raw;
  }
  if (key === 'hazard_move') {
    return HAZARD_MOVE_DISPLAY[raw]?.vector ?? raw;
  }
  if (key === 'board') return raw === 'open' ? 'Open' : raw.toUpperCase();
  if (key === 'move_steps') return `${raw} steps`;
  if (key === 'sanctuary_mode') return SANCTUARY_MODE_DISPLAY[raw] ?? raw;
  return VALUE_LABELS[key]?.[raw] ?? raw;
}

export interface RulesetDisplayToken {
  readonly text: string;
  readonly swatch?: string;
}

export interface RulesetDisplayLines {
  readonly turn: readonly RulesetDisplayToken[];
  readonly hazardsVoid: readonly RulesetDisplayToken[];
  readonly powersEndgame: readonly RulesetDisplayToken[];
}

export function formatRulesetLines(axes: ConfigAxes): RulesetDisplayLines {
  const turn: RulesetDisplayToken[] = [
    { text: formatCompactAxisValue('board', axes.board) },
    { text: formatAxisValue('turn_order', axes.turn_order) },
    {
      text: formatAxisValue('power_use', axes.power_use === 'optional' ? 'optional' : 'mandatory'),
    },
  ];
  if (axes.fresh_hex && axes.fresh_hex !== 'off') {
    turn.push({ text: formatAxisValue('fresh_hex', axes.fresh_hex) });
  }
  if (axes.mid_stride_play === 'on') {
    turn.push({ text: formatAxisValue('mid_stride_play', 'on') });
  }
  if (axes.two_player_mode && axes.two_player_mode !== 'standard') {
    turn.push({ text: formatAxisValue('two_player_mode', axes.two_player_mode) });
  }

  const hazardsVoid: RulesetDisplayToken[] = [
    { text: formatCompactAxisValue('hazards', axes.hazards) },
    { text: formatCompactAxisValue('hazard_move', axes.hazard_move) },
    { text: formatAxisValue('void_rule', axes.void_rule) },
  ];
  if (axes.void_rule === 'optional-swap') {
    hazardsVoid.push({
      text: formatAxisValue('goal_swap', axes.goal_swap ?? 'blind-top'),
    });
  }
  if (axes.market_mode && axes.market_mode !== 'blind-deck') {
    hazardsVoid.push({ text: formatAxisValue('market_mode', axes.market_mode) });
  }

  const powersEndgame: RulesetDisplayToken[] = [
    { text: formatAxisValue('luck', axes.luck), swatch: POWER_HUES.luck },
    { text: formatAxisValue('command', axes.command), swatch: POWER_HUES.command },
  ];
  if (axes.sanctuary_slot !== 'none') {
    const scope =
      axes.sanctuary_mode && axes.sanctuary_mode !== 'none'
        ? ` · ${SANCTUARY_MODE_DISPLAY[axes.sanctuary_mode] ?? axes.sanctuary_mode}`
        : '';
    powersEndgame.push({
      text: `${formatAxisValue('sanctuary_slot', axes.sanctuary_slot)}${scope}`,
      swatch: POWER_HUES[axes.sanctuary_slot],
    });
  }
  if (
    axes.sanctuary_slot !== 'know-how' &&
    axes.know_how_override &&
    axes.know_how_override !== 'default'
  ) {
    powersEndgame.push({
      text: formatAxisValue('know_how_override', axes.know_how_override),
      swatch: POWER_HUES['know-how'],
    });
  }
  if (axes.side_hustle_mode && axes.side_hustle_mode !== 'off') {
    powersEndgame.push({ text: formatAxisValue('side_hustle_mode', axes.side_hustle_mode) });
  }
  if (axes.greed_reinvention === 'on') {
    powersEndgame.push({
      text: formatAxisValue('greed_reinvention', 'on'),
      swatch: POWER_HUES.greed,
    });
  }
  if (axes.creativity_mode === 'board-or-market') {
    powersEndgame.push({
      text: formatAxisValue('creativity_mode', 'board-or-market'),
      swatch: POWER_HUES.creativity,
    });
  }
  if (axes.faith_mode === 'table-goal-fallback') {
    powersEndgame.push({
      text: formatAxisValue('faith_mode', 'table-goal-fallback'),
      swatch: POWER_HUES.faith,
    });
  }
  powersEndgame.push({
    text: formatAxisValue('deck_exhaustion', axes.deck_exhaustion || 'reshuffle'),
  });
  if (axes.chapters_mode && axes.chapters_mode !== 'off') {
    powersEndgame.push({ text: formatAxisValue('chapters_mode', axes.chapters_mode) });
  }
  if (axes.last_lap_finale === 'on') {
    powersEndgame.push({ text: formatAxisValue('last_lap_finale', 'on') });
  }

  return { turn, hazardsVoid, powersEndgame };
}

export function formatRulesetRowLabel(axes: ConfigAxes): string {
  const lines = formatRulesetLines(axes);
  return [...lines.turn, ...lines.hazardsVoid, ...lines.powersEndgame]
    .map((t) => t.text)
    .join(' · ');
}

export function isZeroTensionHazard(_hazards: string): boolean {
  return false;
}

export interface MetricGuideItem {
  readonly key: string;
  readonly name: string;
  readonly group: 'ai' | 'audience' | 'evidence' | 'roles';
  readonly unit: string;
  readonly direction: string;
  readonly plainEnglish: string;
  readonly caveat?: string;
}

export const METRIC_GUIDE: readonly MetricGuideItem[] = [
  {
    key: 'eb246',
    name: 'AI Score (2·4·6P)',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Sample-size-adjusted AI balance score across 2, 4, and 6 players (averaging Skill, Pacing, Drama, and Fairness). Pulls noisy small-sample spikes back toward the average.',
    caveat:
      'Rank by the adjusted score rather than unadjusted averages so 24-game flukes do not outrank 180-game winners.',
  },
  {
    key: 'eb5',
    name: 'AI Score (2–6P)',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Adjusted AI balance score across all five player counts (2P, 3P, 4P, 5P, and 6P) whenever all five were tested (falls back to 2·4·6P on older 3-count runs).',
  },
  {
    key: 'raw',
    name: 'Unadjusted AI Score',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Plain observed average across all tested player counts before sample-size adjustment.',
    caveat:
      'Low-sample runs (24–36 games) bounce around; compare with the adjusted score before trusting a jump.',
  },
  {
    key: 'avgN',
    name: 'Games / Match',
    group: 'evidence',
    unit: 'games',
    direction: 'Higher = more certain',
    plainEnglish:
      'Average paired games tested per player count. Runs with 36 or fewer games are flagged as low sample; finalists are confirmed at 180 games.',
  },
  {
    key: 'skill',
    name: 'Skill Depth',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Rewards playing smarter: measures how reliably stronger AI beats weaker AI on identical deals.',
  },
  {
    key: 'pacing',
    name: 'Pacing & Length',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Targets a crisp ~30–48 turn game with tight worst-case length (95th percentile) and almost zero Sudden Death stalls.',
  },
  {
    key: 'arc',
    name: 'Drama & Comebacks',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Measures late lead changes, tense second-half decisions, and close runner-up finishes.',
  },
  {
    key: 'fairness',
    name: 'Seat & Power Fairness',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Equal win rates across turn positions, all 16 powers staying useful, and low pure-grief turns.',
  },
  {
    key: 'lossPct',
    name: 'Turn Setbacks',
    group: 'ai',
    unit: '%',
    direction: 'Lower = gentler',
    plainEnglish: 'Share of turns that lose points from a mismatch, dead-end, or Void penalty.',
  },
  {
    key: 'ded',
    name: 'Dead-End Dodges',
    group: 'ai',
    unit: 'per 100 turns',
    direction: 'Ideal: 0.00',
    plainEnglish:
      'How often players intentionally ram a 0-point dead-end wall to bail out of a risky move.',
    caveat:
      'Rules without a dead-end penalty let players abuse this exploit without paying for it.',
  },
  {
    key: 'vl',
    name: 'Void Loops',
    group: 'ai',
    unit: 'per 100 turns',
    direction: 'Lower is cleaner',
    plainEnglish: 'How often players step into a Void while still holding an active Goal card.',
  },
  {
    key: 'coalition',
    name: 'Expected BGG Rating',
    group: 'audience',
    unit: '1–10 BGG',
    direction: 'Higher is better',
    plainEnglish:
      'Weighted expected BoardGameGeek rating across our six target player groups based on game pace, sting, teach time, and player-count fit.',
    caveat:
      'Rules with zero hazard stakes can look artificially kind — toggle "Require hazard stakes" to filter them out.',
  },
  {
    key: 'lossAversion',
    name: 'Sting Feel (Loss Aversion)',
    group: 'audience',
    unit: '0–0.85',
    direction: 'Lower = kinder',
    plainEnglish:
      'How painful negative-point setbacks, forced pushes, and sub-zero scores feel to human players.',
  },
  {
    key: 'teachMin',
    name: 'Estimated Teach Time',
    group: 'audience',
    unit: 'minutes',
    direction: 'Lower = easier entry',
    plainEnglish:
      'Projected rules-explanation time based on active powers, turn-order choices, and edge-case exceptions.',
  },
  {
    key: 'churnPct',
    name: 'Predicted Bounce Rate',
    group: 'audience',
    unit: '%',
    direction: 'Lower is better',
    plainEnglish: 'Share of target players projected to rate the game 5 or below and walk away.',
  },
  {
    key: 'jointScore',
    name: 'Combined Score (2·4·6P)',
    group: 'audience',
    unit: '0–100',
    direction: 'Reference only',
    plainEnglish:
      'Blends AI Balance (2·4·6P) with Expected BGG Rating into one summary number. Use it as a quick guide, not the sole truth — always inspect both axes.',
  },
  {
    key: 'jointScore5p',
    name: 'Combined Score (2–6P)',
    group: 'audience',
    unit: '0–100',
    direction: 'Reference only',
    plainEnglish:
      'Blends full 5-player-count AI Balance (2–6P) with Expected BGG Rating for rulesets tested across all five player counts.',
  },
  {
    key: 'role_comp',
    name: 'Role Deck Score',
    group: 'roles',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Overall 0–100 quality score combining five independent evaluators (Grok, Fable, Astra, Carbon, and Playtest) plus full-deck fit (power match, distinct wording, and balanced themes).',
  },
  {
    key: 'role_delta',
    name: 'Score Change vs. Original',
    group: 'roles',
    unit: '−100 to +100 pts',
    direction: 'Higher is better',
    plainEnglish:
      'How many points a replacement role gains or loses compared with the original card.',
  },
  {
    key: 'role_optimal',
    name: 'Top Pick Badge',
    group: 'roles',
    unit: 'deck recommendation',
    direction: 'Best whole-deck fit',
    plainEnglish:
      'Marks the strongest replacement for this card when balancing the entire 120-card deck without repeating words or themes.',
  },
  {
    key: 'role_punch_appeal',
    name: 'Punch & Appeal',
    group: 'roles',
    unit: '1.0–10.0',
    direction: 'Higher is better',
    plainEnglish:
      'Critic ratings for phrasing sharpness and wit (Punch) alongside how fun and evocative the character feels with its two powers (Appeal).',
  },
  {
    key: 'role_clr',
    name: 'Print Margin (Clearance)',
    group: 'roles',
    unit: 'mm',
    direction: '≥ 2.20 mm required',
    plainEnglish:
      'Tightest physical gap between the printed role letters and the border of the center hexagon on a physical card.',
  },
  {
    key: 'role_set_gradient',
    name: 'Overall Deck Health Score',
    group: 'roles',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Whole-deck score combining average card quality across all 120 roles minus penalties for skewed variety across the 5 theme dimensions and repeated root words.',
  },
];
