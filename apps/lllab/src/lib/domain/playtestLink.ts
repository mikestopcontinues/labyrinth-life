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
      return 'ricochet-all';
    case 'ricochet-walls-stop-void':
      return 'ricochet-walls-stop-void';
  }
  return val satisfies never;
}

function mapSanctuaryMode(val: ConfigAxes['sanctuary_mode']): string {
  switch (val) {
    case 'none':
      return 'none';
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
      return ['position-only', 5];
    case 'pos3':
      return ['position-only', 3];
    case 'hijack3':
      return ['hijack', 3];
  }
  return val satisfies never;
}

/**
 * Builds a deep link into `apps/playtest` (`/play`) preloaded with the active ruleset axes
 * and optional 3P target points so Mike can immediately playtest any candidate from LLLab.
 */
export function buildPlaytestHref(
  axes: ConfigAxes,
  activeTargets?: readonly [number, number, number, number, number] | null,
  origin?: string,
): string {
  const envUrl: unknown = import.meta.env.VITE_PLAYTEST_URL;
  const base =
    origin ??
    (typeof envUrl === 'string' && envUrl.length > 0 ? envUrl : undefined) ??
    DEFAULT_PLAYTEST_ORIGIN;
  const rules: string[] = [];

  if (axes.board === 'pm18') {
    rules.push('infinitePlaymat:true', 'playmatRimMode:full18-loops');
  } else if (axes.board === 'pm9') {
    rules.push('infinitePlaymat:true', 'playmatRimMode:half9-loops');
  } else {
    rules.push('infinitePlaymat:false');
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

  rules.push(
    `voidBehavior:${axes.void_rule === 'optional-swap' ? 'optional-swap' : 'auto-replace'}`,
  );
  if (axes.goal_swap) rules.push(`goalSwapMode:${axes.goal_swap}`);
  if (axes.fresh_hex) rules.push(`freshHexMode:${axes.fresh_hex}`);
  rules.push(`hazardMoveMode:${mapHazardMove(axes.hazard_move)}`);
  rules.push(`luckMode:${axes.luck}`);

  if (axes.sanctuary_slot === 'deviance') {
    rules.push('devianceMode:sanctuary');
    rules.push(
      `knowHowMode:${axes.know_how_override === 'remove-only' ? 'remove-only' : 'remove-and-draw'}`,
    );
    rules.push(`sanctuaryMode:${mapSanctuaryMode(axes.sanctuary_mode)}`);
  } else if (axes.sanctuary_slot === 'know-how') {
    rules.push('devianceMode:canonical', 'knowHowMode:sanctuary');
    rules.push(`sanctuaryMode:${mapSanctuaryMode(axes.sanctuary_mode)}`);
  } else if (axes.sanctuary_slot === 'luck') {
    rules.push('devianceMode:canonical', 'luckMode:sanctuary');
    rules.push(
      `knowHowMode:${axes.know_how_override === 'remove-and-draw' ? 'remove-and-draw' : 'remove-only'}`,
    );
    rules.push(`sanctuaryMode:${mapSanctuaryMode(axes.sanctuary_mode)}`);
  } else {
    rules.push('devianceMode:canonical');
    rules.push(
      `knowHowMode:${axes.know_how_override === 'remove-and-draw' ? 'remove-and-draw' : 'remove-only'}`,
    );
  }

  const [cmdMode, cmdSteps] = mapCommand(axes.command);
  rules.push(`commandMode:${cmdMode}`, `commandSteps:${String(cmdSteps)}`);

  if (axes.deck_exhaustion === 'no-reshuffle-sd') {
    rules.push('deckExhaustionMode:no-reshuffle-sudden-death');
  } else if (axes.deck_exhaustion === 'reshuffle') {
    rules.push('deckExhaustionMode:reshuffle-then-sudden-death');
  }

  if (axes.market_mode && axes.market_mode !== 'blind-deck') {
    rules.push(`marketMode:${axes.market_mode}`);
  }
  if (axes.chapters_mode && axes.chapters_mode !== 'off') {
    rules.push(`chaptersMode:${axes.chapters_mode}`);
  }
  if (axes.side_hustle_mode && axes.side_hustle_mode !== 'off') {
    rules.push(`sideHustleMode:${axes.side_hustle_mode}`);
  }
  if (axes.greed_reinvention === 'on') {
    rules.push('greedReinvention:true');
  }
  if (axes.last_lap_finale === 'on') {
    rules.push('lastLapFinale:true');
  }
  if (axes.mid_stride_play === 'on') {
    rules.push('midStridePlay:true');
  }
  if (axes.creativity_mode === 'board-or-market') {
    rules.push('creativityMode:board-or-market');
  }
  if (axes.faith_mode === 'table-goal-fallback') {
    rules.push('faithMode:table-goal-fallback');
  }
  if (axes.two_player_mode && axes.two_player_mode !== 'standard') {
    rules.push(`twoPlayerMode:${axes.two_player_mode}`);
  }

  const params = new URLSearchParams();
  params.set('rules', rules.join(','));
  if (activeTargets && activeTargets[1] >= 3 && activeTargets[1] <= 100) {
    params.set('target', String(activeTargets[1]));
  }
  return `${base.replace(/\/$/, '')}/play?${params.toString()}`;
}
