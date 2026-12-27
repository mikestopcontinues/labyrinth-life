import {
  INFINITE_PLAYMAT_RADIUS,
  type CoordKey,
  type GameAction,
  type GameState,
  type RulesetConfig,
  type TunableRulesetKey,
} from '@lablife/engine';

export const MAX_HISTORY_STEPS = 160;

export type HistoryEntry = {
  readonly state: GameState;
  readonly actionCount: number;
};

export const appendHistoryEntry = (
  history: readonly HistoryEntry[],
  state: GameState,
  actionCount: number,
  maxSteps = MAX_HISTORY_STEPS,
): HistoryEntry[] => [...history.slice(-(maxSteps - 1)), { state, actionCount }];

export const appendHistorySequence = (
  history: readonly HistoryEntry[],
  entries: readonly HistoryEntry[],
  maxSteps = MAX_HISTORY_STEPS,
): HistoryEntry[] => [...history, ...entries].slice(-maxSteps);

/**
 * Reuses the initial immutable `cardsById` dictionary reference across WASM
 * `applyAction` round-trips so undo/replay snapshots never retain 160 separate
 * 120-card `CardDef` maps.
 */
export const reuseImmutableCardsById = (
  nextState: GameState,
  canonicalCardsById: GameState['cardsById'],
): GameState =>
  nextState.cardsById === canonicalCardsById
    ? nextState
    : { ...nextState, cardsById: canonicalCardsById };

export const sliceHistoryAndActions = (
  history: readonly HistoryEntry[],
  recordedActions: readonly GameAction[],
  targetIdx: number,
): {
  readonly nextHistory: HistoryEntry[];
  readonly nextActions: GameAction[];
  readonly targetState: GameState;
} | null => {
  const entry = history[targetIdx];
  if (!entry) return null;
  return {
    nextHistory: history.slice(0, targetIdx),
    nextActions: recordedActions.slice(0, entry.actionCount),
    targetState: entry.state,
  };
};

export const getLogicalPlayerCount = (
  state: Pick<GameState, 'isTwinExplorers' | 'players'>,
): number => (state.isTwinExplorers ? 2 : state.players.length);

/**
 * Returns the effective winning target score accounting for Overdrive (`lower-target-by-two`
 * once at least one deck reshuffle has occurred, clamped to >= 1).
 */
export const getEffectiveTargetPoints = (
  state: Pick<GameState, 'targetPoints' | 'ruleset' | 'reshuffles'>,
): number => {
  const overdriveActive =
    (state.ruleset.overdriveMode ?? 'none') !== 'none' && (state.reshuffles ?? 0) > 0;
  if (overdriveActive && state.ruleset.overdriveMode === 'lower-target-by-two') {
    return Math.max(1, state.targetPoints - 2);
  }
  return state.targetPoints;
};

export type TwinTeamSummary = {
  readonly teamIndex: 0 | 1;
  readonly label: string;
  readonly mode: 'min' | 'sum';
  readonly aggregateScore: number;
  readonly seatIds: readonly [number, number];
  readonly color: string;
};

/**
 * Computes aggregate team scores for 2P Twin Explorers (`twin-explorers-min` / `twin-explorers-sum`),
 * returning `null` for standard play.
 */
export const getTwinTeamSummaries = (
  state: Pick<GameState, 'isTwinExplorers' | 'players' | 'ruleset'>,
): readonly [TwinTeamSummary, TwinTeamSummary] | null => {
  if (!state.isTwinExplorers || state.players.length < 4) return null;
  const mode =
    state.ruleset.twoPlayerMode === 'twin-explorers-min'
      ? 'min'
      : state.ruleset.twoPlayerMode === 'twin-explorers-sum'
        ? 'sum'
        : null;
  if (!mode) return null;

  const build = (teamIndex: 0 | 1): TwinTeamSummary => {
    const a = state.players[teamIndex]!;
    const b = state.players[teamIndex + 2]!;
    const aggregateScore = mode === 'min' ? Math.min(a.score, b.score) : a.score + b.score;
    return {
      teamIndex,
      label: `Team ${teamIndex + 1}`,
      mode,
      aggregateScore,
      seatIds: [a.id, b.id],
      color: a.color,
    };
  };

  return [build(0), build(1)];
};

/**
 * Computes the legal Deviance target board keys.
 * Before a first card is selected, highlights every card appearing in any legal `power-deviance`
 * action; once `selectedKey1` is chosen, highlights ONLY keys forming a legal `(key1, key2)` pair.
 */
export const getDevianceTargetableKeys = (
  legalActions: readonly GameAction[],
  selectedKey1: CoordKey | null,
): Set<CoordKey> => {
  const keys = new Set<CoordKey>();
  for (const a of legalActions) {
    if (a.type !== 'power-deviance') continue;
    if (!selectedKey1) {
      keys.add(a.keyA);
      keys.add(a.keyB);
    } else if (a.keyA === selectedKey1) {
      keys.add(a.keyB);
    } else if (a.keyB === selectedKey1) {
      keys.add(a.keyA);
    }
  }
  return keys;
};

