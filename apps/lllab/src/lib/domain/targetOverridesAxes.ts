import type { ConfigAxes } from './schemas';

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

export function effectivePowerUse(pu?: string): 'mandatory' | 'optional' {
  return pu === 'optional' ? 'optional' : 'mandatory';
}

export function effectiveFreshHex(fh?: string): 'off' | 'once-per-turn' | 'exclude-turn-start' {
  if (fh === 'once-per-turn') return 'once-per-turn';
  if (fh === 'exclude-turn-start') return 'exclude-turn-start';
  return 'off';
}

export function effectiveGoalSwap(
  voidRule: string,
  gs?: string,
): 'blind-top' | 'draw2-pick1' | 'crossroads3' {
  if (voidRule !== 'optional-swap') return 'blind-top';
  if (gs === 'draw2-pick1') return 'draw2-pick1';
  if (gs === 'crossroads3') return 'crossroads3';
  return 'blind-top';
}

export function effectiveMarketMode(m?: string): 'blind-deck' | 'open-2' | 'open-3' {
  if (m === 'open-2') return 'open-2';
  if (m === 'open-3') return 'open-3';
  return 'blind-deck';
}

export function effectiveChaptersMode(
  c?: string,
): 'off' | 'midlife-50' | 'late-twist-66' | 'three-act-33-66' {
  if (c === 'midlife-50' || c === 'late-twist-66' || c === 'three-act-33-66') return c;
  return 'off';
}

export function effectiveSideHustleMode(
  s?: string,
): 'off' | 'luck-only' | 'know-how-only' | 'greed-only' {
  if (s === 'luck-only' || s === 'know-how-only' || s === 'greed-only') return s;
  return 'off';
}

export function effectiveGreedReinvention(g?: string): 'off' | 'on' {
  return g === 'on' ? 'on' : 'off';
}

export function effectiveLastLapFinale(l?: string): 'off' | 'on' {
  return l === 'on' ? 'on' : 'off';
}

export function effectiveMidStridePlay(m?: string): 'off' | 'on' {
  return m === 'on' ? 'on' : 'off';
}

export function effectiveCreativityMode(
  marketMode: string,
  c?: string,
): 'board-only' | 'board-or-market' {
  return marketMode !== 'blind-deck' && c === 'board-or-market' ? 'board-or-market' : 'board-only';
}

export function effectiveFaithMode(f?: string): 'own-goal-only' | 'table-goal-fallback' {
  return f === 'table-goal-fallback' ? 'table-goal-fallback' : 'own-goal-only';
}

export function effectiveTwoPlayerMode(
  tp?: string,
): 'standard' | 'twin-explorers-min' | 'twin-explorers-sum' {
  if (tp === 'twin-explorers-min' || tp === 'twin-explorers-sum') return tp;
  return 'standard';
}

/**
 * Normalizes a `ConfigAxes` object into a plain JSON-safe object (zero `undefined` fields)
 * containing every canonical axis expected by Rust `RulesetAxes` & `priority-requests.json`.
 */
export function canonicalizeAxesForPriorityQueue(axes: ConfigAxes): ConfigAxes {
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
    c.know_how_override ?? '',
    c.deck_exhaustion ?? 'reshuffle',
    c.move_steps ?? '5',
    c.power_use ?? 'mandatory',
    c.fresh_hex ?? 'off',
    c.goal_swap ?? 'blind-top',
    c.market_mode ?? 'blind-deck',
    c.chapters_mode ?? 'off',
    c.side_hustle_mode ?? 'off',
    c.greed_reinvention ?? 'off',
    c.last_lap_finale ?? 'off',
    c.mid_stride_play ?? 'off',
    c.creativity_mode ?? 'board-only',
    c.faith_mode ?? 'own-goal-only',
    c.two_player_mode ?? 'standard',
    String(players),
    String(target),
  ].join('|');
}
