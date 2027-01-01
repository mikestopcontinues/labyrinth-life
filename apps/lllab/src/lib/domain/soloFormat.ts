import { ownLookup } from './narrow';

export interface SoloVariationSpec {
  /** Short readable headline matching Multi Rules card/header titles. */
  readonly headline: string;
  /** Compact 1-line summary for metric notes, tooltips, and footer strips. */
  readonly shortSummary: string;
  /** Primary tokens (core target, clock, resource) — bold Line 1 in tables. */
  readonly primaryTokens: readonly string[];
  /** Secondary tokens (mode-defining rules & mechanics) — muted Line 2 in tables. */
  readonly ruleTokens: readonly string[];
  /** Optional flags/modifiers (omitted rules, burns, stuns) — muted Line 3 in tables. */
  readonly modifierTokens: readonly string[];
  /** Ordered flat list of mode-specific readable tokens (excluding raw slugs). */
  readonly allTokens: readonly string[];
  /** True when parsed from a structured `bx/<mode>:k=v|...` label. */
  readonly isStructured: boolean;
}

const VALUE_LABELS: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  erosion: {
    none: 'Intact maze',
    'wake-collapse': 'Crumbling tiles',
  },
  hunter_motion: {
    'always-1': 'Hunter steps 1 toward',
    'always-one-hex-toward': 'Hunter steps 1 toward',
    'score-1': 'Hunter steps after score',
    'score-triggered-one-hex': 'Hunter steps after score',
    'clockwork-pursue': 'Follow arrow or pivot',
  },
  strike_severity: {
    'torch-only': 'Lose 1 torch',
    'one-torch-only': 'Lose 1 torch',
    'torch-minus1': 'Lose 1 torch & 1 pt',
    'one-torch-minus1': 'Lose 1 torch & 1 pt',
  },
  rival_board_mode: {
    advance: 'Step & turn',
    'clockwork-advance': 'Step & turn',
    'gap-pause': 'Pause at gaps',
    'clockwork-advance-gap-pause': 'Pause at gaps',
    'seek-fast': 'Direct chase',
    'hex-arrow-seek-fast': 'Direct chase',
  },
  obsession: {
    none: 'No Obsession',
    'fixed-stun': 'Obsession stun',
    'fixed-redirect-deny-stun': 'Obsession stun',
  },
  synergy: {
    'cross-twin': 'Orbit link (2–3 hexes)',
    'twin-sightline': 'Straight sightline',
  },
  collision_rule: {
    'lose-life': 'Cost life / card',
    'swap-goals': 'Collision swaps goals',
  },
  motion: {
    wandering: 'Wandering Patron',
    'wandering-celebrity': 'Wandering Patron',
    'rotate-60': 'Spin in place (60°)',
    'rotate-60-cw': 'Spin in place (60°)',
    'rotate60-cw': 'Spin in place (60°)',
  },
  scoring: {
    'panorama-2': 'Distance (max 2)',
    'panorama-3': 'Distance (max 3)',
    'dual-lens': 'Dual lens (+3 pair)',
    strict: 'Adjacent 1 / Vista 2',
    'strict-sightline': 'Adjacent 1 / Vista 2',
  },
};

const FLAT_SWAP_VALUE_LABELS: Readonly<Record<string, string>> = {
  'always-1': 'Hunter steps 1 toward',
  'always-one-hex-toward': 'Hunter steps 1 toward',
  'score-1': 'Steps after score',
  'score-triggered-one-hex': 'Steps after score',
  'clockwork-pursue': 'Follow arrow or pivot',
  'torch-only': 'Lose 1 torch',
  'one-torch-only': 'Lose 1 torch',
  'torch-minus1': 'Lose 1 torch & 1 pt',
  'one-torch-minus1': 'Lose 1 torch & 1 pt',
  'clockwork-advance': 'Step & turn',
  'clockwork-advance-gap-pause': 'Pause at gaps',
  'seek-fast': 'Direct chase',
  'hex-arrow-seek-fast': 'Direct chase',
  'fixed-redirect-deny-stun': 'Obsession stun',
  'fixed-stun': 'Obsession stun',
  'cross-twin': 'Orbit link (2–3 hexes)',
  'cross-twin-resonance': 'Orbit link (2–3 hexes)',
  'twin-sightline': 'Straight sightline',
  'lose-life': 'Cost life / card',
  'swap-goals': 'Swap goals',
  'wandering-celebrity': 'Wandering Patron',
  'rotate-60-cw': 'Spin in place (60°)',
  'rotate60-cw': 'Spin in place (60°)',
  'dual-lens': 'Dual lens (+3 pair)',
  'strict-sightline': 'Adjacent 1 / Vista 2',
  'wake-collapse': 'Crumbling tiles',
  'stay-put-stun1': 'Stay put (stun 1)',
  'verbatim-pawn': 'Verbatim pawn',
  'mode-verb': 'Mode verb',
  'draw2-keep3-return-bottom': 'Draw 2, keep 3',
};

