import { RULESET_SCHEMA_VERSION } from '@lablife/contract';
import {
  CANONICAL_ONLINE_RULESET,
  diffRulesetFromBase,
  getActingPlayerIndex,
  getDefaultTargetPoints,
  ONLINE_RULESET_POLICY,
  POWER_NAMES,
  serializeCanonicalReplay,
  TILE_TYPES,
  type CardDef,
  type GameAction,
  type GameState,
  type OnlinePolicyViolation,
  type PlayerConfig,
  type RulesetConfig,
} from '@lablife/engine';
import * as v from 'valibot';
import { getLogicalPlayerCount, type HistoryEntry } from '../playHelpers';
import {
  buildPlayersFromSearch,
  collectResolvedViolations,
  getPlayConfigKey,
  resolveRulesetFromSearch,
  type AiSpeed,
  type PlaySearch,
} from '../search';
import { isAlphaZeroDifficulty } from '../worker/protocol';

export const rollRandomSeed = (): string => `game-${Math.floor(100_000 + Math.random() * 900_000)}`;

const deckResponseSchema = v.object({
  cards: v.pipe(
    v.array(
      v.object({
        id: v.number(),
        roleId: v.optional(v.string()),
        roleName: v.string(),
        rolePrintName: v.optional(v.string()),
        powers: v.tuple([v.picklist(POWER_NAMES), v.picklist(POWER_NAMES)]),
        tiles: v.tuple([
          v.picklist(TILE_TYPES),
          v.picklist(TILE_TYPES),
          v.picklist(TILE_TYPES),
          v.picklist(TILE_TYPES),
          v.picklist(TILE_TYPES),
          v.picklist(TILE_TYPES),
        ]),
        roleSpin: v.picklist([0, 1]),
      }),
    ),
    v.length(120),
  ),
});

export const fetchOrStoreDeck = async (
  seedValue: string,
  signal?: AbortSignal,
): Promise<readonly CardDef[] | undefined> => {
  try {
    const res = await fetch(`/api/decks/${encodeURIComponent(seedValue)}`, { signal });
    if (!res.ok) return undefined;
    const raw: unknown = await res.json();
    const parsed = v.safeParse(deckResponseSchema, raw);
    return parsed.success ? parsed.output.cards : undefined;
  } catch {
    return undefined;
  }
};

export interface ResolvedPlaySessionConfig {
  readonly seed: string;
  readonly basePreset: RulesetConfig;
  readonly ruleset: RulesetConfig;
  readonly safeEngineRuleset: RulesetConfig;
  readonly policyViolations: readonly OnlinePolicyViolation[];
  readonly players: readonly PlayerConfig[];
  readonly targetPoints: number;
  readonly speed: AiSpeed;
  readonly goals: boolean;
  readonly configKey: string;
}

export const resolvePlaySessionConfig = (
  search: PlaySearch,
  seed: string,
): ResolvedPlaySessionConfig => {
  const resolved = resolveRulesetFromSearch(search, ONLINE_RULESET_POLICY);
  const players = buildPlayersFromSearch(search);
  const targetPoints = search.target ?? getDefaultTargetPoints(players.length, resolved.ruleset);
  const speed: AiSpeed = search.speed ?? 'normal';
  const goals = search.goals ?? true;
  const policyViolations = collectResolvedViolations(resolved);

  return {
    seed,
    basePreset: resolved.basePreset,
    ruleset: resolved.ruleset,
    safeEngineRuleset: resolved.coherenceValidation.ok
      ? resolved.ruleset
      : CANONICAL_ONLINE_RULESET,
    policyViolations,
    players,
    targetPoints,
    speed,
    goals,
    configKey: getPlayConfigKey({
      seed,
      ruleset: resolved.ruleset,
      players,
      targetPoints,
    }),
  };
};

export const formatActiveRulesSummary = (
  ruleset: RulesetConfig,
  basePreset: RulesetConfig,
): string => {
  const diffsFromCanonical = diffRulesetFromBase(ruleset, CANONICAL_ONLINE_RULESET);
  if (diffsFromCanonical.length === 0) return 'Canonical rules';
  const diffsFromBase = diffRulesetFromBase(ruleset, basePreset);
  if (diffsFromBase.length === 0) return basePreset.name;
  return `${basePreset.name} · ${diffsFromCanonical.length} custom`;
};

export const hasAlphaZeroSeat = (players: readonly PlayerConfig[]): boolean =>
  players.some((p) => p.control !== 'human' && isAlphaZeroDifficulty(p.control));

export const findHumanUndoIndex = (history: readonly HistoryEntry[]): number => {
  let idx = history.length - 1;
  while (idx > 0) {
    const snap = history[idx]!.state;
    const actorIdx = getActingPlayerIndex(snap);
    if (actorIdx >= 0 && snap.players[actorIdx]?.control === 'human') {
      break;
    }
    idx -= 1;
  }
  return idx;
};

export type SaveReplayOutcome =
  | { readonly ok: true; readonly savedId: string | null }
  | { readonly ok: false; readonly error: string };

export const saveOrDownloadReplay = async (params: {
  readonly state: GameState;
  readonly seed: string;
  readonly recordedActions: readonly GameAction[];
}): Promise<SaveReplayOutcome> => {
  const wirePayload = {
    rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
    seed: params.seed,
    playerCount: getLogicalPlayerCount(params.state),
    targetPoints: params.state.targetPoints,
    ruleset: params.state.ruleset,
    actions: params.recordedActions,
  };

  let canonicalJson: string;
  try {
    canonicalJson = serializeCanonicalReplay(wirePayload);
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }

  try {
    const res = await fetch('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: canonicalJson,
    });
    if (res.ok) {
      const body: unknown = await res.json();
      if (body && typeof body === 'object' && 'id' in body && typeof body.id === 'string') {
        return { ok: true, savedId: body.id };
      }
    }
  } catch {
    // Fall back to direct JSON download when running offline
  }

  const prettyJson = `${JSON.stringify(JSON.parse(canonicalJson) as unknown, null, 2)}\n`;
  const blob = new Blob([prettyJson], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `lablife-replay-${params.seed}.json`;
  a.click();
  URL.revokeObjectURL(url);
  return { ok: true, savedId: null };
};
