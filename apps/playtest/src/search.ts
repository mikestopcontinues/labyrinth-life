import {
  CANONICAL_RULESET,
  getDefaultTargetPoints,
  PLAYER_COLORS,
  RULESET_PRESETS,
  type AiDifficulty,
  type EdgeIdx,
  type PlayerConfig,
  type PlayerControl,
  type PlaymatRimMode,
  type RulesetConfig,
} from '@labyrinth-life/engine';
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

const aiTierSchema = v.picklist(AI_TIERS);
const playerControlSchema = v.picklist(PLAYER_CONTROLS);
const aiSpeedSchema = v.picklist(AI_SPEEDS);

const deckExhaustionSchema = v.picklist([
  'reshuffle-then-sudden-death',
  'reshuffle-discard',
  'no-reshuffle-draw',
  'sudden-death-only',
  'armageddon-only',
  'sudden-death-or-armageddon',
]);

const connectivitySchema = v.picklist(['touched-only', 'all-cards', 'single-component']);
const powerChainSchema = v.picklist(['no-repeat-source', 'no-repeat-power', 'max-depth']);
const overflowSchema = v.picklist(['replace-to-discard', 'stack']);
const playmatRimSchema = v.picklist(['full18-loops', 'half9-loops', 'six-loops', 'no-loops']);

