import { chooseAiAction, createAiRng } from './ai';
import { PLAYER_COLORS } from './deck';
import { applyAction, createGame, getActingPlayerIndex } from './engine';
import { err, ok, type Result } from './result';
import type {
  AiDifficulty,
  EngineError,
  GameAction,
  GameState,
  PlayerConfig,
  RulesetConfig,
} from './types';

/**
 * Abstract state projection aligned 1:1 with the 14 phases and named actions of
 * `spec/LabyrinthLife.tla` for formal trace conformance via `everystate conform`.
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

export type RecordedGameTrace = {
  readonly observations: SpecObservation[];
  readonly actions: GameAction[];
  readonly finalState: GameState;
};

export const mapPhaseToSpec = (state: GameState): string => {
  switch (state.phase.kind) {
    case 'setup-goal':
    case 'setup-place':
    case 'setup-explorer':
    case 'choose-turn-order':
    case 'move':
    case 'choose-void-goal':
    case 'select-swapped-goal':
    case 'play-card':
    case 'choose-power':
    case 'resolve-power':
    case 'draft-market':
    case 'trim-hand':
    case 'draw-exhausted':
    case 'game-over':
      return state.phase.kind;
    default: {
      const exhaustive: never = state.phase;
      return exhaustive;
    }
  }
};

export const mapActionToSpec = (action: GameAction): string => {
  switch (action.type) {
    case 'setup-goal':
      return 'SetupGoal';
    case 'setup-place':
      return 'SetupPlace';
    case 'setup-explorer':
      return 'SetupExplorer';
    case 'choose-turn-order':
      return 'ChooseTurnOrder';
    case 'use-avatar-ability':
      return 'UseAvatarAbility';
    case 'pause-move-to-play':
      return 'PauseMoveToPlay';
    case 'step-move':
      return 'StepMove';
    case 'choose-void-goal':
      return 'ChooseVoidGoal';
    case 'select-swapped-goal':
      return 'SelectSwappedGoal';
    case 'play-card':
      return 'PlayCard';
    case 'greed-reinvent-goal':
      return 'GreedReinventGoal';
    case 'choose-power':
      return 'ChoosePower';
    case 'decline-power':
      return 'DeclinePower';
    case 'power-fizzle':
      return 'PowerFizzle';
    case 'power-curiosity':
    case 'power-charm':
    case 'power-gusto':
    case 'power-command':
    case 'power-stealth':
    case 'power-logic':
    case 'power-brawn':
    case 'power-deviance':
    case 'power-creativity':
    case 'power-creativity-market':
    case 'power-sanctuary':
    case 'power-faith':
    case 'power-wit':
    case 'power-lust':
      return 'PowerNoCardDelta';
    case 'power-know-how':
      return 'PowerKnowHow';
    case 'power-philosophy':
      return 'PowerPhilosophy';
    case 'power-luck':
      return 'PowerLuck';
    case 'power-greed':
      return 'PowerGreed';
    case 'draft-market-card':
      return 'DraftMarketCard';
    case 'discard-hand-card':
      return 'DiscardHandCard';
    case 'choose-exhaustion':
      return 'ChooseExhaustion';
    default: {
      const exhaustive: never = action;
      return exhaustive;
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
}): Result<RecordedGameTrace, EngineError> => {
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
      return err(next.error);
    }
    actions.push(action);
    state = next.value;
    observations.push(toSpecObservation(state, mapActionToSpec(action)));
  }

  return ok({ observations, actions, finalState: state });
};

export const formatTraceJsonl = (observations: readonly SpecObservation[]): string => {
  return observations.map((obs) => JSON.stringify(obs)).join('\n') + '\n';
};
