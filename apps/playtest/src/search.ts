import {
  CANONICAL_SEAT_COLORS,
  COMPACT_AXIS_SHORT_KEYS,
  decodeRulesetUrlDiff,
  encodeRulesetUrlDiff,
  type CompactAxisShortKey,
} from '@lablife/contract';
import {
  createRuleset,
  getDefaultTargetPoints,
  ONLINE_RULESET_POLICY,
  RULESET_PRESETS,
  SOLO_PRESET_IDS,
  validateOnlineRuleset,
  validateRulesetCoherence,
  type AiDifficulty,
  type EdgeIdx,
  type OnlinePolicyViolation,
  type OnlineRulesetPolicy,
  type OnlineRulesetValidation,
  type PlayerConfig,
  type PlayerControl,
  type RulesetCoherenceResult,
  type RulesetConfig,
} from '@lablife/engine';
import * as v from 'valibot';
import { applyLockedRulesetAxes, PLAYTEST_CANONICAL_RULESET } from './lockedRulesetAxes';

const AI_TIERS = [
  'easy',
  'medium',
  'hard',
  'az-novice',
  'az-casual',
  'az-club',
  'az-expert',
  'az-master',
  'az-oracle',
] as const satisfies readonly AiDifficulty[];

const PLAYER_CONTROLS = ['human', ...AI_TIERS] as const satisfies readonly PlayerControl[];

const AI_SPEEDS = ['paused', 'slow', 'normal', 'fast'] as const;
export type AiSpeed = (typeof AI_SPEEDS)[number];

export const OPPONENT_MODES = ['relaxed', 'standard', 'sharp', 'master', 'pass-and-play'] as const;
export type OpponentMode = (typeof OPPONENT_MODES)[number];

export const OPPONENT_MODE_META: Readonly<
  Record<
    OpponentMode,
    {
      readonly label: string;
      readonly hint: string;
      readonly control: PlayerControl;
    }
  >
> = {
  relaxed: {
    label: 'Relaxed',
    hint: 'Light AlphaZero opponent — ideal for learning the maze.',
    control: 'az-novice',
  },
  standard: {
    label: 'Standard',
    hint: 'Balanced AlphaZero opponent — crisp pace, rewarding tactics.',
    control: 'az-casual',
  },
  sharp: {
    label: 'Sharp',
    hint: 'Club-strength AlphaZero with 48-sim lookahead.',
    control: 'az-club',
  },
  master: {
    label: 'Master',
    hint: 'Deep AlphaZero search — tough, deliberate play.',
    control: 'az-master',
  },
  'pass-and-play': {
    label: 'Pass & Play',
    hint: 'All human seats on one shared device.',
    control: 'human',
  },
};

const aiTierSchema = v.picklist(AI_TIERS);
const playerControlSchema = v.picklist(PLAYER_CONTROLS);
const aiSpeedSchema = v.picklist(AI_SPEEDS);

const STRICT_INT_RE = /^-?\d+$/;

const optionalIntInRange = (min: number, max: number) =>
  v.fallback(
    v.optional(
      v.pipe(
        v.union([v.string(), v.number()]),
        v.transform((raw) => {
          if (typeof raw === 'number') return raw;
          const trimmed = raw.trim();
          return STRICT_INT_RE.test(trimmed) ? Number(trimmed) : Number.NaN;
        }),
        v.number(),
        v.integer(),
        v.minValue(min),
        v.maxValue(max),
      ),
    ),
    undefined,
  );

const optionalBool = v.fallback(
  v.optional(
    v.pipe(
      v.union([v.string(), v.boolean()]),
      v.transform((raw) => {
        if (typeof raw === 'boolean') return raw;
        if (raw === '1' || raw === 'true') return true;
        if (raw === '0' || raw === 'false') return false;
        return undefined;
      }),
    ),
  ),
  undefined,
);

const countUnicodeScalars = (s: string): number => {
  let count = 0;
  for (let i = 0; i < s.length; i += 1) {
    const code = s.codePointAt(i);
    if (code !== undefined && code > 0xffff) i += 1;
    count += 1;
  }
  return count;
};