const optionalIntInRange = (min: number, max: number) =>
  v.fallback(
    v.optional(
      v.pipe(
        v.union([v.string(), v.number()]),
        v.transform((raw) => (typeof raw === 'number' ? raw : Number(raw))),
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

export const playtestSearchSchema = v.object({
  seed: optionalTrimmedString(128),
  kit: optionalTrimmedString(64),
  players: optionalIntInRange(2, 6),
  ai: v.fallback(v.optional(aiTierSchema), undefined),
  seats: optionalTrimmedString(256),
  target: optionalIntInRange(3, 100),
  speed: v.fallback(v.optional(aiSpeedSchema), undefined),
  goals: optionalBool,
});

export type PlaytestSearchInput = v.InferInput<typeof playtestSearchSchema>;
export type PlaytestSearch = v.InferOutput<typeof playtestSearchSchema>;

export const labSearchSchema = v.object({
  games: optionalIntInRange(2, 100),
  players: optionalIntInRange(2, 6),
  ai: v.fallback(v.optional(aiTierSchema), undefined),
  a: optionalTrimmedString(64),
  b: optionalTrimmedString(64),
});

export type LabSearchInput = v.InferInput<typeof labSearchSchema>;
export type LabSearch = v.InferOutput<typeof labSearchSchema>;

export const DEFAULT_RULESET: RulesetConfig = RULESET_PRESETS[0] ?? CANONICAL_RULESET;

export const AI_TIER_SHORT_LABELS: Readonly<Record<AiDifficulty, string>> = {
  easy: 'Easy',
  medium: 'Med',
  hard: 'Hard',
  'az-novice': 'AZ Novice',
  'az-casual': 'AZ Casual',
  'az-club': 'AZ Club',
  'az-expert': 'AZ Expert',
  'az-master': 'AZ Master',
  'az-oracle': 'AZ Oracle',
};

const DEFAULT_AI_NAMES = ['Aria', 'Milo', 'Nova', 'Soren', 'Kira'] as const;

export const resolveRulesetPreset = (kitId?: string): RulesetConfig => {
  if (!kitId) return DEFAULT_RULESET;
  return RULESET_PRESETS.find((r) => r.id === kitId) ?? DEFAULT_RULESET;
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

const defaultNameForSeat = (idx: number, control: PlayerControl): string => {
  if (control === 'human') {
    return idx === 0 ? 'You' : `Player ${idx + 1}`;
  }
  const baseName =
    DEFAULT_AI_NAMES[(idx - 1 + DEFAULT_AI_NAMES.length) % DEFAULT_AI_NAMES.length] ?? `AI ${idx}`;
  return `${baseName} (${AI_TIER_SHORT_LABELS[control]})`;
};

export const buildPlayersFromSearch = (search: PlaytestSearch): readonly PlayerConfig[] => {
  const parsedSeats = parseSeatsParam(search.seats);
  const count = search.players ?? parsedSeats?.length ?? 3;

  if (parsedSeats && parsedSeats.length === count) {
    return parsedSeats.map((control, idx) => ({
      name: defaultNameForSeat(idx, control),
      control,
      color: PLAYER_COLORS[idx % PLAYER_COLORS.length]!,
    }));
  }

  if (search.ai) {
    const aiTier = search.ai;
    return Array.from({ length: count }, (_, idx) => {
      const control: PlayerControl = idx === 0 ? 'human' : aiTier;
      return {
        name: defaultNameForSeat(idx, control),
        control,
        color: PLAYER_COLORS[idx % PLAYER_COLORS.length]!,
      };
    });
  }

  const defaultControls: readonly PlayerControl[] = [
    'human',
    'medium',
    'hard',
    'medium',
    'hard',
    'medium',
  ];
  return Array.from({ length: count }, (_, idx) => {
    const control = defaultControls[idx] ?? 'medium';
    return {
      name: defaultNameForSeat(idx, control),
      control,
      color: PLAYER_COLORS[idx % PLAYER_COLORS.length]!,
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

export const serializePlaytestSearch = (params: {
  readonly seed: string;
  readonly ruleset: RulesetConfig;
  readonly players: readonly PlayerConfig[];
  readonly targetPoints: number;
  readonly speed: AiSpeed;
  readonly goals: boolean;
}): PlaytestSearchInput => {
  const uniformAi = inferUniformAiTier(params.players);
  const isStandardHumanPlusUniformAi =
    uniformAi !== undefined &&
    params.players[0]?.control === 'human' &&
    params.players.slice(1).every((p) => p.control === uniformAi);
  const defaultTarget = getDefaultTargetPoints(params.players.length, params.ruleset);

  return {
    seed: params.seed,
    kit: params.ruleset.id,
    players: params.players.length,
    ai: isStandardHumanPlusUniformAi ? uniformAi : undefined,
    seats: isStandardHumanPlusUniformAi
      ? undefined
      : params.players.map((p) => p.control).join(','),
    target: params.targetPoints !== defaultTarget ? params.targetPoints : undefined,
    speed: params.speed !== 'normal' ? params.speed : undefined,
    goals: params.goals ? undefined : false,
  };
};

export const getPlaytestConfigKey = (params: {
  readonly seed: string;
  readonly kit: string;
  readonly players: readonly PlayerConfig[];
  readonly targetPoints: number;
}): string =>
  [
    params.seed,
    params.kit,
    String(params.targetPoints),
    params.players.map((p) => p.control).join(','),
  ].join('|');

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
  fallback: AiDifficulty = 'medium',
): AiDifficulty => {
  const res = v.safeParse(aiTierSchema, value);
  return res.success ? res.output : fallback;
};

export const parsePlayerControl = (
  value: string,
  fallback: PlayerControl = 'medium',
): PlayerControl => {
  const res = v.safeParse(playerControlSchema, value);
  return res.success ? res.output : fallback;
};

export const parseDeckExhaustionMode = (
  value: string,
  fallback: RulesetConfig['deckExhaustionMode'],
): RulesetConfig['deckExhaustionMode'] => {
  const res = v.safeParse(deckExhaustionSchema, value);
  return res.success ? res.output : fallback;
};

export const parseConnectivityMode = (
  value: string,
  fallback: RulesetConfig['connectivityMode'],
): RulesetConfig['connectivityMode'] => {
  const res = v.safeParse(connectivitySchema, value);
  return res.success ? res.output : fallback;
};

export const parsePowerChainMode = (
  value: string,
  fallback: RulesetConfig['powerChainMode'],
): RulesetConfig['powerChainMode'] => {
  const res = v.safeParse(powerChainSchema, value);
  return res.success ? res.output : fallback;
};

export const parseOverflowMode = (
  value: string,
  fallback: RulesetConfig['placementOverflowMode'],
): RulesetConfig['placementOverflowMode'] => {
  const res = v.safeParse(overflowSchema, value);
  return res.success ? res.output : fallback;
};

export const parsePlaymatRimMode = (value: string, fallback: PlaymatRimMode): PlaymatRimMode => {
  const res = v.safeParse(playmatRimSchema, value);
  return res.success ? res.output : fallback;
};
