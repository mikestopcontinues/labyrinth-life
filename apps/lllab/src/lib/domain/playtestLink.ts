import {
  encodeCompactRulesetParams,
  resolveAxisOptionOrDefault,
  resolveCoupledDefenseAxes,
  type AxisId,
} from '@lablife/contract';
import { ownLookup } from './narrow';
import type { ConfigAxes } from './schemas';
import { isSoloBayesDataset, type SoloDatasetKey } from './soloSchemas';

const DEFAULT_PLAYTEST_ORIGIN = 'http://localhost:4173';

type SoloPresetVariant = 'v7' | 'wave1';

interface SoloPresetRef {
  readonly presetId: string;
  readonly variant: SoloPresetVariant;
}

/**
 * Canonical mapping of all 8 compiled Playtest solo preset `configId`s (4 `v7` + 4 `wave1`).
 * Checked BEFORE any dataset/archetype fallback because `solo-bayes*.sqlite` includes `v7`
 * anchor configs verbatim. Pinned against Rust/engine sources in `playtestLink.test.ts`.
 */
export const SOLO_PRESETS_BY_CONFIG_ID: Readonly<Record<string, SoloPresetRef>> = {
  'shadow-hunt-f5af78d6e2ae5c7b': { presetId: 'shadow-hunt', variant: 'v7' },
  'usurpers-wake-c776b361aa183094': { presetId: 'usurpers-wake', variant: 'v7' },
  'the-other-you-c288091ce52b1ad0': { presetId: 'the-other-you', variant: 'v7' },
  'patron-tour-7d01d4510851ac77': { presetId: 'patron-tour', variant: 'v7' },
  'shadow-hunt-f8cd55a158d18e8e': { presetId: 'shadow-hunt-clean', variant: 'wave1' },
  'usurpers-wake-5f592673edd14b9a': { presetId: 'usurpers-wake-clean', variant: 'wave1' },
  'the-other-you-e0eb804cc036cdf1': { presetId: 'the-other-you-cross-twin', variant: 'wave1' },
  'patron-tour-9ac81a18ce80104a': { presetId: 'patron-tour-dual-lens', variant: 'wave1' },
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

const V7_SOLO_PRESETS_BY_ARCHETYPE: Readonly<Record<string, string>> = {
  'shadow-hunt': 'shadow-hunt',
  ShadowHunt: 'shadow-hunt',
  'usurpers-wake': 'usurpers-wake',
  UsurpersWake: 'usurpers-wake',
  'the-other-you': 'the-other-you',
  TheOtherYou: 'the-other-you',
  'patron-tour': 'patron-tour',
  PatronTour: 'patron-tour',
};

export interface SoloPlaytestHrefOptions {
  readonly configId?: string;
  readonly dataset?: SoloDatasetKey;
  readonly origin?: string;
}

export interface SoloPlaytestTarget {
  readonly href: string;
  readonly presetId: string;
  readonly variant: SoloPresetVariant;
  readonly exactMatch: boolean;
}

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

/**
 * Resolves the target Playtest solo preset link and whether it is an exact compiled preset match
 * or the closest fallback preset for that mode. All 8 canonical `configId`s (`4 v7 + 4 wave1`)
 * take strict precedence over dataset/archetype fallbacks.
 */
export function resolveSoloPlaytestTarget(
  archetype: string,
  options?: SoloPlaytestHrefOptions,
): SoloPlaytestTarget | null {
  const exact = options?.configId
    ? ownLookup(SOLO_PRESETS_BY_CONFIG_ID, options.configId)
    : undefined;
  let presetId: string | undefined;
  let variant: SoloPresetVariant;
  let exactMatch: boolean;

  if (exact) {
    presetId = exact.presetId;
    variant = exact.variant;
    exactMatch = true;
  } else if (isSoloBayesDataset(options?.dataset)) {
    presetId = ownLookup(WAVE1_SOLO_PRESETS_BY_ARCHETYPE, archetype);
    variant = 'wave1';
    exactMatch = false;
  } else {
    presetId = ownLookup(V7_SOLO_PRESETS_BY_ARCHETYPE, archetype);
    variant = 'v7';
    exactMatch = false;
  }

  if (!presetId) return null;
  const params = new URLSearchParams({ mode: 'solo', solo: presetId });
  return {
    href: `${resolvePlaytestBase(options?.origin)}/play?${params.toString()}`,
    presetId,
    variant,
    exactMatch,
  };
}

/**
 * Builds a 1-click deep link into `apps/playtest` (`/play?mode=solo&solo=<presetId>`).
 * Returns `null` for non-playable/legacy historical modes.
 */
export function buildSoloPlaytestHref(
  archetype: string,
  options?: SoloPlaytestHrefOptions,
): string | null {
  return resolveSoloPlaytestTarget(archetype, options)?.href ?? null;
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
  const defense = resolveCoupledDefenseAxes({
    sanctuary_slot: axes.sanctuary_slot,
    sanctuary_mode: axes.sanctuary_mode,
    luck: axes.luck,
    philosophy_mode: axes.philosophy_mode || undefined,
  });

  const overrides: Partial<Record<AxisId, string>> = {
    board: axes.board,
    'hazard-move': axes.hazard_move,
    'fresh-hex': resolveAxisOptionOrDefault('fresh_hex', axes.fresh_hex || undefined),
    'goal-swap': resolveAxisOptionOrDefault('goal_swap', axes.goal_swap || undefined),
    'sanctuary-slot': defense.sanctuary_slot,
    command: axes.command,
    stealth: resolveAxisOptionOrDefault('stealth_mode', axes.stealth_mode || undefined),
    charm: resolveAxisOptionOrDefault('charm_mode', axes.charm_mode || undefined),
    chapters: resolveAxisOptionOrDefault('chapters_mode', axes.chapters_mode || undefined),
    'side-hustle': resolveAxisOptionOrDefault(
      'side_hustle_mode',
      axes.side_hustle_mode || undefined,
    ),
    'greed-reinvention': resolveAxisOptionOrDefault(
      'greed_reinvention',
      axes.greed_reinvention || undefined,
    ),
  };

  if (defense.sanctuary_slot !== 'none') {
    overrides['sanctuary-mode'] = defense.sanctuary_mode;
  }
  if (defense.sanctuary_slot !== 'luck') {
    overrides.luck = defense.luck;
  }
  if (defense.sanctuary_slot !== 'philosophy') {
    overrides.philosophy = defense.philosophy_mode;
  }

  const targetSlot = activeTargets?.[1];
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

  const query = params.toString();
  return query.length > 0 ? `${baseClean}/play?${query}` : `${baseClean}/play`;
}
