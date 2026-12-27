import type { ConfigAxes } from './schemas';

const DEFAULT_PLAYTEST_ORIGIN = 'http://localhost:4173';

function mapTurnOrder(val: ConfigAxes['turn_order']): string {
  switch (val) {
    case 'choice':
      return 'choice-per-turn';
    case 'move-first':
      return 'move-then-play';
    case 'play-then-move':
      return 'play-then-move';
  }
  return val satisfies never;
}

function mapHazardMove(val: ConfigAxes['hazard_move']): string {
  switch (val) {
    case 'stop':
      return 'stop-on-hazard';
    case 'ricochet':
      return 'ricochet';
    case 'ricochet-walls-stop-void':
      return 'ricochet-walls-stop-void';
  }
  return val satisfies never;
}

function mapLuckMode(val: ConfigAxes['luck']): string {
  switch (val) {
    case 'replace-hand':
      return 'discard-and-draw';
    case 'draw2-keep3':
      return 'draw2-keep3';
    case 'draw3-keep3':
      return 'draw3-keep3';
    case 'top-deck-power':
      return 'top-deck-power';
    case 'sanctuary':
      return 'sanctuary';
  }
  return val satisfies never;
}

function mapSanctuaryMode(val: ConfigAxes['sanctuary_mode']): string {
  switch (val) {
    case 'none':
      return 'perimeter-only';
    case 'perim-only':
      return 'perimeter-only';
    case 'self-only':
      return 'self-only';
    case 'self-and-perim':
      return 'self-and-perimeter';
    case 'perim-inhab':
      return 'perimeter-and-inhabitants';
    case 'self-or-perim':
      return 'self-or-perimeter';
  }
  return val satisfies never;
}

function mapCommand(val: ConfigAxes['command']): readonly [mode: string, steps: number] {
  switch (val) {
    case 'canon5':
      return ['canonical', 5];
    case 'canon3':
      return ['canonical', 3];
    case 'pos5':
      return ['positional-only', 5];
    case 'pos3':
      return ['positional-only', 3];
    case 'hijack3':
      return ['hijack-score', 3];
  }
  return val satisfies never;
}

function mapMarketMode(val: ConfigAxes['market_mode']): string {
  switch (val) {
    case 'open-2':
      return 'open2';
    case 'open-3':
      return 'open3';
    default:
      return 'blind-deck';
  }
}

