import {
  encodeCompactRulesetParams,
  resolveAxisOptionOrDefault,
  resolveCoupledRulesetAxes,
  type AxisId,
} from '@lablife/contract';
import { ownLookup } from './narrow';
import type { ConfigAxes } from './schemas';
import type { SoloDatasetKey } from './soloSchemas';

const DEFAULT_PLAYTEST_ORIGIN = 'http://localhost:4173';

const WAVE1_SOLO_PRESETS_BY_CONFIG_ID: Readonly<Record<string, string>> = {
  'shadow-hunt-e174b6cf154cd1c3': 'shadow-hunt-clean',
  'usurpers-wake-b9c6fe4962a0e7fa': 'usurpers-wake-clean',
  'the-other-you-0a7e937b617cd12a': 'the-other-you-cross-twin',
  'patron-tour-2387fa4a1f9bff0b': 'patron-tour-dual-lens',
};

const WAVE1_SOLO_PRESETS_BY_ARCHETYPE: Readonly<Record<string, string>> = {
  'shadow-hunt': 'shadow-hunt-clean',
  ShadowHunt: 'shadow-hunt-clean',
  'usurpers-wake': 'usurpers-wake-clean',
  UsurpersWake: 'usurpers-wake-clean',
  'the-other-you': 'the-other-you-cross-twin',
  TheOtherYou: 'the-other-you-cross-twin',
  'patron-tour': 'patron-tour-dual-lens',
  PatronTour: 'patron-tour-dual-lens',
};

const PLAYABLE_SOLO_PRESETS: Readonly<Record<string, string>> = {
  'shadow-hunt': 'shadow-hunt',
  ShadowHunt: 'shadow-hunt',
  'usurpers-wake': 'usurpers-wake',
  UsurpersWake: 'usurpers-wake',
  'the-other-you': 'the-other-you',
  TheOtherYou: 'the-other-you',
  'patron-tour': 'patron-tour',
  PatronTour: 'patron-tour',
};

function resolvePlaytestBase(origin?: string): string {
  const envUrl: unknown =
    typeof import.meta !== 'undefined' && import.meta.env
      ? import.meta.env.VITE_PLAYTEST_URL
      : undefined;
  const base =
    origin ??
    (typeof envUrl === 'string' && envUrl.length > 0 ? envUrl : undefined) ??
    DEFAULT_PLAYTEST_ORIGIN;
  return base.replace(/\/$/, '');
}

export interface SoloPlaytestHrefOptions {
  readonly configId?: string;
  readonly dataset?: SoloDatasetKey;
  readonly origin?: string;
}

/**
 * Builds a 1-click deep link into `apps/playtest` (`/play?mode=solo&solo=<presetId>`).
 * Resolves exact Wave 1 Cross-Mode Solo Bayes winner `configId`s first, falls back to Wave 1
 * presets when browsing the `bayes` dataset, and otherwise uses the 4 `v7` solo presets.
 * Returns `null` for non-playable/legacy historical modes.
 */
export function buildSoloPlaytestHref(
  archetype: string,
  originOrOptions?: string | SoloPlaytestHrefOptions,
): string | null {
  const opts: SoloPlaytestHrefOptions =
    typeof originOrOptions === 'string' ? { origin: originOrOptions } : (originOrOptions ?? {});
  const wave1ByConfig = opts.configId
    ? ownLookup(WAVE1_SOLO_PRESETS_BY_CONFIG_ID, opts.configId)
    : undefined;
  const presetId =
    wave1ByConfig ??
    (opts.dataset === 'bayes'
      ? ownLookup(WAVE1_SOLO_PRESETS_BY_ARCHETYPE, archetype)
      : undefined) ??
    ownLookup(PLAYABLE_SOLO_PRESETS, archetype);
  if (!presetId) return null;
  const params = new URLSearchParams({ mode: 'solo', solo: presetId });
  return `${resolvePlaytestBase(opts.origin)}/play?${params.toString()}`;
}

/**
 * Builds a compact deep link into `apps/playtest` (`/play`) using `@lablife/contract`'s
 * 2-char axis query codec (eliding `kit1` defaults) so Mike can immediately playtest any
 * candidate from LLLab.
 */
export function buildPlaytestHref(
  axes: ConfigAxes,
  activeTargets?: readonly number[] | null,
  origin?: string,
): string {
  const baseClean = resolvePlaytestBase(origin);

  const coupled = resolveCoupledRulesetAxes(axes);
  const twoPlayerMode = resolveAxisOptionOrDefault('two_player_mode', axes.two_player_mode);

  const overrides: Partial<Record<AxisId, string>> = {
    board: axes.board,
    'turn-order': axes.turn_order,
    'power-use': resolveAxisOptionOrDefault('power_use', axes.power_use),
    hazards: axes.hazards,
    'void-rule': axes.void_rule,
    'goal-swap': coupled.goal_swap,
    'fresh-hex': resolveAxisOptionOrDefault('fresh_hex', axes.fresh_hex),
    'hazard-move': axes.hazard_move,
    'sanctuary-slot': coupled.sanctuary_slot,
    command: axes.command,
    'deck-exhaustion': resolveAxisOptionOrDefault('deck_exhaustion', axes.deck_exhaustion),
    market: coupled.market_mode,
    chapters: resolveAxisOptionOrDefault('chapters_mode', axes.chapters_mode),
    'side-hustle': resolveAxisOptionOrDefault('side_hustle_mode', axes.side_hustle_mode),
    'greed-reinvention': resolveAxisOptionOrDefault('greed_reinvention', axes.greed_reinvention),
    'last-lap': resolveAxisOptionOrDefault('last_lap_finale', axes.last_lap_finale),
    'mid-stride': resolveAxisOptionOrDefault('mid_stride_play', axes.mid_stride_play),
    creativity: coupled.creativity_mode,
    faith: resolveAxisOptionOrDefault('faith_mode', axes.faith_mode),
    'two-player-mode': twoPlayerMode,
  };

  if (coupled.sanctuary_slot !== 'luck') {
    overrides.luck = coupled.luck;
  }
  if (coupled.know_how_override !== '') {
    overrides['know-how-override'] = coupled.know_how_override;
  }
  if (coupled.sanctuary_slot !== 'none') {
    overrides['sanctuary-mode'] = coupled.sanctuary_mode;
  }

  const isTwin2p = twoPlayerMode !== 'standard';
  const targetSlot = isTwin2p ? activeTargets?.[0] : activeTargets?.[1];
  const validTarget =
    targetSlot !== undefined && targetSlot >= 3 && targetSlot <= 100 ? targetSlot : undefined;

  const params = encodeCompactRulesetParams(
    {
      kit: 'kit1',
      overrides,
      ...(validTarget !== undefined ? { target: validTarget } : {}),
    },
    { defaultKit: 'kit1', omitDefaultKit: true },
  );

  if (isTwin2p) {
    params.set('players', '2');
  }

  const query = params.toString();
  return query.length > 0 ? `${baseClean}/play?${query}` : `${baseClean}/play`;
}
