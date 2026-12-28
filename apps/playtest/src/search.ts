import { CANONICAL_SEAT_COLORS } from '@lablife/contract';
import {
  CANONICAL_ONLINE_RULESET,
  createRuleset,
  decodeRulesetOverridesParam,
  encodeRulesetOverridesParam,
  getDefaultTargetPoints,
  INFINITE_PLAYMAT_RADIUS,
  ONLINE_RULESET_POLICY,
  RULESET_PRESETS,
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

export const AI_TIERS = [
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

export const PLAYER_CONTROLS = ['human', ...AI_TIERS] as const satisfies readonly PlayerControl[];

export const AI_SPEEDS = ['paused', 'slow', 'normal', 'fast'] as const;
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

const optionalTrimmedString = (maxLength: number) =>
  v.fallback(
    v.optional(v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(maxLength))),
    undefined,
  );

export const playSearchSchema = v.object({
  seed: optionalTrimmedString(128),
  kit: optionalTrimmedString(64),
  rules: optionalTrimmedString(1024),
  playmat: optionalBool,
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

export const DEFAULT_RULESET: RulesetConfig = CANONICAL_ONLINE_RULESET;

export const AI_TIER_SHORT_LABELS: Readonly<Record<AiDifficulty, string>> = {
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

export const resolveRulesetPreset = (kitId?: string): RulesetConfig => {
  if (!kitId) return DEFAULT_RULESET;
  return RULESET_PRESETS.find((r) => r.id === kitId) ?? DEFAULT_RULESET;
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

export const resolveRulesetFromSearch = (
  search: Pick<PlaySearch, 'kit' | 'rules' | 'playmat'>,
  policy: OnlineRulesetPolicy = ONLINE_RULESET_POLICY,
): ResolvedSearchRuleset => {
  const basePreset = resolveRulesetPreset(search.kit);
  let effectiveBase = basePreset;

  if (search.playmat !== undefined && search.playmat !== basePreset.infinitePlaymat) {
    effectiveBase = createRuleset({
      ...basePreset,
      infinitePlaymat: search.playmat,
      playmatRimMode: search.playmat ? (basePreset.playmatRimMode ?? 'half9-loops') : undefined,
      boardRadiusLimit: search.playmat ? INFINITE_PLAYMAT_RADIUS : null,
      placementOverflowMode: 'replace-to-discard',
    });
  }

  const decoded = decodeRulesetOverridesParam(search.rules, effectiveBase);
  const policyValidation = validateOnlineRuleset(decoded.ruleset, policy, DEFAULT_RULESET);
  const coherenceValidation = validateRulesetCoherence(decoded.ruleset);

  return {
    basePreset,
    ruleset: decoded.ruleset,
    invalidTokens: decoded.invalidTokens,
    policyValidation,
    coherenceValidation,
  };
};

export const parseSeatsParam = (raw?: string): readonly PlayerControl[] | null => {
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

  const onlyPlaymatDiffers =
    basePreset.id === DEFAULT_RULESET.id &&
    !basePreset.infinitePlaymat &&
    params.ruleset.infinitePlaymat &&
    params.ruleset.playmatRimMode === 'half9-loops' &&
    params.ruleset.boardRadiusLimit === INFINITE_PLAYMAT_RADIUS &&
    encodeRulesetOverridesParam(
      params.ruleset,
      createRuleset({
        ...basePreset,
        infinitePlaymat: true,
        playmatRimMode: 'half9-loops',
        boardRadiusLimit: INFINITE_PLAYMAT_RADIUS,
        placementOverflowMode: 'replace-to-discard',
      }),
    ) === undefined;

  const encodedRules = onlyPlaymatDiffers
    ? undefined
    : encodeRulesetOverridesParam(params.ruleset, basePreset);

  return {
    seed: params.seed,
    kit: basePreset.id !== DEFAULT_RULESET.id ? basePreset.id : undefined,
    playmat: onlyPlaymatDiffers ? true : undefined,
    rules: encodedRules,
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

export const getPlayConfigKey = (params: {
  readonly seed: string;
  readonly ruleset: RulesetConfig;
  readonly players: readonly PlayerConfig[];
  readonly targetPoints: number;
}): string =>
  JSON.stringify([
    params.seed,
    params.ruleset.id,
    encodeRulesetOverridesParam(params.ruleset, DEFAULT_RULESET) ?? 'canonical',
    params.targetPoints,
    params.players.map((p) => p.control),
    encodeNamesParam(params.players) ?? '',
  ]);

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
