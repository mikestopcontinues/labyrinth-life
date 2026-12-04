import { hashSeed, nextRng } from './deck';
import { applyAction, getActingPlayerIndex, getLegalActions } from './engine';
import { stepExplorer } from './graph';
import { hexDistance } from './hex';
import { getEffectivePlaymatRadius } from './ruleset';
import type {
  AiDifficulty,
  CoordKey,
  ExplorerState,
  GameAction,
  GameState,
  PlayerState,
  PowerName,
} from './types';

export type AiRng = () => number;

export const createAiRng = (seed: string): AiRng => {
  let s = hashSeed(seed);
  return () => {
    const [next, val] = nextRng(s);
    s = next;
    return val;
  };
};

const cardMatchesGoal = (state: GameState, player: PlayerState, cardId: number): boolean => {
  if (player.goalCardId === null) return false;
  const g = state.cardsById[player.goalCardId]!;
  const c = state.cardsById[cardId]!;
  return (
    c.powers[0] === g.powers[0] ||
    c.powers[0] === g.powers[1] ||
    c.powers[1] === g.powers[0] ||
    c.powers[1] === g.powers[1]
  );
};

/**
 * Exact search over the remaining steps of a movement sequence (depth <= 5, branching <= 2)
 * to estimate best achievable net score for `controller` on `target`'s explorer.
 */
const evaluateMoveOutlook = (
  state: GameState,
  targetPlayerId: number,
  explorer: ExplorerState,
  steps: number,
  maximizeForTarget: boolean,
): number => {
  if (steps <= 0) return 0;
  const target = state.players[targetPlayerId]!;
  const step = stepExplorer(
    state.board,
    state.cardsById,
    explorer,
    getEffectivePlaymatRadius(state.ruleset),
  );

  if (step.kind === 'dead-end') {
    return state.ruleset.deadEndPenalty - 0.2;
  }
  if (step.kind === 'void') {
    // Entering void is mildly negative if player already has good matching cards nearby, slightly positive if stuck
    const matchingNearby = countBoardGoalMatches(state, target);
    return matchingNearby >= 2 ? -1.4 : 0.4;
  }

  const evalOption = (next: ExplorerState, enteredCardKey: CoordKey | null): number => {
    let delta = 0;
    if (enteredCardKey !== null) {
      const placed = state.board[enteredCardKey]!;
      delta = cardMatchesGoal(state, target, placed.cardId)
        ? state.ruleset.matchPoints
        : state.ruleset.mismatchPoints;
    }
    return delta + evaluateMoveOutlook(state, targetPlayerId, next, steps - 1, maximizeForTarget);
  };

  if (step.kind === 'move') {
    return evalOption(step.next, step.enteredCardKey);
  }

  let best = maximizeForTarget ? -Infinity : Infinity;
  for (const opt of step.options) {
    const val = evalOption(opt.next, opt.enteredCardKey);
    if (maximizeForTarget ? val > best : val < best) {
      best = val;
    }
  }
  return best;
};

const countBoardGoalMatches = (state: GameState, player: PlayerState): number => {
  if (player.goalCardId === null) return 0;
  let count = 0;
  for (const placed of Object.values(state.board)) {
    if (cardMatchesGoal(state, player, placed.cardId)) count++;
  }
  return count;
};

const POWER_BASE_UTILITY: Readonly<Record<PowerName, number>> = {
  gusto: 3.4,
  greed: 3.2,
  stealth: 2.9,
  command: 2.7,
  faith: 2.5,
  wit: 2.4,
  lust: 2.5,
  philosophy: 2.2,
  curiosity: 2.1,
  charm: 1.9,
  brawn: 1.8,
  creativity: 1.7,
  logic: 1.5,
  'know-how': 1.5,
  deviance: 1.4,
  luck: 1.3,
};