const optionalTrimmedString = (maxLength: number) =>
  v.fallback(
    v.optional(
      v.pipe(
        v.string(),
        v.trim(),
        v.minLength(1),
        v.check((s) => countUnicodeScalars(s) <= maxLength),
      ),
    ),
    undefined,
  );

const PLAY_MODES = ['mp', 'solo'] as const;

export const playSearchSchema = v.object({
  mode: v.fallback(v.optional(v.picklist(PLAY_MODES)), undefined),
  solo: v.fallback(v.optional(v.picklist(SOLO_PRESET_IDS)), undefined),
  seed: optionalTrimmedString(128),
  kit: optionalTrimmedString(64),
  bd: optionalTrimmedString(48),
  to: optionalTrimmedString(48),
  pu: optionalTrimmedString(48),
  fh: optionalTrimmedString(48),
  hz: optionalTrimmedString(48),
  hm: optionalTrimmedString(48),
  vr: optionalTrimmedString(48),
  gs: optionalTrimmedString(48),
  de: optionalTrimmedString(48),
  lk: optionalTrimmedString(48),
  cm: optionalTrimmedString(48),
  ss: optionalTrimmedString(48),
  sm: optionalTrimmedString(48),
  kh: optionalTrimmedString(48),
  ms: optionalTrimmedString(48),
  tp: optionalTrimmedString(48),
  mk: optionalTrimmedString(48),
  sh: optionalTrimmedString(48),
  gr: optionalTrimmedString(48),
  cr: optionalTrimmedString(48),
  fa: optionalTrimmedString(48),
  ch: optionalTrimmedString(48),
  ll: optionalTrimmedString(48),
  rx: optionalTrimmedString(1024),
  players: optionalIntInRange(2, 6),
  ai: v.fallback(v.optional(aiTierSchema), undefined),
  seats: optionalTrimmedString(256),
  names: optionalTrimmedString(384),
  target: optionalIntInRange(3, 100),
  speed: v.fallback(v.optional(aiSpeedSchema), undefined),
  goals: optionalBool,
});

export type PlaySearchInput = v.InferInput<typeof playSearchSchema>;
export type PlaySearch = v.InferOutput<typeof playSearchSchema>;

export const DEFAULT_RULESET: RulesetConfig = PLAYTEST_CANONICAL_RULESET;

const AI_TIER_SHORT_LABELS: Readonly<Record<AiDifficulty, string>> = {
  easy: 'Easy',
  medium: 'Med',
  hard: 'Hard',
  'az-novice': 'Relaxed',
  'az-casual': 'Standard',
  'az-club': 'Sharp',
  'az-expert': 'Expert',
  'az-master': 'Master',
  'az-oracle': 'Oracle',
};

const DEFAULT_AI_NAMES = ['Aria', 'Milo', 'Nova', 'Soren', 'Kira'] as const;

const KIT_ALIAS_TO_PRESET_ID: Readonly<Record<string, string>> = {
  kit1: 'v8-kit1-double-crown',
  kit2: 'v8-kit2-simpler-ring',
  kit3: 'v8-kit3-max-bgg-open',
  kit4: 'v8-kit4-purist-1edit',
  pm9: 'v8-kit1-playmat-pm9',
};

const PRESET_ID_TO_KIT_ALIAS: Readonly<Record<string, string>> = {
  'v8-kit1-double-crown': 'kit1',
  'v8-kit2-simpler-ring': 'kit2',
  'v8-kit3-max-bgg-open': 'kit3',
  'v8-kit4-purist-1edit': 'kit4',
  'v8-kit1-playmat-pm9': 'pm9',
};

const resolveRulesetPreset = (kitId?: string): RulesetConfig => {
  if (!kitId) return DEFAULT_RULESET;
  const resolvedId = Object.hasOwn(KIT_ALIAS_TO_PRESET_ID, kitId)
    ? KIT_ALIAS_TO_PRESET_ID[kitId]!
    : kitId;
  const preset = RULESET_PRESETS.find((r) => r.id === resolvedId);
  return preset ? applyLockedRulesetAxes(preset) : DEFAULT_RULESET;
};

