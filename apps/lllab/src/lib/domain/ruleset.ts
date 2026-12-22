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

export interface AxisDescriptor {
  readonly key: EditableAxisKey;
  readonly label: string;
  readonly shortLabel: string;
  readonly group: 'structure' | 'hazards' | 'powers' | 'pacing';
  readonly description: string;
  readonly powerSwatch?: (value: string) => string | null;
}

export type EditableAxisKey =
  | 'board'
  | 'turn_order'
  | 'move_steps'
  | 'power_use'
  | 'hazards'
  | 'void_rule'
  | 'goal_swap'
  | 'fresh_hex'
  | 'hazard_move'
  | 'luck'
  | 'sanctuary_slot'
  | 'sanctuary_mode'
  | 'command'
  | 'know_how_override'
  | 'deck_exhaustion'
  | 'target_offset';

export const EDITABLE_AXES: readonly AxisDescriptor[] = [
  {
    key: 'board',
    label: 'Board',
    shortLabel: 'Board',
    group: 'structure',
    description: 'Open unbounded table vs. 37-hex Play Mat with 18, 9, or 0 rim U-turn loops.',
  },
  {
    key: 'turn_order',
    label: 'Turn order',
    shortLabel: 'Turn',
    group: 'structure',
    description: 'Whether players pick phase order each turn or follow a fixed sequence.',
  },
  {
    key: 'move_steps',
    label: 'Move steps',
    shortLabel: 'Steps',
    group: 'structure',
    description: 'Base steps per Move action (and Gusto move steps): 5, 6, or 7.',
  },
  {
    key: 'power_use',
    label: 'Power activation',
    shortLabel: 'Power',
    group: 'structure',
    description: 'Whether activating a power each turn is mandatory or optional (may decline).',
  },
  {
    key: 'hazards',
    label: 'Hazard penalties',
    shortLabel: 'Hazards',
    group: 'hazards',
    description: 'Which hazards cost −1 point: symbol mismatch, dead-end wall, and/or Void.',
  },
  {
    key: 'void_rule',
    label: 'Void goal rule',
    shortLabel: 'Void',
    group: 'hazards',
    description: 'Forced goal replacement vs. optional swap when landing in a Void.',
  },
  {
    key: 'goal_swap',
    label: 'Void goal draw',
    shortLabel: 'Goal swap',
    group: 'hazards',
    description:
      'Under optional goal swap: blind top card, draw 2 pick 1, or Crossroads (pick 1 of 3).',
  },
  {
    key: 'fresh_hex',
    label: 'Fresh-hex scoring',
    shortLabel: 'Fresh hex',
    group: 'hazards',
    description:
      'Whether each hex can score repeatedly, once per turn, or excluding your turn-start tile.',
  },
  {
    key: 'hazard_move',
    label: 'Hazard movement',
    shortLabel: 'Bounce',
    group: 'hazards',
    description: 'Stop on hazard, ricochet off all hazards, or bounce walls and stop on Void.',
  },
  {
    key: 'luck',
    label: 'Luck rework',
    shortLabel: 'Luck',
    group: 'powers',
    description: 'Card draw & 3-card trim rule for the Luck power.',
    powerSwatch: () => POWER_HUES.luck ?? null,
  },
  {
    key: 'sanctuary_slot',
    label: 'Sanctuary slot',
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
    description:
      'What Sanctuary protects: perimeter only, self only, self + perimeter, or perimeter + players.',
  },
  {
    key: 'command',
    label: 'Command rule',
    shortLabel: 'Command',
    group: 'powers',
    description: 'Who picks forks and max movement steps when pushing with Command.',
    powerSwatch: () => POWER_HUES.command ?? null,
  },
  {
    key: 'know_how_override',
    label: 'Know-How rule',
    shortLabel: 'Know-How',
    group: 'powers',
    description: 'Standard remove-and-draw vs. strict remove-only variant.',
    powerSwatch: () => POWER_HUES['know-how'] ?? null,
  },
  {
    key: 'deck_exhaustion',
    label: 'Empty deck rule',
    shortLabel: 'Endgame',
    group: 'pacing',
    description: 'Reshuffle discard pile vs. Sudden Death once the 120-card deck runs dry.',
  },
  {
    key: 'target_offset',
    label: 'Target score',
    shortLabel: 'Target',
    group: 'pacing',
    description: 'Point target curve by player count (e.g., 24/20/18/16/15 across 2P–6P).',
  },
];