const evaluateStateForPlayer = (
  state: GameState,
  playerId: number,
  difficulty: AiDifficulty,
): number => {
  if (state.phase.kind === 'game-over') {
    return state.phase.winnerIds.includes(playerId) ? 10_000 : -10_000;
  }

  const me = state.players[playerId]!;
  let maxOtherScore = -Infinity;
  let sumOtherOutlook = 0;
  let otherCount = 0;

  for (const p of state.players) {
    if (p.id === playerId) continue;
    if (p.score > maxOtherScore) maxOtherScore = p.score;
    if (difficulty === 'hard' && p.explorer) {
      sumOtherOutlook += evaluateMoveOutlook(
        state,
        p.id,
        p.explorer,
        state.ruleset.stepsPerMove,
        true,
      );
      otherCount++;
    }
  }

  // Score advantage is paramount
  let value = me.score * 12 - maxOtherScore * (difficulty === 'hard' ? 7 : 4);

  // Lookahead for our own next 5-tile move
  if (me.explorer) {
    const myOutlook = evaluateMoveOutlook(
      state,
      playerId,
      me.explorer,
      state.ruleset.stepsPerMove,
      true,
    );
    value += myOutlook * (difficulty === 'hard' ? 5.5 : 3.5);
  }

  // Disrupt opponents' next-turn outlook on hard difficulty
  if (difficulty === 'hard' && otherCount > 0) {
    value -= (sumOtherOutlook / otherCount) * 2.4;
  }

  // Board goal synergy (how many cards on the board match our goal)
  value += countBoardGoalMatches(state, me) * 1.1;

  // Hand quality: flexible powers + goal-matching cards
  for (const cardId of me.hand) {
    const card = state.cardsById[cardId]!;
    value += (POWER_BASE_UTILITY[card.powers[0]] + POWER_BASE_UTILITY[card.powers[1]]) * 0.15;
    if (cardMatchesGoal(state, me, cardId)) {
      value += 0.6;
    }
  }

  return value;
};

const pickBestByScore = (
  actions: readonly GameAction[],
  scorer: (action: GameAction) => number,
  rng: AiRng,
  temperature = 0,
): GameAction => {
  let bestScore = -Infinity;
  let bestActions: GameAction[] = [];

  for (const action of actions) {
    const noise = temperature > 0 ? (rng() - 0.5) * temperature : 0;
    const score = scorer(action) + noise;
    if (score > bestScore + 1e-9) {
      bestScore = score;
      bestActions = [action];
    } else if (Math.abs(score - bestScore) <= 1e-9) {
      bestActions.push(action);
    }
  }

  const idx = Math.floor(rng() * bestActions.length);
  return bestActions[idx]!;
};

/**
 * Downsamples huge action lists (e.g. DEVIANCE / BRAWN on large boards) while prioritizing
 * cards closest to explorers so AI stays both sharp and fast (<15ms/game).
 */
const pruneCandidateActions = (
  state: GameState,
  actions: readonly GameAction[],
  limit: number,
  rng: AiRng,
): readonly GameAction[] => {
  if (actions.length <= limit) return actions;

  const explorerCoords = state.players
    .map((p) => (p.explorer ? state.board[p.explorer.pos.cardKey]?.coord : undefined))
    .filter((c): c is NonNullable<typeof c> => c !== undefined);

  const proximity = (key: CoordKey): number => {
    const placed = state.board[key];
    if (!placed || explorerCoords.length === 0) return 5;
    let best = Infinity;
    for (const ec of explorerCoords) {
      const d = hexDistance(placed.coord, ec);
      if (d < best) best = d;
    }
    return best;
  };

  const scored = actions.map((a) => {
    let priority = rng() * 0.5;
    if (a.type === 'play-card' || a.type === 'setup-place') {
      const d = explorerCoords.reduce((m, ec) => Math.min(m, hexDistance(a.coord, ec)), 5);
      priority += 10 - d * 2;
    } else if (a.type === 'power-brawn') {
      priority +=
        10 - proximity(a.fromKey) - hexDistance(a.toCoord, explorerCoords[0] ?? a.toCoord);
    } else if (a.type === 'power-deviance') {
      priority += 10 - proximity(a.keyA) - proximity(a.keyB);
    } else if (a.type === 'power-creativity') {
      priority += 10 - proximity(a.targetKey);
    }
    return { action: a, priority };
  });

  scored.sort((a, b) => b.priority - a.priority);
  return scored.slice(0, limit).map((s) => s.action);
};