export type ResolvedSearchRuleset = {
  readonly basePreset: RulesetConfig;
  readonly ruleset: RulesetConfig;
  readonly invalidTokens: readonly string[];
  readonly policyValidation: OnlineRulesetValidation;
  readonly coherenceValidation: RulesetCoherenceResult;
};

export const collectResolvedViolations = (
  resolved: Pick<ResolvedSearchRuleset, 'ruleset' | 'policyValidation' | 'coherenceValidation'>,
): readonly OnlinePolicyViolation[] => {
  const coherence: OnlinePolicyViolation[] = resolved.coherenceValidation.ok
    ? []
    : resolved.coherenceValidation.violations.map((violation) => {
        switch (violation.code) {
          case 'MULTIPLE_SANCTUARY_SLOTS':
            return {
              key: 'sanctuaryMode',
              label: 'Ruleset Coherence',
              value: `${resolved.ruleset.devianceMode}/${resolved.ruleset.knowHowMode}/${resolved.ruleset.luckMode}`,
              reason: violation.message,
            };
          case 'CREATIVITY_REQUIRES_OPEN_MARKET':
            return {
              key: 'creativityMode',
              label: 'Ruleset Coherence',
              value: `${resolved.ruleset.marketMode}/${resolved.ruleset.creativityMode}`,
              reason: violation.message,
            };
          case 'MARKET_AND_CROSSROADS_CONFLICT':
            return {
              key: 'marketMode',
              label: 'Ruleset Coherence',
              value: `${resolved.ruleset.marketMode}/${resolved.ruleset.goalSwapMode}`,
              reason: violation.message,
            };
          default: {
            const exhaustive: never = violation.code;
            return exhaustive;
          }
        }
      });
  const policy = resolved.policyValidation.ok ? [] : resolved.policyValidation.violations;
  return [...coherence, ...policy];
};

export type RulesetSearchSlice = Pick<PlaySearch, 'kit' | 'rx' | CompactAxisShortKey>;

export const resolveRulesetFromSearch = (
  search: RulesetSearchSlice,
  policy: OnlineRulesetPolicy = ONLINE_RULESET_POLICY,
): ResolvedSearchRuleset => {
  const basePreset = resolveRulesetPreset(search.kit);
  const decoded = decodeRulesetUrlDiff({ axisParams: search, extraParam: search.rx }, basePreset);
  const hasPatch = Object.keys(decoded.patch).length > 0;
  const merged = hasPatch
    ? createRuleset({
        ...basePreset,
        ...decoded.patch,
        id: basePreset.id,
        name: basePreset.name,
        description: basePreset.description,
        targetPointsByPlayerCount: basePreset.targetPointsByPlayerCount,
      })
    : basePreset;
  const ruleset = applyLockedRulesetAxes(merged);
  const policyValidation = validateOnlineRuleset(ruleset, policy, DEFAULT_RULESET);
  const coherenceValidation = validateRulesetCoherence(ruleset);

  return {
    basePreset,
    ruleset,
    invalidTokens: decoded.invalidTokens,
    policyValidation,
    coherenceValidation,
  };
};

const parseSeatsParam = (raw?: string): readonly PlayerControl[] | null => {
  if (!raw) return null;
  const parts = raw
    .split(',')
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
  if (parts.length < 2 || parts.length > 6) return null;
  const controls: PlayerControl[] = [];
  for (const part of parts) {
    const parsed = v.safeParse(playerControlSchema, part);
    if (!parsed.success) return null;
    controls.push(parsed.output);
  }
  return controls;
};

export const defaultNameForSeat = (idx: number, control: PlayerControl): string => {
  if (control === 'human') {
    return idx === 0 ? 'You' : `Player ${idx + 1}`;
  }
  const baseName =
    DEFAULT_AI_NAMES[(idx - 1 + DEFAULT_AI_NAMES.length) % DEFAULT_AI_NAMES.length] ?? `AI ${idx}`;
  return `${baseName} · ${AI_TIER_SHORT_LABELS[control]}`;
};

