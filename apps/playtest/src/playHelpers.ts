import type { CoordKey, GameAction, GameState } from '@lablife/engine';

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
 * Returns `true` when `viewerPlayerId`'s bit is set in `targetPlayer.handKnownBy[idx]`,
 * allowing `Charm` `PeekAndSwap` / `FlipAndPeek` reveals to persist visibly for the viewer.
 */
export const isCardKnownToPlayer = (
  targetHandKnownBy: readonly number[] | undefined,
  cardIndex: number,
  viewerPlayerId: number,
): boolean => {
  if (!targetHandKnownBy || viewerPlayerId < 0 || viewerPlayerId >= 8) return false;
  const mask = targetHandKnownBy[cardIndex] ?? 0;
  return (mask & (1 << viewerPlayerId)) !== 0;
};

const EDITABLE_SELECTOR = 'input, select, textarea, [contenteditable=""], [contenteditable="true"]';
const INTERACTIVE_SELECTOR = 'button, a, input, select, textarea, [role="button"]';

const isEditableKeyTarget = (target: EventTarget | null): boolean =>
  typeof Element !== 'undefined' &&
  target instanceof Element &&
  Boolean(target.closest(EDITABLE_SELECTOR));

const isInteractiveKeyTarget = (target: EventTarget | null): boolean =>
  typeof Element !== 'undefined' &&
  target instanceof Element &&
  Boolean(target.closest(INTERACTIVE_SELECTOR));

export const hasBlockingPlaytestOverlay = (): boolean =>
  typeof document !== 'undefined' &&
  document.querySelector('[role="dialog"], [role="menu"], [data-playtest-overlay="true"]') !== null;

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