export const VALUE_LABELS: Record<string, Record<string, string>> = {
  board: {
    open: 'Open table',
    pm18: 'Play Mat · 18 loops',
    pm9: 'Play Mat · 9 loops',
    pm0: 'Play Mat · 0 loops',
  },
  turn_order: {
    choice: 'Choice per turn',
    'move-first': 'Move first',
    'play-move-power': 'Play · Move · Power',
    'play-then-move': 'Play · Power · Move',
  },
  move_steps: {
    '5': '5 steps',
    '6': '6 steps',
    '7': '7 steps',
  },
  power_use: {
    mandatory: 'mandatory',
    optional: 'optional (may decline)',
  },
  hazards: {
    'physical-only': 'Physical-only (0/−1/−1)',
    canonical: 'Canonical (−1/−1/0)',
    'mismatch-only': 'Mismatch-only (−1/0/0)',
    'dead-end-only': 'Dead-end-only (0/−1/0)',
    'void-only': 'Void-only (0/0/−1)',
    'mismatch-void': 'Mismatch + Void (−1/0/−1)',
    'all-three': 'All three (−1/−1/−1)',
    'zero-stakes': 'Zero stakes (0/0/0)',
  },
  void_rule: {
    'auto-replace': 'auto-replace goal',
    'optional-swap': 'optional goal swap',
  },
  goal_swap: {
    'blind-top': 'blind top (1 card)',
    'draw2-pick1': 'draw 2, pick 1',
    crossroads3: 'Crossroads (pick 1 of 3)',
  },
  fresh_hex: {
    off: 'off (re-score allowed)',
    'once-per-turn': 'once per turn',
    'exclude-turn-start': 'exclude turn-start hex',
  },
  hazard_move: {
    stop: 'stop on hazard',
    ricochet: 'ricochet',
    'ricochet-walls-stop-void': 'bounce walls · stop void',
  },
  luck: {
    'replace-hand': 'replace hand',
    'draw2-keep3': 'draw 2, keep 3',
    'draw3-keep3': 'draw 3, keep 3',
    'top-deck-power': 'top-deck power',
  },
  sanctuary_slot: {
    none: 'none',
    'know-how': 'Know-How',
    deviance: 'Deviance',
  },
  sanctuary_mode: {
    none: 'off',
    'perim-only': 'perimeter only',
    'self-only': 'self only',
    'self-and-perim': 'self + perimeter',
    'perim-inhab': 'perimeter + inhabitants',
    'self-or-perim': 'self or perimeter',
  },
  command: {
    canon5: 'canonical (5)',
    canon3: 'canonical (3)',
    pos5: 'positional (5)',
    pos3: 'positional (3)',
    target5: 'target picks (5)',
    target3: 'target picks (3)',
    'target-pos5': 'target positional (5)',
    'target-pos3': 'target positional (3)',
    hijack4: 'hijack walk (4)',
    hijack3: 'hijack walk (3)',
  },
  know_how_override: {
    default: 'standard',
    'remove-only': 'remove-only',
    'remove-and-draw': 'remove & draw',
  },
  deck_exhaustion: {
    reshuffle: 'reshuffle discard',
    'no-reshuffle-sd': 'no reshuffle (SD)',
  },
};

export const BOARD_OPTIONS: readonly { readonly value: string; readonly label: string }[] = [
  { value: 'open', label: 'Open table' },
  { value: 'pm18', label: 'Play Mat · 18 loops' },
  { value: 'pm9', label: 'Play Mat · 9 loops' },
  { value: 'pm0', label: 'Play Mat · 0 loops' },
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
      return axes.move_steps === '6' || axes.move_steps === '7' ? axes.move_steps : '5';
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
      return axes.deck_exhaustion ?? 'reshuffle';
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
    if (raw === 'opt') return 'Auto-optimized (2P–6P)';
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
    const short: Record<string, string> = {
      'physical-only': '0/−1/−1',
      canonical: '−1/−1/0',
      'mismatch-only': '−1/0/0',
      'dead-end-only': '0/−1/0',
      'void-only': '0/0/−1',
      'mismatch-void': '−1/0/−1',
      'all-three': '−1/−1/−1',
      'zero-stakes': '0/0/0',
    };
    return short[raw] ?? raw;
  }
  if (key === 'board') return raw === 'open' ? 'Open' : raw.toUpperCase();
  if (key === 'move_steps') return `${raw} steps`;
  if (key === 'power_use') return raw === 'optional' ? 'opt-power' : 'mandatory';
  if (key === 'fresh_hex') {
    if (raw === 'once-per-turn') return 'fresh-hex';
    if (raw === 'exclude-turn-start') return 'no-start-hex';
    return 'off';
  }
  if (key === 'goal_swap') {
    if (raw === 'draw2-pick1') return 'swap 2→1';
    if (raw === 'crossroads3') return 'swap 3→1';
    return 'blind-top';
  }
  if (key === 'hazard_move') {
    return raw === 'ricochet-walls-stop-void' ? 'wall-bounce' : raw;
  }
  return raw;
}

export function isZeroTensionHazard(hazards: string): boolean {
  return hazards === 'zero-stakes' || hazards === 'void-only';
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
