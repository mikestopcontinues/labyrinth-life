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
  | 'hazards'
  | 'void_rule'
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
    key: 'hazards',
    label: 'Hazard penalties',
    shortLabel: 'Hazards',
    group: 'hazards',
    description: 'Which events deduct −1 pt: mismatch, dead-end, and/or void ({0, −1}³ cube).',
  },
  {
    key: 'void_rule',
    label: 'Void goal rule',
    shortLabel: 'Void',
    group: 'hazards',
    description: 'Forced goal replacement vs. optional swap when landing in a Void.',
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
    shortLabel: 'Sanc slot',
    group: 'powers',
    description: 'Which canonical power slot Sanctuary replaces (or none).',
    powerSwatch: (v) => (v === 'none' ? null : (POWER_HUES[v] ?? null)),
  },
  {
    key: 'sanctuary_mode',
    label: 'Sanctuary scope',
    shortLabel: 'Sanc scope',
    group: 'powers',
    description:
      'What Sanctuary shields: perimeter only, self + perimeter, or perimeter + inhabitants.',
  },
  {
    key: 'command',
    label: 'Command rework',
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
    description: 'Default remove-and-draw vs. strict 1-edit remove-only override.',
    powerSwatch: () => POWER_HUES['know-how'] ?? null,
  },
  {
    key: 'deck_exhaustion',
    label: 'Deck exhaustion',
    shortLabel: 'Endgame',
    group: 'pacing',
    description: 'Reshuffle discard pile vs. Sudden Death once the 120-card deck runs dry.',
  },
  {
    key: 'target_offset',
    label: 'Target offset',
    shortLabel: 'Target Δ',
    group: 'pacing',
    description: 'Shift applied to the baseline target-point curve (e.g., +1 = 19/18/16 on Kit 2).',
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
  hazard_move: {
    stop: 'stop on hazard',
    ricochet: 'ricochet',
    'ricochet-walls-stop-void': 'bounce walls · stop void',
  },
  luck: {
    'replace-hand': 'replace hand',
    'draw2-keep3': 'draw 2, keep 3',
    'draw3-keep3': 'draw 3, keep 3',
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

export function extractTargetLadderFromKey(recordKey?: string): string | null {
  if (!recordKey) return null;
  const lastSeg = recordKey.split('|').at(-1) ?? '';
  const match = /-to-(.+)$/.exec(lastSeg);
  return match?.[1] ? match[1] : null;
}

export function readAxisValue(axes: ConfigAxes, key: EditableAxisKey, recordKey?: string): string {
  switch (key) {
    case 'board':
      return axes.board;
    case 'turn_order':
      return axes.turn_order;
    case 'hazards':
      return axes.hazards;
    case 'void_rule':
      return axes.void_rule;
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
  const aNum = NUMERIC_OFFSET_RE.test(a);
  const bNum = NUMERIC_OFFSET_RE.test(b);
  if (aNum && bNum) return Number(a) - Number(b);
  if (aNum) return -1;
  if (bNum) return 1;
  return a.localeCompare(b, undefined, { numeric: true });
}

export function formatAxisValue(key: EditableAxisKey, raw: string): string {
  if (key === 'target_offset') {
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
    name: 'AI Score (EB246)',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Empirical-Bayes shrunk balance score across 2P, 4P, and 6P (mean of Skill, Pacing, Arc, and Fairness). Pulls noisy low-N peaks toward the prior mean.',
    caveat:
      'Always rank by EB246, not raw score, so N=24 waves cannot masquerade as N=180 winners.',
  },
  {
    key: 'eb5',
    name: 'AI Score (EB5 · 2P–6P)',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'All-5-player-count Empirical-Bayes shrunk balance score incorporating 2P, 3P, 4P, 5P, and 6P cells when all five counts are simulated (falls back to EB246 on 3-count legacy configs).',
  },
  {
    key: 'raw',
    name: 'Raw AI Score',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish: 'Unshrunk observed average across all simulated player counts for this config.',
    caveat: 'Gap 1 peaks sit around N=24–36; compare against EB246 before trusting a jump.',
  },
  {
    key: 'avgN',
    name: 'Sample Precision (N)',
    group: 'evidence',
    unit: 'games/match',
    direction: 'Higher = tighter CI',
    plainEnglish:
      'Mean paired CRN games per match cell. N ≤ 36 is marked unconfirmed; W3 finalists run at N=180.',
  },
  {
    key: 'skill',
    name: 'Skill Pillar',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Rewards playing smarter: combines Expert vs. Club AI rank lift and search-depth advantage on identical deals.',
  },
  {
    key: 'pacing',
    name: 'Pacing Pillar',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Targets crisp ~30–48 turn duration with bounded p95 tail length and near-zero Sudden Death.',
  },
  {
    key: 'arc',
    name: 'Arc & Drama Pillar',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Measures late lead changes, contested second-half games, and close runner-up margins.',
  },
  {
    key: 'fairness',
    name: 'Fairness Pillar',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Equal seat win chances, all 16 powers remaining playable, and low pure-grief turns.',
  },
  {
    key: 'lossPct',
    name: 'Punished Turns',
    group: 'ai',
    unit: '%',
    direction: 'Lower = gentler',
    plainEnglish: 'Share of turns that net negative points (mismatch, dead-end, or void sting).',
  },
  {
    key: 'ded',
    name: 'Dead-End Dodges',
    group: 'ai',
    unit: 'per 100 turns',
    direction: 'Ideal: 0.00',
    plainEnglish:
      'How often players deliberately ram 0-point dead-end walls to abort a risky walk.',
    caveat:
      'Mismatch-only lets players dodge ~1.0/100t without paying a penalty in the current audience model.',
  },
  {
    key: 'vl',
    name: 'Live-Goal Voids',
    group: 'ai',
    unit: 'per 100 turns',
    direction: 'Lower is cleaner',
    plainEnglish: 'How often players step into Void while still holding a live Goal card.',
  },
  {
    key: 'coalition',
    name: 'BGG Coalition Rating',
    group: 'audience',
    unit: '1–10 BGG',
    direction: 'Higher is better',
    plainEnglish:
      'Weighted expected BoardGameGeek rating across the addressable player coalition from telemetryBridge.',
    caveat:
      'Zero-stakes and void-only rulesets float high until a tension floor is added to Loop 1 calibration.',
  },
  {
    key: 'lossAversion',
    name: 'Loss-Aversion Sting',
    group: 'audience',
    unit: '0–0.85',
    direction: 'Lower = kinder',
    plainEnglish:
      'Kahneman–Tversky (λ=2.25) asymmetric penalty from point deductions, involuntary pushes, and below-zero scores.',
  },
  {
    key: 'teachMin',
    name: 'Estimated Teach',
    group: 'audience',
    unit: 'minutes',
    direction: 'Lower = easier entry',
    plainEnglish:
      'Modelled rules explanation time driven by active powers, turn-order choice, distinct penalty magnitudes, and exceptions.',
  },
  {
    key: 'churnPct',
    name: 'Predicted Bounce',
    group: 'audience',
    unit: '%',
    direction: 'Lower is better',
    plainEnglish: 'Share of the addressable coalition projected to rate 5 or below (hard bounce).',
  },
  {
    key: 'jointScore',
    name: 'Joint Score (246)',
    group: 'audience',
    unit: '0–100',
    direction: 'Reference only',
    plainEnglish:
      'Composite combining 2P/4P/6P AI EB246 and normalized BGG Coalition scores. Never treat it as the sole truth — inspect both axes independently.',
  },
  {
    key: 'jointScore5p',
    name: 'Joint5_EB (2P–6P)',
    group: 'audience',
    unit: '0–100',
    direction: 'Reference only',
    plainEnglish:
      'All-5-player-count composite combining EB5 (2P–6P) with normalized BGG Coalition score for champions evaluated across all five player counts.',
  },
  {
    key: 'role_comp',
    name: 'Comp (Set-Fit Score)',
    group: 'roles',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Smooth logistic 0–100 score across the 5-evaluator ensemble (Grok 4.7, Fable 5.2, Astra 6.3, Carbon, Decision-2) standardized over all 582 evaluated roles, integrating human-persona and power-gate rules plus 120-card set-harmony (avoiding word/proper-noun collisions and balancing walks of life).',
  },
  {
    key: 'role_delta',
    name: '(±Δ) vs. Original',
    group: 'roles',
    unit: '−100 to +100 pts',
    direction: 'Higher is better',
    plainEnglish: 'Direct New Comp − Original Comp gain on the 0–100 Set-Fit scale.',
  },
  {
    key: 'role_optimal',
    name: 'Optimal Badge',
    group: 'roles',
    unit: 'set-level flag',
    direction: 'Coordinate-ascent pick',
    plainEnglish:
      'Marks the pick chosen by Joint 120-Card Coordinate Ascent to maximize the full-deck objective J(D) without colliding on words or proper nouns with other cards.',
  },
  {
    key: 'role_punch_appeal',
    name: 'Punch & Appeal',
    group: 'roles',
    unit: '1.0–10.0',
    direction: 'Higher is better',
    plainEnglish:
      'Unnormalized 4-critic ratings of phrasing sharpness / highbrow Labyrinth Life twist (Punch) and dual-power character delight (Appeal).',
  },
  {
    key: 'role_clr',
    name: 'Clr (Role Hex Clearance)',
    group: 'roles',
    unit: 'mm',
    direction: '≥ 2.20 mm required',
    plainEnglish:
      'Shortest physical distance from formatted role-title glyph ink to the inner stroke of the center Role Hexagon on a printed card.',
  },
  {
    key: 'role_set_gradient',
    name: 'J(D) & ΔJ (Set Gradient Tab)',
    group: 'roles',
    unit: '0–100 / deck-sum pts',
    direction: 'Higher is better',
    plainEnglish:
      'Portfolio objective of the full 120-card deck (mean card utility − 5-axis KL imbalance − word/proper-noun collisions); ΔJ in the Set Gradient frontier table equals 120 × a card’s marginal shift on J(D).',
  },
];