const PRIMARY_KEY_ORDER = [
  'target_points',
  'win_race_target',
  'goal_quota_each',
  'deck_size',
  'torches',
  'rival_race_target',
] as const;

const RULE_KEY_ORDER = [
  'goal_entries_to_bank',
  'open_goal_count',
  'open_commissions',
  'scoring',
  'motion',
  'hunter_motion',
  'strike_severity',
  'rival_board_mode',
  'synergy',
  'follow_steps',
  'collision_rule',
] as const;

const MODIFIER_KEY_ORDER = [
  'erosion',
  'obsession',
  'stalker_stun_on_match',
  'taste_persona',
  'diva_selfie',
  'muse_on_bank',
  'restless_burn_cards',
  'zero_death_burn_cards',
] as const;

const HANDLED_KEYS = new Set<string>([
  ...PRIMARY_KEY_ORDER,
  ...RULE_KEY_ORDER,
  ...MODIFIER_KEY_ORDER,
]);

function stripLeadingPrefix(label: string): string {
  const slash = label.indexOf('/');
  return slash >= 0 ? label.slice(slash + 1) : label;
}

function formatBoolToken(val: string, onLabel: string, offLabel: string): string {
  return val === 'true' ? onLabel : offLabel;
}

function formatKnownKv(key: string, value: string): string | null {
  switch (key) {
    case 'target_points':
      return `Target ${value}`;
    case 'win_race_target':
      return `Race to ${value}`;
    case 'rival_race_target':
      return `Rival ${value} claims`;
    case 'deck_size':
      return /^\d+$/.test(value) ? `${value}-card deck` : humanizeSoloSwapValue(value);
    case 'torches':
      return `${value} ${value === '1' ? 'torch' : 'torches'}`;
    case 'goal_quota_each':
      return `${value} goals/twin`;
    case 'goal_entries_to_bank':
      return value === '1' ? '1 visit/goal' : `${value} visits/goal`;
    case 'open_goal_count':
      return `${value} open goals`;
    case 'open_commissions':
      return `${value} commissions`;
    case 'follow_steps':
      return `Follow ${value} steps`;
    case 'restless_burn_cards':
      return value === '1' ? 'Stall −1 card' : `Stall −${value} cards`;
    case 'zero_death_burn_cards':
      return value === '0'
        ? '3 shared lives'
        : value === '1'
          ? 'Deck clock (−1/stall)'
          : `Deck clock (−${value}/stall)`;
    case 'stalker_stun_on_match':
      return formatBoolToken(value, 'Stalker stun', 'No Stalker card');
    case 'taste_persona':
      return formatBoolToken(value, "Patron's Taste", 'No Taste card');
    case 'diva_selfie':
      return formatBoolToken(value, 'Selfie turnover', 'No Selfie turnover');
    case 'muse_on_bank':
      return formatBoolToken(value, 'Twin Muse', 'No Twin Muse');
    case 'erosion':
    case 'hunter_motion':
    case 'strike_severity':
    case 'rival_board_mode':
    case 'obsession':
    case 'synergy':
    case 'collision_rule':
    case 'motion':
    case 'scoring': {
      const table = ownLookup(VALUE_LABELS, key);
      const mapped = table ? ownLookup(table, value) : undefined;
      if (mapped !== undefined) return mapped.length > 0 ? mapped : null;
      return humanizeSoloSwapValue(value);
    }
    default: {
      const prettyKey = key.replaceAll('_', ' ').replace(/\b\w/g, (ch) => ch.toUpperCase());
      const prettyVal =
        value === 'true' ? 'On' : value === 'false' ? 'Off' : humanizeSoloSwapValue(value);
      return `${prettyKey}: ${prettyVal}`;
    }
  }
}