/**
 * Selects a legal action for the currently acting player at the requested AI difficulty:
 * - `'easy'`: playful, lightly goal-aware with noise (beatable by beginners)
 * - `'medium'`: solid tactical heuristics & exact 5-step intersection lookahead
 * - `'hard'`: deeper turn-combination evaluation, opponent disruption, and endgame detection
 */
export const chooseAiAction = (
  state: GameState,
  difficulty: AiDifficulty,
  rng: AiRng = createAiRng(`${state.seed}:${state.turn}:${state.events.length}`),
): GameAction => {
  const actions = getLegalActions(state, 250);
  if (actions.length === 0) {
    throw new Error(`No legal actions available in phase ${state.phase.kind}`);
  }
  if (actions.length === 1) {
    return actions[0]!;
  }

  const actorId = getActingPlayerIndex(state);

  // Easy AI: 45% random legal move, 55% noisy heuristic
  if (difficulty === 'easy') {
    if (rng() < 0.45) {
      return actions[Math.floor(rng() * actions.length)]!;
    }
    const sample = pruneCandidateActions(state, actions, 24, rng);
    return pickBestByScore(
      sample,
      (action) => {
        const res = applyAction(state, action);
        if (!res.ok) return -1e9;
        return evaluateStateForPlayer(res.value, actorId, 'easy');
      },
      rng,
      6,
    );
  }

  // Movement intersection choice: exact remaining-steps tree search!
  if (state.phase.kind === 'move') {
    const move = state.phase.move;
    const maximizeForTarget = move.controllerPlayerId === move.targetPlayerId;
    return pickBestByScore(
      actions,
      (action) => {
        const res = applyAction(state, action);
        if (!res.ok) return -1e9;
        const next = res.value;
        if (next.phase.kind === 'game-over') {
          return next.phase.winnerIds.includes(actorId) ? 10_000 : -10_000;
        }
        const target = next.players[move.targetPlayerId]!;
        const scoreGain = (target.score - state.players[move.targetPlayerId]!.score) * 12;
        const remainingSteps = next.phase.kind === 'move' ? next.phase.move.stepsRemaining : 0;
        const outlook =
          target.explorer && remainingSteps > 0
            ? evaluateMoveOutlook(
                next,
                move.targetPlayerId,
                target.explorer,
                remainingSteps,
                maximizeForTarget,
              ) * 12
            : 0;
        const total = scoreGain + outlook;
        return maximizeForTarget ? total : -total;
      },
      rng,
      difficulty === 'medium' ? 0.5 : 0,
    );
  }

  // Setup goal: pick a card whose powers synergize with remaining hand cards
  if (state.phase.kind === 'setup-goal') {
    const player = state.players[actorId]!;
    return pickBestByScore(
      actions,
      (action) => {
        if (action.type !== 'setup-goal') return 0;
        const goal = state.cardsById[action.cardId]!;
        let synergy = 0;
        for (const otherId of player.hand) {
          if (otherId === action.cardId) continue;
          const c = state.cardsById[otherId]!;
          if (c.powers.some((p) => goal.powers.includes(p))) synergy += 3;
        }
        // Good powers on goal also help FAITH
        synergy += (POWER_BASE_UTILITY[goal.powers[0]] + POWER_BASE_UTILITY[goal.powers[1]]) * 0.4;
        return synergy;
      },
      rng,
      difficulty === 'medium' ? 0.5 : 0,
    );
  }

  // Setup explorer: pick a tile with the strongest opening 5-step outlook
  if (state.phase.kind === 'setup-explorer') {
    const sample = pruneCandidateActions(state, actions, difficulty === 'hard' ? 80 : 40, rng);
    return pickBestByScore(
      sample,
      (action) => {
        if (action.type !== 'setup-explorer') return 0;
        return evaluateMoveOutlook(
          state,
          actorId,
          { pos: action.pos, facing: action.facing },
          state.ruleset.stepsPerMove,
          true,
        );
      },
      rng,
      difficulty === 'medium' ? 0.4 : 0,
    );
  }

  // Choose power: evaluate both powers by simulating their best resolution!
  if (state.phase.kind === 'choose-power') {
    return pickBestByScore(
      actions,
      (action) => {
        const res = applyAction(state, action);
        if (!res.ok) return -1e9;
        const next = res.value;
        const nextActions = pruneCandidateActions(
          next,
          getLegalActions(next, 120),
          difficulty === 'hard' ? 28 : 14,
          rng,
        );
        let bestFollow = -Infinity;
        for (const follow of nextActions) {
          const r2 = applyAction(next, follow);
          if (!r2.ok) continue;
          const v = evaluateStateAfterResolution(r2.value, actorId, difficulty);
          if (v > bestFollow) bestFollow = v;
        }
        return bestFollow;
      },
      rng,
      difficulty === 'medium' ? 0.5 : 0,
    );
  }

  // General phases (play-card, resolve-power, setup-place, draw-exhausted)
  const cap = difficulty === 'hard' ? 42 : 20;
  const candidates = pruneCandidateActions(state, actions, cap, rng);

  return pickBestByScore(
    candidates,
    (action) => {
      const res = applyAction(state, action);
      if (!res.ok) return -1e9;
      const next = res.value;

      // On hard difficulty during play-card, also peek at the card's best power!
      if (
        difficulty === 'hard' &&
        action.type === 'play-card' &&
        next.phase.kind === 'choose-power'
      ) {
        const powerChoices = getLegalActions(next);
        let bestPowerVal = -Infinity;
        for (const pc of powerChoices) {
          const rPower = applyAction(next, pc);
          if (!rPower.ok) continue;
          const resActions = pruneCandidateActions(
            rPower.value,
            getLegalActions(rPower.value, 60),
            12,
            rng,
          );
          for (const ra of resActions) {
            const rDone = applyAction(rPower.value, ra);
            if (!rDone.ok) continue;
            const v = evaluateStateAfterResolution(rDone.value, actorId, difficulty);
            if (v > bestPowerVal) bestPowerVal = v;
          }
        }
        if (bestPowerVal > -Infinity) return bestPowerVal;
      }

      return evaluateStateAfterResolution(next, actorId, difficulty);
    },
    rng,
    difficulty === 'medium' ? 0.6 : 0,
  );
};

const evaluateStateAfterResolution = (
  state: GameState,
  actorId: number,
  difficulty: AiDifficulty,
): number => {
  // If resolving GUSTO or COMMAND dropped us into 'move', evaluate the full movement outlook!
  if (state.phase.kind === 'move') {
    const move = state.phase.move;
    const target = state.players[move.targetPlayerId]!;
    const maximize = move.controllerPlayerId === move.targetPlayerId;
    const base = evaluateStateForPlayer(state, actorId, difficulty);
    if (!target.explorer) return base;
    const outlook = evaluateMoveOutlook(
      state,
      move.targetPlayerId,
      target.explorer,
      move.stepsRemaining,
      maximize,
    );
    return base + (move.targetPlayerId === actorId ? outlook * 10 : -outlook * 9);
  }
  if (state.phase.kind === 'resolve-power') {
    return (
      evaluateStateForPlayer(state, actorId, difficulty) +
      POWER_BASE_UTILITY[state.phase.pending.power] * 1.4
    );
  }
  return evaluateStateForPlayer(state, actorId, difficulty);
};
