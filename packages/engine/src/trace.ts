import { chooseAiAction, createAiRng } from './ai';
import { applyAction, createGame, getActingPlayerIndex } from './engine';
import type { AiDifficulty, GameAction, GameState, PlayerConfig, RulesetConfig } from './types';
import { PLAYER_COLORS } from './deck';

/**
 * Abstract state projection aligned with `spec/LabyrinthLife.tla` for formal
 * trace conformance verification via `everystate conform`.
 */
export type SpecObservation = {
  readonly action?: string;
  readonly state: {
    readonly phase: string;
    readonly activePlayer: number;
    readonly deckCount: number;
    readonly boardCount: number;
    readonly discardCount: number;
    readonly faceUpSupplyCount: number;
    readonly suddenDeath: boolean;
    readonly handCounts: Record<string, number>;
    readonly goalPresent: Record<string, boolean>;
    readonly totalCards: number;
  };
};

const mapPhaseToSpec = (state: GameState): string => {
  switch (state.phase.kind) {
    case 'setup-goal':
    case 'setup-place':
    case 'setup-explorer':
      return 'setup';
    case 'choose-turn-order':
    case 'move':
    case 'choose-void-goal':
    case 'select-swapped-goal':
      return 'move';
    case 'play-card':
      return 'play';
    case 'choose-power':
    case 'resolve-power':
    case 'draft-market':
    case 'trim-hand':
      return 'power';
    case 'draw-exhausted':
      return 'exhausted';
    case 'game-over':
      return 'done';
    default: {
      const exhaustive: never = state.phase;
      throw new Error(`Unhandled phase: ${String(exhaustive)}`);
    }
  }
};

export const toSpecObservation = (state: GameState, actionName?: string): SpecObservation => {
  const handCounts: Record<string, number> = {};
  const goalPresent: Record<string, boolean> = {};
  const faceUpSupplyCount = (state.crossroadsCards?.length ?? 0) + (state.marketCards?.length ?? 0);
  const inFlightDrawn =
    state.phase.kind === 'select-swapped-goal' && state.phase.sourceKind === 'drawn'
      ? state.phase.candidateCardIds.length
      : 0;
  const deckCount = state.drawPile.length + inFlightDrawn;
  let totalCards = deckCount + faceUpSupplyCount + state.discardPile.length;

  for (const placed of Object.values(state.board)) {
    totalCards += 1 + placed.underStack.length;
  }
  for (const p of state.players) {
    const key = String(p.id + 1);
    handCounts[key] = p.hand.length;
    goalPresent[key] = p.goalCardId !== null;
    totalCards += p.hand.length + (p.goalCardId !== null ? 1 : 0);
  }

  return {
    ...(actionName ? { action: actionName } : {}),
    state: {
      phase: mapPhaseToSpec(state),
      activePlayer: state.activePlayerIndex + 1,
      deckCount,
      boardCount: Object.values(state.board).reduce((s, c) => s + 1 + c.underStack.length, 0),
      discardCount: state.discardPile.length,
      faceUpSupplyCount,
      suddenDeath: state.suddenDeath,
      handCounts,
      goalPresent,
      totalCards,
    },
  };
};

export const recordGameTrace = (options: {
  readonly seed: string;
  readonly playerCount?: number;
  readonly difficulty?: AiDifficulty;
  readonly targetPoints?: number;
  readonly ruleset?: Partial<RulesetConfig>;
  readonly maxSteps?: number;
}): {
  readonly observations: SpecObservation[];
  readonly actions: GameAction[];
  readonly finalState: GameState;
} => {
  const count = options.playerCount ?? 2;
  const diff = options.difficulty ?? 'medium';
  const players: PlayerConfig[] = Array.from({ length: count }, (_, i) => ({
    name: `P${i + 1}`,
    control: diff,
    color: PLAYER_COLORS[i % PLAYER_COLORS.length]!,
  }));

  let state = createGame({
    seed: options.seed,
    players,
    targetPoints: options.targetPoints,
    ruleset: options.ruleset,
  });
  const rng = createAiRng(`trace:${options.seed}`);
  const observations: SpecObservation[] = [toSpecObservation(state)];
  const actions: GameAction[] = [];
  const maxSteps = options.maxSteps ?? 1500;

  for (let i = 0; i < maxSteps && state.phase.kind !== 'game-over'; i++) {
    const actor = getActingPlayerIndex(state);
    const control = state.players[actor]?.control ?? diff;
    const action = chooseAiAction(state, control === 'human' ? diff : control, rng);
    const next = applyAction(state, action);
    if (!next.ok) {
      throw new Error(`Trace step ${i} failed: ${next.error.message}`);
    }
    actions.push(action);
    state = next.value;
    observations.push(toSpecObservation(state));
  }

  return { observations, actions, finalState: state };
};

export const formatTraceJsonl = (observations: readonly SpecObservation[]): string => {
  return observations.map((obs) => JSON.stringify(obs)).join('\n') + '\n';
};