function parseBxSpec(label: string): SoloVariationSpec | null {
  if (!label.startsWith('bx/')) return null;
  const colon = label.indexOf(':');
  if (colon < 0) return null;
  const body = label.slice(colon + 1);
  if (body.length === 0) return null;

  const kv = new Map<string, string>();
  for (const part of body.split('|')) {
    const eq = part.indexOf('=');
    if (eq <= 0) continue;
    kv.set(part.slice(0, eq), part.slice(eq + 1));
  }
  if (kv.size === 0) return null;

  const collect = (keys: readonly string[]): string[] => {
    const out: string[] = [];
    for (const k of keys) {
      const v = kv.get(k);
      if (v === undefined) continue;
      const tok = formatKnownKv(k, v);
      if (tok) out.push(tok);
    }
    return out;
  };

  const primaryTokens = collect(PRIMARY_KEY_ORDER);
  const ruleTokens = collect(RULE_KEY_ORDER);
  const modifierTokens = collect(MODIFIER_KEY_ORDER);
  for (const [k, v] of kv) {
    if (HANDLED_KEYS.has(k)) continue;
    const tok = formatKnownKv(k, v);
    if (tok) modifierTokens.push(tok);
  }

  const allTokens = [...primaryTokens, ...ruleTokens, ...modifierTokens];
  const headlineParts = primaryTokens.length > 0 ? primaryTokens : allTokens.slice(0, 3);
  const headline = headlineParts.join(' · ');
  const shortSummary = headline;

  return {
    headline,
    shortSummary,
    primaryTokens,
    ruleTokens,
    modifierTokens,
    allTokens,
    isStructured: true,
  };
}

function parseHistoricalWaveLabel(label: string): SoloVariationSpec | null {
  const bare = stripLeadingPrefix(label);
  if (!bare.includes('-')) return null;
  const rawBase = bare.split('#')[0] ?? bare;
  const hasAblation = bare.includes('#');
  const segments = rawBase.split('-');

  // Only rewrite known historical sweep slug patterns (`v7-*`, `w4-*`, `w5-*`, etc.)
  const looksLikeWaveSlug =
    /^(?:v\d|w\d|wave\d|phase\d|p\d)/.test(label) &&
    segments.some((s) => /^(?:t\d+|d\d+|l\d+|r\d+)$/.test(s));
  if (!looksLikeWaveSlug) return null;

  const isOrbit = label.includes('orbit') || segments.includes('lives');
  const isShadow = label.includes('shadow');
  const isRival = label.includes('rival');

  let targetToken: string | null = null;
  let deckToken: string | null = null;
  let resourceToken: string | null = null;
  let rivalToken: string | null = null;
  let stalkerToken: string | null = null;
  const ruleTokens: string[] = [];
  const modifierTokens: string[] = [];

  for (let i = 0; i < segments.length; i += 1) {
    const seg = segments[i]!;
    let m: RegExpExecArray | null;
    if ((m = /^t(\d+)$/.exec(seg))) {
      targetToken = `Target ${m[1]}`;
    } else if ((m = /^d(\d+)$/.exec(seg))) {
      deckToken = `${m[1]}-card deck`;
    } else if ((m = /^l(\d+)$/.exec(seg))) {
      resourceToken = isOrbit
        ? `${m[1]} ${m[1] === '1' ? 'life' : 'lives'}`
        : `${m[1]} ${m[1] === '1' ? 'torch' : 'torches'}`;
    } else if ((m = /^r(\d+)$/.exec(seg)) && isRival && i > 0) {
      rivalToken = `Rival ${m[1]} claims`;
    } else if ((m = /^burn(\d+)$/.exec(seg))) {
      modifierTokens.push(
        isOrbit
          ? m[1] === '1'
            ? 'Deck clock (−1/stall)'
            : `Deck clock (−${m[1]}/stall)`
          : m[1] === '1'
            ? 'Stall −1 card'
            : `Stall −${m[1]} cards`,
      );
    } else if ((m = /^(\d+)entry$/.exec(seg))) {
      ruleTokens.push(m[1] === '1' ? '1 visit/goal' : `${m[1]} visits/goal`);
    } else if (seg === 'lives' && isOrbit) {
      if (!ruleTokens.includes('Cost life / card')) {
        ruleTokens.push('Cost life / card');
      }
    } else if (isShadow && (seg === 's5' || seg === 'stun')) {
      stalkerToken = 'Stalker stun';
    } else if (seg === 'moatpause') {
      ruleTokens.push('Pause at gaps');
    } else if (seg === 'panorama') {
      ruleTokens.push('Distance-scaled');
    } else if (seg === 'diva') {
      modifierTokens.push('Selfie turnover');
    } else if (seg === 'taste1' || seg === 'taste') {
      modifierTokens.push("Patron's Taste");
    } else if (seg === 'notaste') {
      modifierTokens.push('No Taste card');
    } else if (seg === 'muse') {
      modifierTokens.push('Twin Muse');
    } else if (seg === 'zerodeath') {
      modifierTokens.push('Deck-only clock');
    } else if (seg === '53') {
      ruleTokens.push('5-lead / 3-follow');
    } else if (seg === 'cozy') {
      modifierTokens.push('Cozy tier');
    }
  }
  if (isShadow) {
    if (stalkerToken) {
      modifierTokens.unshift(stalkerToken);
    } else if (segments.some((s) => /^s[23]$/.test(s))) {
      modifierTokens.unshift('No Stalker card');
    }
  }
  const primaryTokens = [targetToken, deckToken, resourceToken, rivalToken].filter(
    (tok): tok is string => tok !== null,
  );
  if (hasAblation) {
    const ab = bare.split('#')[1];
    if (ab) modifierTokens.push(`Ablation: ${ab.replaceAll('-', ' ')}`);
  }

  const allTokens = [...primaryTokens, ...ruleTokens, ...modifierTokens];
  if (allTokens.length === 0) return null;

  const headline =
    primaryTokens.length > 0 ? primaryTokens.join(' · ') : allTokens.slice(0, 3).join(' · ');
  return {
    headline,
    shortSummary: headline,
    primaryTokens,
    ruleTokens,
    modifierTokens,
    allTokens,
    isStructured: false,
  };
}

