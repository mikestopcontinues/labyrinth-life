import {
  AXIS_OPTION_WIRE_PATCHES,
  resolveAxisOptionOrDefault,
  resolveCoupledRulesetAxes,
  type SweepAxisKey,
} from '@lablife/contract';
import type { ConfigAxes } from './schemas';

const DEFAULT_PLAYTEST_ORIGIN = 'http://localhost:4173';

function applyAxisPatch(rules: Map<string, string>, axis: SweepAxisKey, value: string): void {
  const axisPatches = AXIS_OPTION_WIRE_PATCHES[axis];
  const patch = Object.hasOwn(axisPatches, value) ? axisPatches[value] : undefined;
  if (!patch) return;
  for (const [wireKey, wireVal] of Object.entries(patch)) {
    rules.set(wireKey, wireVal === null ? 'null' : String(wireVal));
  }
}

/**
 * Builds a deep link into `apps/playtest` (`/play`) preloaded with Rust-derived `rulesetCatalog`
 * override tokens and target points so Mike can immediately playtest any candidate from LLLab.
 */
export function buildPlaytestHref(
  axes: ConfigAxes,
  activeTargets?: readonly [number, number, number, number, number] | null,
  origin?: string,
): string {
  const envUrl: unknown =
    typeof import.meta !== 'undefined' && import.meta.env
      ? import.meta.env.VITE_PLAYTEST_URL
      : undefined;
  const base =
    origin ??
    (typeof envUrl === 'string' && envUrl.length > 0 ? envUrl : undefined) ??
    DEFAULT_PLAYTEST_ORIGIN;

  const rules = new Map<string, string>();
  const coupled = resolveCoupledRulesetAxes(axes);
  const twoPlayerMode = resolveAxisOptionOrDefault('two_player_mode', axes.two_player_mode);

  applyAxisPatch(rules, 'board', axes.board);
  applyAxisPatch(rules, 'turn_order', axes.turn_order);
  applyAxisPatch(rules, 'power_use', resolveAxisOptionOrDefault('power_use', axes.power_use));
  applyAxisPatch(rules, 'hazards', axes.hazards);
  applyAxisPatch(rules, 'void_rule', axes.void_rule);
  applyAxisPatch(rules, 'goal_swap', coupled.goal_swap);
  applyAxisPatch(rules, 'fresh_hex', resolveAxisOptionOrDefault('fresh_hex', axes.fresh_hex));
  applyAxisPatch(rules, 'hazard_move', axes.hazard_move);

  // Coupled Sanctuary × Luck × Know-How coherence via canonical @lablife/contract resolver
  applyAxisPatch(rules, 'sanctuary_slot', coupled.sanctuary_slot);
  if (coupled.sanctuary_slot !== 'luck') {
    applyAxisPatch(rules, 'luck', coupled.luck);
  }
  if (coupled.know_how_override !== '') {
    applyAxisPatch(rules, 'know_how_override', coupled.know_how_override);
  }
  if (coupled.sanctuary_slot !== 'none') {
    applyAxisPatch(rules, 'sanctuary_mode', coupled.sanctuary_mode);
  }

  applyAxisPatch(rules, 'command', axes.command);
  applyAxisPatch(
    rules,
    'deck_exhaustion',
    resolveAxisOptionOrDefault('deck_exhaustion', axes.deck_exhaustion),
  );
  applyAxisPatch(rules, 'market_mode', coupled.market_mode);
  applyAxisPatch(
    rules,
    'chapters_mode',
    resolveAxisOptionOrDefault('chapters_mode', axes.chapters_mode),
  );
  applyAxisPatch(
    rules,
    'side_hustle_mode',
    resolveAxisOptionOrDefault('side_hustle_mode', axes.side_hustle_mode),
  );
  applyAxisPatch(
    rules,
    'greed_reinvention',
    resolveAxisOptionOrDefault('greed_reinvention', axes.greed_reinvention),
  );
  applyAxisPatch(
    rules,
    'last_lap_finale',
    resolveAxisOptionOrDefault('last_lap_finale', axes.last_lap_finale),
  );
  applyAxisPatch(
    rules,
    'mid_stride_play',
    resolveAxisOptionOrDefault('mid_stride_play', axes.mid_stride_play),
  );
  applyAxisPatch(rules, 'creativity_mode', coupled.creativity_mode);
  applyAxisPatch(rules, 'faith_mode', resolveAxisOptionOrDefault('faith_mode', axes.faith_mode));
  applyAxisPatch(rules, 'two_player_mode', twoPlayerMode);

  const params = new URLSearchParams();
  params.set('rules', Array.from(rules.entries(), ([key, val]) => `${key}:${val}`).join(','));
  const isTwin2p = twoPlayerMode !== 'standard';
  if (isTwin2p) {
    params.set('players', '2');
  }
  const targetSlot = isTwin2p ? activeTargets?.[0] : activeTargets?.[1];
  if (targetSlot !== undefined && targetSlot >= 3 && targetSlot <= 100) {
    params.set('target', String(targetSlot));
  }
  return `${base.replace(/\/$/, '')}/play?${params.toString()}`;
}
