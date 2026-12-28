import {
  normalizeAxisOption,
  SWEEP_AXIS_OPTION_VALUES,
  type SweepAxisKey,
} from '@lablife/contract';
import type { ConfigAxes } from './schemas';

type SweepVal<K extends SweepAxisKey> = (typeof SWEEP_AXIS_OPTION_VALUES)[K][number];

function resolveSweepVal<K extends SweepAxisKey>(
  key: K,
  raw: string | undefined,
  fallback: SweepVal<K>,
): SweepVal<K> {
  const normalized = raw ? normalizeAxisOption(key, raw) : undefined;
  if (!normalized) return fallback;
  const allowed: readonly SweepVal<K>[] = SWEEP_AXIS_OPTION_VALUES[key];
  return allowed.find((val) => val === normalized) ?? fallback;
}

export function effectiveKnowHow(
  slot: string,
  khOv?: string,
): '' | 'remove-only' | 'remove-and-draw' {
  if (slot === 'know-how') return '';
  if (slot === 'deviance') return khOv === 'remove-only' ? 'remove-only' : 'remove-and-draw';
  return khOv === 'remove-and-draw' ? 'remove-and-draw' : 'remove-only';
}

export function effectiveDeckExhaustion(deck?: string): 'reshuffle' | 'no-reshuffle-sd' {
  return deck === 'no-reshuffle-sd' ? 'no-reshuffle-sd' : 'reshuffle';
}

export function effectiveMoveSteps(_ms?: string): '5' {
  return '5';
}

export const effectivePowerUse = (pu?: string): SweepVal<'power_use'> =>
  resolveSweepVal('power_use', pu, 'mandatory');

export const effectiveFreshHex = (fh?: string): SweepVal<'fresh_hex'> =>
  resolveSweepVal('fresh_hex', fh, 'off');

export function effectiveGoalSwap(voidRule: string, gs?: string): SweepVal<'goal_swap'> {
  return voidRule !== 'optional-swap' ? 'blind-top' : resolveSweepVal('goal_swap', gs, 'blind-top');
}

export const effectiveMarketMode = (m?: string): SweepVal<'market_mode'> =>
  resolveSweepVal('market_mode', m, 'blind-deck');

export const effectiveChaptersMode = (c?: string): SweepVal<'chapters_mode'> =>
  resolveSweepVal('chapters_mode', c, 'off');

export const effectiveSideHustleMode = (s?: string): SweepVal<'side_hustle_mode'> =>
  resolveSweepVal('side_hustle_mode', s, 'off');

export const effectiveGreedReinvention = (g?: string): SweepVal<'greed_reinvention'> =>
  resolveSweepVal('greed_reinvention', g, 'off');

export const effectiveLastLapFinale = (l?: string): SweepVal<'last_lap_finale'> =>
  resolveSweepVal('last_lap_finale', l, 'off');

export const effectiveMidStridePlay = (m?: string): SweepVal<'mid_stride_play'> =>
  resolveSweepVal('mid_stride_play', m, 'off');

export function effectiveCreativityMode(
  marketMode: string,
  c?: string,
): SweepVal<'creativity_mode'> {
  return effectiveMarketMode(marketMode) !== 'blind-deck' && c === 'board-or-market'
    ? 'board-or-market'
    : 'board-only';
}

export const effectiveFaithMode = (f?: string): SweepVal<'faith_mode'> =>
  resolveSweepVal('faith_mode', f, 'own-goal-only');

export const effectiveTwoPlayerMode = (tp?: string): SweepVal<'two_player_mode'> =>
  resolveSweepVal('two_player_mode', tp, 'standard');