/**
 * Builds a deep link into `apps/playtest` (`/play`) preloaded with validated `rulesetCatalog`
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
  const rules: string[] = [];

  if (axes.board === 'pm18') {
    rules.push('infinitePlaymat:true', 'boardRadiusLimit:3', 'playmatRimMode:full18-loops');
  } else if (axes.board === 'pm9') {
    rules.push('infinitePlaymat:true', 'boardRadiusLimit:3', 'playmatRimMode:half9-loops');
  } else {
    rules.push('infinitePlaymat:false', 'boardRadiusLimit:null');
  }

  rules.push(`turnOrderMode:${mapTurnOrder(axes.turn_order)}`);
  rules.push(`optionalPower:${axes.power_use === 'optional' ? 'true' : 'false'}`);

  if (axes.hazards === 'physical-only') {
    rules.push('mismatchPoints:0', 'deadEndPenalty:-1', 'voidPoints:-1');
  } else if (axes.hazards === 'canonical') {
    rules.push('mismatchPoints:-1', 'deadEndPenalty:-1', 'voidPoints:0');
  } else if (axes.hazards === 'mismatch-only') {
    rules.push('mismatchPoints:-1', 'deadEndPenalty:0', 'voidPoints:0');
  } else {
    rules.push('mismatchPoints:-1', 'deadEndPenalty:-1', 'voidPoints:-1');
  }

  const effMarket = mapMarketMode(axes.market_mode);
  const rawGoalSwap =
    axes.void_rule === 'optional-swap' ? axes.goal_swap || 'blind-top' : 'blind-top';
  const effGoalSwap =
    effMarket !== 'blind-deck' && rawGoalSwap === 'crossroads3' ? 'draw2-pick1' : rawGoalSwap;
  rules.push(
    `voidBehavior:${axes.void_rule === 'optional-swap' ? 'optional-swap' : 'replace-goal'}`,
  );
  rules.push(`goalSwapMode:${effGoalSwap}`);
  rules.push(`freshHexMode:${axes.fresh_hex || 'off'}`);
  rules.push(`hazardMoveMode:${mapHazardMove(axes.hazard_move)}`);

  const nonSanctuaryLuck = axes.luck === 'sanctuary' ? 'draw3-keep3' : mapLuckMode(axes.luck);
  if (axes.sanctuary_slot === 'deviance') {
    rules.push(`luckMode:${nonSanctuaryLuck}`);
    rules.push('devianceMode:sanctuary');
    rules.push(
      `knowHowMode:${axes.know_how_override === 'remove-only' ? 'remove-only' : 'remove-and-draw'}`,
    );
    rules.push(`sanctuaryMode:${mapSanctuaryMode(axes.sanctuary_mode)}`);
  } else if (axes.sanctuary_slot === 'know-how') {
    rules.push(`luckMode:${nonSanctuaryLuck}`);
    rules.push('devianceMode:swap-cards', 'knowHowMode:sanctuary');
    rules.push(`sanctuaryMode:${mapSanctuaryMode(axes.sanctuary_mode)}`);
  } else if (axes.sanctuary_slot === 'luck') {
    rules.push('luckMode:sanctuary', 'devianceMode:swap-cards');
    rules.push(
      `knowHowMode:${axes.know_how_override === 'remove-and-draw' ? 'remove-and-draw' : 'remove-only'}`,
    );
    rules.push(`sanctuaryMode:${mapSanctuaryMode(axes.sanctuary_mode)}`);
  } else {
    rules.push(`luckMode:${nonSanctuaryLuck}`);
    rules.push('devianceMode:swap-cards');
    rules.push(
      `knowHowMode:${axes.know_how_override === 'remove-and-draw' ? 'remove-and-draw' : 'remove-only'}`,
    );
  }

  const [cmdMode, cmdSteps] = mapCommand(axes.command);
  rules.push(`commandMode:${cmdMode}`, `commandSteps:${String(cmdSteps)}`);

  if (axes.deck_exhaustion === 'no-reshuffle-sd' || axes.deck_exhaustion === 'sudden-death-only') {
    rules.push('deckExhaustionMode:sudden-death-only');
  } else if (axes.deck_exhaustion === 'no-reshuffle-draw') {
    rules.push('deckExhaustionMode:no-reshuffle-draw');
  } else {
    rules.push('deckExhaustionMode:reshuffle-then-sudden-death');
  }

  rules.push(`marketMode:${effMarket}`);
  rules.push(`chaptersMode:${axes.chapters_mode || 'off'}`);
  rules.push(`sideHustleMode:${axes.side_hustle_mode || 'off'}`);
  rules.push(`greedReinvention:${axes.greed_reinvention === 'on' ? 'true' : 'false'}`);
  rules.push(`lastLapFinale:${axes.last_lap_finale === 'on' ? 'true' : 'false'}`);
  rules.push(`midStridePlay:${axes.mid_stride_play === 'on' ? 'true' : 'false'}`);
  rules.push(
    `creativityMode:${axes.creativity_mode === 'board-or-market' && axes.market_mode && axes.market_mode !== 'blind-deck' ? 'board-or-market' : 'board-only'}`,
  );
  rules.push(
    `faithMode:${axes.faith_mode === 'table-goal-fallback' ? 'table-goal-fallback' : 'own-goal-only'}`,
  );
  const twoPlayerMode = axes.two_player_mode || 'standard';
  rules.push(`twoPlayerMode:${twoPlayerMode}`);

  const params = new URLSearchParams();
  params.set('rules', rules.join(','));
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