/**
 * Formats any solo configuration label (`bx/...`, historical `v7-*`/`w5-*` wave slugs, or plain
 * names) into Multi-Rules-style readable headline and token lines.
 */
export function formatSoloVariationSpec(label: string): SoloVariationSpec {
  const bx = parseBxSpec(label);
  if (bx) return bx;
  const hist = parseHistoricalWaveLabel(label);
  if (hist) return hist;
  const bare = stripLeadingPrefix(label);
  return {
    headline: bare,
    shortSummary: bare,
    primaryTokens: [bare],
    ruleTokens: [],
    modifierTokens: [],
    allTokens: [bare],
    isStructured: false,
  };
}

/** Humanizes raw single-knob swap values (including enum wrappers like `distance-scaled(cap=3)`). */
export function humanizeSoloSwapValue(raw: string): string {
  if (raw === 'true') return 'On';
  if (raw === 'false') return 'Off';
  if (raw === 'null') return 'None';
  if (/^-?\d+(?:\.\d+)?$/.test(raw)) return raw;

  const direct = ownLookup(FLAT_SWAP_VALUE_LABELS, raw);
  if (direct) return direct;

  const parens = raw.indexOf('(');
  if (parens > 0 && raw.endsWith(')')) {
    const tag = raw.slice(0, parens);
    const args = raw.slice(parens + 1, -1);
    if (tag === 'deck-as-clock' && /^\d+$/.test(args)) {
      return `${args}-card deck`;
    }
    if (tag === 'separate-clock' && /^\d+$/.test(args)) {
      return `${args}-turn clock`;
    }
    if (tag === 'distance-scaled') {
      return `Distance-scaled (${args.replaceAll('=', ' ')})`;
    }
    const niceTag = ownLookup(FLAT_SWAP_VALUE_LABELS, tag) ?? tag.replaceAll('-', ' ');
    return `${niceTag} (${args.replaceAll(',', ', ')})`;
  }
  return raw.replaceAll('-', ' ');
}