export interface CanonicalPriorityAxes extends ConfigAxes {
  readonly know_how_override: '' | 'remove-only' | 'remove-and-draw';
  readonly deck_exhaustion: 'reshuffle' | 'no-reshuffle-sd';
  readonly move_steps: '5';
  readonly power_use: SweepVal<'power_use'>;
  readonly fresh_hex: SweepVal<'fresh_hex'>;
  readonly goal_swap: SweepVal<'goal_swap'>;
  readonly market_mode: SweepVal<'market_mode'>;
  readonly chapters_mode: SweepVal<'chapters_mode'>;
  readonly side_hustle_mode: SweepVal<'side_hustle_mode'>;
  readonly greed_reinvention: SweepVal<'greed_reinvention'>;
  readonly last_lap_finale: SweepVal<'last_lap_finale'>;
  readonly mid_stride_play: SweepVal<'mid_stride_play'>;
  readonly creativity_mode: SweepVal<'creativity_mode'>;
  readonly faith_mode: SweepVal<'faith_mode'>;
  readonly two_player_mode: SweepVal<'two_player_mode'>;
}

/**
 * Normalizes a `ConfigAxes` object into a plain JSON-safe object (zero `undefined` fields)
 * containing every canonical axis expected by Rust `RulesetAxes` & `priority-requests.json`.
 */
export function canonicalizeAxesForPriorityQueue(axes: ConfigAxes): CanonicalPriorityAxes {
  const effMkt = effectiveMarketMode(axes.market_mode);
  const rawGs = effectiveGoalSwap(axes.void_rule, axes.goal_swap);
  const effGs = effMkt !== 'blind-deck' && rawGs === 'crossroads3' ? 'draw2-pick1' : rawGs;
  const effSlot = axes.sanctuary_slot;
  const effLuck =
    effSlot === 'luck' ? 'sanctuary' : axes.luck === 'sanctuary' ? 'draw2-keep3' : axes.luck;
  const effSm = effSlot === 'none' ? 'none' : axes.sanctuary_mode;
  return {
    board: axes.board,
    turn_order: axes.turn_order,
    hazards: axes.hazards,
    void_rule: axes.void_rule,
    hazard_move: axes.hazard_move,
    luck: effLuck,
    sanctuary_slot: effSlot,
    sanctuary_mode: effSm,
    command: axes.command,
    rules_weight: axes.rules_weight,
    know_how_override: effectiveKnowHow(effSlot, axes.know_how_override),
    deck_exhaustion: effectiveDeckExhaustion(axes.deck_exhaustion),
    move_steps: effectiveMoveSteps(axes.move_steps),
    power_use: effectivePowerUse(axes.power_use),
    fresh_hex: effectiveFreshHex(axes.fresh_hex),
    goal_swap: effGs,
    market_mode: effMkt,
    chapters_mode: effectiveChaptersMode(axes.chapters_mode),
    side_hustle_mode: effectiveSideHustleMode(axes.side_hustle_mode),
    greed_reinvention: effectiveGreedReinvention(axes.greed_reinvention),
    last_lap_finale: effectiveLastLapFinale(axes.last_lap_finale),
    mid_stride_play: effectiveMidStridePlay(axes.mid_stride_play),
    creativity_mode: effectiveCreativityMode(effMkt, axes.creativity_mode),
    faith_mode: effectiveFaithMode(axes.faith_mode),
    two_player_mode: effectiveTwoPlayerMode(axes.two_player_mode),
  };
}

/**
 * Canonical 26-segment deduplication key matching Rust's `lablife_lab::surrogate::semantic_cell_key`.
 */
export function semanticPriorityCellKey(axes: ConfigAxes, players: number, target: number): string {
  const c = canonicalizeAxesForPriorityQueue(axes);
  return [
    c.board,
    c.turn_order,
    c.hazards,
    c.void_rule,
    c.hazard_move,
    c.luck,
    c.sanctuary_slot,
    c.sanctuary_mode,
    c.command,
    c.know_how_override,
    c.deck_exhaustion,
    c.move_steps,
    c.power_use,
    c.fresh_hex,
    c.goal_swap,
    c.market_mode,
    c.chapters_mode,
    c.side_hustle_mode,
    c.greed_reinvention,
    c.last_lap_finale,
    c.mid_stride_play,
    c.creativity_mode,
    c.faith_mode,
    c.two_player_mode,
    String(players),
    String(target),
  ].join('|');
}