export const buildPlayersForOpponentMode = (
  count: number,
  mode: OpponentMode,
): readonly PlayerConfig[] => {
  const control = OPPONENT_MODE_META[mode].control;
  return Array.from({ length: count }, (_, idx) => {
    const seatControl: PlayerControl = idx === 0 ? 'human' : control;
    return {
      name: defaultNameForSeat(idx, seatControl),
      control: seatControl,
      color: CANONICAL_SEAT_COLORS[idx % CANONICAL_SEAT_COLORS.length]!,
    };
  });
};

const MAX_PLAYER_NAME_LENGTH = 32;

const safeDecodeNameSegment = (segment: string): string => {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
};

export const parseNamesParam = (raw?: string): readonly (string | null)[] => {
  if (!raw) return [];
  return raw
    .split(',')
    .slice(0, 6)
    .map((part) => {
      const cleaned = safeDecodeNameSegment(part).trim().slice(0, MAX_PLAYER_NAME_LENGTH);
      return cleaned.length > 0 ? cleaned : null;
    });
};

export const encodeNamesParam = (players: readonly PlayerConfig[]): string | undefined => {
  const slots = players.slice(0, 6).map((p, idx) => {
    const cleaned = p.name.trim().slice(0, MAX_PLAYER_NAME_LENGTH);
    if (!cleaned || cleaned === defaultNameForSeat(idx, p.control)) return '';
    return encodeURIComponent(cleaned);
  });
  let end = slots.length;
  while (end > 0 && slots[end - 1] === '') {
    end -= 1;
  }
  if (end === 0) return undefined;
  return slots.slice(0, end).join(',');
};

export const buildPlayersFromSearch = (search: PlaySearch): readonly PlayerConfig[] => {
  const parsedSeats = parseSeatsParam(search.seats);
  const parsedNames = parseNamesParam(search.names);
  const count = search.players ?? parsedSeats?.length ?? 3;

  if (parsedSeats && parsedSeats.length === count) {
    return parsedSeats.map((control, idx) => ({
      name: parsedNames[idx] ?? defaultNameForSeat(idx, control),
      control,
      color: CANONICAL_SEAT_COLORS[idx % CANONICAL_SEAT_COLORS.length]!,
    }));
  }

  const aiTier: AiDifficulty = search.ai ?? 'az-casual';
  return Array.from({ length: count }, (_, idx) => {
    const control: PlayerControl = idx === 0 ? 'human' : aiTier;
    return {
      name: parsedNames[idx] ?? defaultNameForSeat(idx, control),
      control,
      color: CANONICAL_SEAT_COLORS[idx % CANONICAL_SEAT_COLORS.length]!,
    };
  });
};

export const inferUniformAiTier = (players: readonly PlayerConfig[]): AiDifficulty | undefined => {
  const aiSeats = players.filter(
    (p): p is PlayerConfig & { control: AiDifficulty } => p.control !== 'human',
  );
  if (aiSeats.length === 0) return undefined;
  const first = aiSeats[0]!.control;
  return aiSeats.every((p) => p.control === first) ? first : undefined;
};