export const findLegalDevianceAction = (
  legalActions: readonly GameAction[],
  keyA: CoordKey,
  keyB: CoordKey,
): Extract<GameAction, { type: 'power-deviance' }> | undefined =>
  legalActions.find(
    (a): a is Extract<GameAction, { type: 'power-deviance' }> =>
      a.type === 'power-deviance' &&
      ((a.keyA === keyA && a.keyB === keyB) || (a.keyA === keyB && a.keyB === keyA)),
  );

/**
 * Builds a coherent `RulesetConfig` patch for Settings toggles so Sanctuary slots,
 * Open Market vs Crossroads3, and Creativity board-or-market auto-clear conflicts cleanly.
 */
export const resolveCoherentRulePatch = (
  curr: RulesetConfig,
  key: TunableRulesetKey,
  value: unknown,
): Partial<RulesetConfig> => {
  const patch: Record<string, unknown> = { [key]: value };

  if (key === 'infinitePlaymat') {
    const enabled = Boolean(value);
    if (enabled) {
      patch.infinitePlaymat = true;
      patch.playmatRimMode = curr.playmatRimMode ?? 'half9-loops';
      patch.boardRadiusLimit = curr.boardRadiusLimit ?? INFINITE_PLAYMAT_RADIUS;
      patch.placementOverflowMode = 'replace-to-discard';
    } else {
      patch.infinitePlaymat = false;
      patch.boardRadiusLimit =
        curr.boardRadiusLimit === INFINITE_PLAYMAT_RADIUS ? null : curr.boardRadiusLimit;
    }
    return patch;
  }

  // At most 1 Sanctuary slot across devianceMode / knowHowMode / luckMode
  if (key === 'devianceMode' && value === 'sanctuary') {
    if (curr.knowHowMode === 'sanctuary') patch.knowHowMode = 'remove-only';
    if (curr.luckMode === 'sanctuary') patch.luckMode = 'draw3-keep3';
  } else if (key === 'knowHowMode' && value === 'sanctuary') {
    if (curr.devianceMode === 'sanctuary') patch.devianceMode = 'swap-cards';
    if (curr.luckMode === 'sanctuary') patch.luckMode = 'draw3-keep3';
  } else if (key === 'luckMode' && value === 'sanctuary') {
    if (curr.devianceMode === 'sanctuary') patch.devianceMode = 'swap-cards';
    if (curr.knowHowMode === 'sanctuary') patch.knowHowMode = 'remove-only';
  }

  // Open Market <-> Crossroads3 & Creativity board-or-market invariants
  if (key === 'marketMode') {
    if (value === 'blind-deck') {
      if (curr.creativityMode === 'board-or-market') {
        patch.creativityMode = 'board-only';
      }
    } else if (curr.goalSwapMode === 'crossroads3') {
      patch.goalSwapMode = 'blind-top';
    }
  } else if (key === 'goalSwapMode' && value === 'crossroads3') {
    if ((curr.marketMode ?? 'blind-deck') !== 'blind-deck') {
      patch.marketMode = 'blind-deck';
    }
    if (curr.creativityMode === 'board-or-market') {
      patch.creativityMode = 'board-only';
    }
  } else if (key === 'creativityMode' && value === 'board-or-market') {
    if ((curr.marketMode ?? 'blind-deck') === 'blind-deck') {
      patch.marketMode = 'open2';
    }
    if (curr.goalSwapMode === 'crossroads3') {
      patch.goalSwapMode = 'blind-top';
    }
  }

  return patch;
};

const EDITABLE_SELECTOR = 'input, select, textarea, [contenteditable=""], [contenteditable="true"]';
const INTERACTIVE_SELECTOR = 'button, a, input, select, textarea, [role="button"]';

export const isEditableKeyTarget = (target: EventTarget | null): boolean =>
  typeof Element !== 'undefined' &&
  target instanceof Element &&
  Boolean(target.closest(EDITABLE_SELECTOR));

export const isInteractiveKeyTarget = (target: EventTarget | null): boolean =>
  typeof Element !== 'undefined' &&
  target instanceof Element &&
  Boolean(target.closest(INTERACTIVE_SELECTOR));

export const shouldIgnoreGlobalShortcut = (
  e: Pick<
    KeyboardEvent,
    'key' | 'code' | 'defaultPrevented' | 'metaKey' | 'ctrlKey' | 'altKey' | 'target'
  >,
): boolean => {
  if (e.key === 'Escape') return false;
  if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return true;
  if (isEditableKeyTarget(e.target)) return true;
  if ((e.code === 'Space' || e.key === 'Enter') && isInteractiveKeyTarget(e.target)) {
    return true;
  }
  return false;
};
