import { CANONICAL_RULESET_SPEC, type RulesetSpec } from '@lablife/contract';
import {
  diffRulesetFromBase,
  getActingPlayerIndex,
  getDefaultTargetPoints,
  POWER_NAMES,
  TILE_TYPES,
  type CardDef,
  type GameState,
  type PlayerConfig,
} from '@lablife/engine';
import * as v from 'valibot';
import type { HistoryEntry } from '../playHelpers';
import {
  buildPlayersFromSearch,
  getPlayConfigKey,
  resolvePresetById,
  resolveRulesetFromSearch,
  type AiSpeed,
  type PlaySearch,
} from '../search';
import { isAlphaZeroDifficulty } from '../worker/protocol';

export type PlayInteractionMode =
  | { readonly kind: 'config-loading' }
  | { readonly kind: 'replay'; readonly replayIndex: number }
  | { readonly kind: 'game-over' }
  | { readonly kind: 'live-ai' }
  | { readonly kind: 'live-human' };

export const derivePlayInteractionMode = (input: {
  readonly configLoading: boolean;
  readonly replayIndex: number | null;
  readonly state: GameState;
}): PlayInteractionMode => {
  if (input.configLoading) {
    return { kind: 'config-loading' };
  }
  if (input.replayIndex !== null) {
    return { kind: 'replay', replayIndex: input.replayIndex };
  }
  if (input.state.phase.kind === 'game-over') {
    return { kind: 'game-over' };
  }
  const actorIdx = getActingPlayerIndex(input.state);
  const actor = actorIdx >= 0 ? input.state.players[actorIdx] : null;
  if (actor?.control === 'human') {
    return { kind: 'live-human' };
  }
  return { kind: 'live-ai' };
};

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
  readonly basePresetId: string;
  readonly ruleset: RulesetSpec;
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
  const resolved = resolveRulesetFromSearch(search);
  const preset = resolvePresetById(resolved.basePresetId);
  const players = buildPlayersFromSearch(search);
  const targetPoints =
    search.target ?? getDefaultTargetPoints(players.length, preset.targetPointsByPlayerCount);
  const speed: AiSpeed = search.speed ?? 'normal';
  const goals = search.goals ?? true;

  return {
    seed,
    basePresetId: resolved.basePresetId,
    ruleset: resolved.ruleset,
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

export const formatActiveRulesSummary = (ruleset: RulesetSpec, basePresetId: string): string => {
  const preset = resolvePresetById(basePresetId);
  const diffsFromCanonical = diffRulesetFromBase(ruleset, CANONICAL_RULESET_SPEC);
  if (diffsFromCanonical.length === 0) return 'Canonical v13 rules';
  const diffsFromBase = diffRulesetFromBase(ruleset, preset.spec);
  if (diffsFromBase.length === 0) return preset.name;
  return `${preset.name} · ${diffsFromCanonical.length} custom`;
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
  readonly seed: string;
  readonly getReplayJson: () => string;
}): Promise<SaveReplayOutcome> => {
  let canonicalJson: string;
  try {
    canonicalJson = params.getReplayJson();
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