export const serializePlaySearch = (params: {
  readonly seed?: string;
  readonly ruleset: RulesetConfig;
  readonly basePreset?: RulesetConfig;
  readonly players: readonly PlayerConfig[];
  readonly targetPoints: number;
  readonly speed?: AiSpeed;
  readonly goals?: boolean;
}): PlaySearchInput => {
  const basePreset = params.basePreset ?? resolveRulesetPreset(params.ruleset.id);
  const uniformAi = inferUniformAiTier(params.players);
  const isStandardHumanPlusUniformAi =
    uniformAi !== undefined &&
    params.players[0]?.control === 'human' &&
    params.players.slice(1).every((p) => p.control === uniformAi);
  const defaultTarget = getDefaultTargetPoints(params.players.length, params.ruleset);

  const encoded = encodeRulesetUrlDiff(params.ruleset, basePreset);
  const axisFields: Partial<Record<CompactAxisShortKey, string | undefined>> = {};
  for (const shortKey of COMPACT_AXIS_SHORT_KEYS) {
    axisFields[shortKey] = encoded.axisParams[shortKey];
  }

  const kitValue =
    basePreset.id !== DEFAULT_RULESET.id
      ? Object.hasOwn(PRESET_ID_TO_KIT_ALIAS, basePreset.id)
        ? PRESET_ID_TO_KIT_ALIAS[basePreset.id]
        : basePreset.id
      : undefined;

  return {
    seed: params.seed,
    kit: kitValue,
    ...axisFields,
    rx: encoded.extraParam,
    players:
      params.players.length !== 3 || !isStandardHumanPlusUniformAi
        ? params.players.length
        : undefined,
    ai: isStandardHumanPlusUniformAi && uniformAi !== 'az-casual' ? uniformAi : undefined,
    seats: isStandardHumanPlusUniformAi
      ? undefined
      : params.players.map((p) => p.control).join(','),
    names: encodeNamesParam(params.players),
    target: params.targetPoints !== defaultTarget ? params.targetPoints : undefined,
    speed: params.speed && params.speed !== 'normal' ? params.speed : undefined,
    goals: params.goals === false ? false : undefined,
  };
};

export const snapshotPlaySearch = (search: PlaySearch): PlaySearch => ({
  mode: search.mode,
  solo: search.solo,
  seed: search.seed,
  kit: search.kit,
  bd: search.bd,
  to: search.to,
  pu: search.pu,
  fh: search.fh,
  hz: search.hz,
  hm: search.hm,
  vr: search.vr,
  gs: search.gs,
  de: search.de,
  lk: search.lk,
  cm: search.cm,
  ss: search.ss,
  sm: search.sm,
  kh: search.kh,
  ms: search.ms,
  tp: search.tp,
  mk: search.mk,
  sh: search.sh,
  gr: search.gr,
  cr: search.cr,
  fa: search.fa,
  ch: search.ch,
  ll: search.ll,
  rx: search.rx,
  players: search.players,
  ai: search.ai,
  seats: search.seats,
  names: search.names,
  target: search.target,
  speed: search.speed,
  goals: search.goals,
});

export const getPlayConfigKey = (params: {
  readonly seed: string;
  readonly ruleset: RulesetConfig;
  readonly players: readonly PlayerConfig[];
  readonly targetPoints: number;
}): string => {
  const diff = encodeRulesetUrlDiff(params.ruleset, DEFAULT_RULESET);
  const diffEntries = COMPACT_AXIS_SHORT_KEYS.flatMap((k) =>
    diff.axisParams[k] !== undefined ? [[k, diff.axisParams[k]]] : [],
  );
  return JSON.stringify([
    params.seed,
    params.ruleset.id,
    diffEntries,
    diff.extraParam ?? '',
    params.targetPoints,
    params.players.map((p) => p.control),
    encodeNamesParam(params.players) ?? '',
  ]);
};

export const toEdgeIdx = (n: number): EdgeIdx => {
  const mod = ((n % 6) + 6) % 6;
  switch (mod) {
    case 0:
      return 0;
    case 1:
      return 1;
    case 2:
      return 2;
    case 3:
      return 3;
    case 4:
      return 4;
    default:
      return 5;
  }
};

export const parseAiSpeed = (value: string, fallback: AiSpeed = 'normal'): AiSpeed => {
  const res = v.safeParse(aiSpeedSchema, value);
  return res.success ? res.output : fallback;
};

export const parseAiDifficulty = (
  value: string,
  fallback: AiDifficulty = 'az-casual',
): AiDifficulty => {
  const res = v.safeParse(aiTierSchema, value);
  return res.success ? res.output : fallback;
};

export const parsePlayerControl = (
  value: string,
  fallback: PlayerControl = 'az-casual',
): PlayerControl => {
  const res = v.safeParse(playerControlSchema, value);
  return res.success ? res.output : fallback;
};
