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
  HexCoord,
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

const countBoardGoalMatches = (state: GameState, player: PlayerState): number => {
  if (player.goalCardId === null) return 0;
  let count = 0;
  for (const placed of Object.values(state.board)) {
    if (cardMatchesGoal(state, player, placed.cardId)) count++;
  }
  return count;
};

/**
 * Evaluates a single movement horizon (depth <= 5, branching <= 2).
 * When `postMoveRunwaySteps > 0`, also inspects the explorer's runway *beyond* where the
 * current move ends so the AI deliberately keeps safe, scoring path tiles ahead for its next turn
 * (and steers sabotaged leaders toward walls/voids!).
 */
const evaluateMoveOutlook = (
  state: GameState,
  targetPlayerId: number,
  explorer: ExplorerState,
  steps: number,
  maximizeForTarget: boolean,
  postMoveRunwaySteps = 0,
): number => {
  if (steps <= 0) {
    if (postMoveRunwaySteps <= 0) return 0;
    // Discounted lookahead of the explorer's next turn from this stopping position:
    // heavily rewards ending with safe matching path runway ahead, penalizes parking before a wall/void.
    const nextTurnValue = evaluateMoveOutlook(
      state,
      targetPlayerId,
      explorer,
      postMoveRunwaySteps,
      true,
      0,
    );
    return nextTurnValue * 0.42;
  }

  const target = state.players[targetPlayerId]!;
  const step = stepExplorer(
    state.board,
    state.cardsById,
    explorer,
    getEffectivePlaymatRadius(state.ruleset),
  );

  if (step.kind === 'dead-end') {
    // Penalize hitting a wall even more sharply when steps remain unused
    return state.ruleset.deadEndPenalty - 0.35 - steps * 0.12;
  }
  if (step.kind === 'void') {
    // Entering void is costly if player already has matching cards on board or a lead; mildly helpful if stranded
    const matchingNearby = countBoardGoalMatches(state, target);
    return matchingNearby >= 2 ? -1.8 : 0.35;
  }

  const evalOption = (next: ExplorerState, enteredCardKey: CoordKey | null): number => {
    let delta = 0;
    if (enteredCardKey !== null) {
      const placed = state.board[enteredCardKey]!;
      delta = cardMatchesGoal(state, target, placed.cardId)
        ? state.ruleset.matchPoints
        : state.ruleset.mismatchPoints;
    }
    return (
      delta +
      evaluateMoveOutlook(
        state,
        targetPlayerId,
        next,
        steps - 1,
        maximizeForTarget,
        postMoveRunwaySteps,
      )
    );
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

/**
 * Counts how many safe non-wall/non-void steps exist directly ahead of `explorer`
 * (best branch, up to `maxSteps`), reflecting the human strategy of preserving a clean
 * multi-step runway before ending your turn.
 */
const measureSafeRunway = (state: GameState, explorer: ExplorerState, maxSteps: number): number => {
  if (maxSteps <= 0) return 0;
  const step = stepExplorer(
    state.board,
    state.cardsById,
    explorer,
    getEffectivePlaymatRadius(state.ruleset),
  );
  if (step.kind === 'dead-end' || step.kind === 'void') return 0;
  if (step.kind === 'move') {
    return 1 + measureSafeRunway(state, step.next, maxSteps - 1);
  }
  let best = 0;
  for (const opt of step.options) {
    const len = 1 + measureSafeRunway(state, opt.next, maxSteps - 1);
    if (len > best) best = len;
  }
  return best;
};

const POWER_BASE_UTILITY: Readonly<Record<PowerName, number>> = {
  gusto: 3.4,
  greed: 3.2,
  stealth: 2.9,
  command: 3.0,
  faith: 2.5,
  wit: 2.4,
  lust: 2.5,
  philosophy: 2.2,
  curiosity: 2.1,
  charm: 2.3,
  brawn: 2.0,
  creativity: 1.8,
  logic: 1.8,
  'know-how': 1.7,
  deviance: 1.6,
  luck: 1.3,
};

/**
 * Quadratic "bash-the-leader" threat weight: scales steeply as an opponent approaches
 * `targetPoints` or pulls ahead of `myScore`, matching real multi-player table dynamics.
 */
const opponentThreatWeight = (state: GameState, opp: PlayerState, myScore: number): number => {
  const progress = Math.max(0, opp.score) / Math.max(1, state.targetPoints);
  const leadOverMe = Math.max(0, opp.score - myScore);
  return 0.5 + 4.2 * progress * progress + leadOverMe * 0.45;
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
  let weightedOpponentThreat = 0;
  let totalWeight = 0;
  let imminentLossPenalty = 0;

  const isHard = difficulty === 'hard';
  const isMed = difficulty === 'medium';

  for (const p of state.players) {
    if (p.id === playerId) continue;
    if (p.score > maxOtherScore) maxOtherScore = p.score;

    if ((isHard || isMed) && p.explorer) {
      const oppSteps = state.ruleset.stepsPerMove;
      const oppOutlook = evaluateMoveOutlook(state, p.id, p.explorer, oppSteps, true, 0);
      const threat = opponentThreatWeight(state, p, me.score);
      weightedOpponentThreat += oppOutlook * threat;
      totalWeight += threat;

      // Emergency bash-the-leader alarm: opponent is poised to cross targetPoints next turn!
      if (p.score + oppOutlook >= state.targetPoints) {
        imminentLossPenalty += isHard ? 68 : 34;
      } else if (p.score + 2 >= state.targetPoints && oppOutlook > 0) {
        imminentLossPenalty += isHard ? 26 : 12;
      }
    }
  }

  // Score advantage vs leading opponent
  let value = me.score * 13 - maxOtherScore * (isHard ? 8.5 : isMed ? 5.5 : 4);
  value -= imminentLossPenalty;

  // Own next-turn outlook + safe runway preservation
  if (me.explorer) {
    const steps = state.ruleset.stepsPerMove;
    const myOutlook = evaluateMoveOutlook(
      state,
      playerId,
      me.explorer,
      steps,
      true,
      isHard ? steps : isMed ? 3 : 0,
    );
    value += myOutlook * (isHard ? 5.8 : isMed ? 4.2 : 2.5);

    if (isHard || isMed) {
      const safeSteps = measureSafeRunway(state, me.explorer, steps);
      // Strongly reward keeping a full safe runway ahead of our explorer; punish 0–1 step dead traps
      const runwayBonus = safeSteps >= steps ? 2.4 : safeSteps <= 1 ? -3.2 : safeSteps * 0.4;
      value += runwayBonus * (isHard ? 1.0 : 0.6);
    }
  }

  // Focused bash-the-leader disruption
  if ((isHard || isMed) && totalWeight > 0) {
    const disruptionScale = isHard ? 4.4 : 2.1;
    value -= (weightedOpponentThreat / totalWeight) * disruptionScale;
  }

  // Board goal synergy (how many cards on the board match our goal)
  value += countBoardGoalMatches(state, me) * 1.0;

  // Hand quality: flexible powers + goal-matching cards
  for (const cardId of me.hand) {
    const card = state.cardsById[cardId]!;
    value += (POWER_BASE_UTILITY[card.powers[0]] + POWER_BASE_UTILITY[card.powers[1]]) * 0.14;
    if (cardMatchesGoal(state, me, cardId)) {
      value += 0.55;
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
 * Downsamples huge action lists (e.g. DEVIANCE / BRAWN / play-card on large boards) while
 * prioritizing spaces near BOTH the acting player's explorer (extending own runway) AND
 * the leading opponent's explorer (bash-the-leader sabotage!).
 */
const pruneCandidateActions = (
  state: GameState,
  actions: readonly GameAction[],
  limit: number,
  rng: AiRng,
  actorId: number,
): readonly GameAction[] => {
  if (actions.length <= limit) return actions;

  const myExplorer = state.players[actorId]?.explorer;
  const myCoord = myExplorer ? state.board[myExplorer.pos.cardKey]?.coord : undefined;

  let leaderCoord: HexCoord | undefined;
  let bestOppScore = -Infinity;
  for (const p of state.players) {
    if (p.id === actorId || !p.explorer) continue;
    if (p.score > bestOppScore) {
      bestOppScore = p.score;
      leaderCoord = state.board[p.explorer.pos.cardKey]?.coord;
    }
  }

  const anchorCoords: HexCoord[] = [];
  if (myCoord) anchorCoords.push(myCoord);
  if (leaderCoord) anchorCoords.push(leaderCoord);
  for (const p of state.players) {
    if (!p.explorer) continue;
    const c = state.board[p.explorer.pos.cardKey]?.coord;
    if (c && !anchorCoords.includes(c)) anchorCoords.push(c);
  }

  const minAnchorDist = (coord: HexCoord): number => {
    if (anchorCoords.length === 0) return 5;
    let best = Infinity;
    for (let i = 0; i < anchorCoords.length; i++) {
      // Weight myCoord and leaderCoord highest (indices 0 and 1)
      const d = hexDistance(coord, anchorCoords[i]!) + (i >= 2 ? 0.6 : 0);
      if (d < best) best = d;
    }
    return best;
  };

  const proximity = (key: CoordKey): number => {
    const placed = state.board[key];
    return placed ? minAnchorDist(placed.coord) : 5;
  };

  const scored = actions.map((a) => {
    let priority = rng() * 0.45;
    if (a.type === 'play-card' || a.type === 'setup-place') {
      priority += 10 - minAnchorDist(a.coord) * 2.2;
    } else if (a.type === 'power-brawn') {
      priority += 10 - proximity(a.fromKey) * 1.4 - minAnchorDist(a.toCoord) * 1.6;
    } else if (a.type === 'power-deviance') {
      priority += 10 - proximity(a.keyA) - proximity(a.keyB);
    } else if (a.type === 'power-creativity') {
      priority += 10 - proximity(a.targetKey) * 2;
    } else if (a.type === 'power-logic' || a.type === 'power-know-how') {
      priority += 10 - proximity(a.cardKey) * 2;
    }
    return { action: a, priority };
  });

  scored.sort((a, b) => b.priority - a.priority);
  return scored.slice(0, limit).map((s) => s.action);
};

/**
 * Selects a legal action for the currently acting player at the requested AI difficulty:
 * - `'easy'`: playful, lightly goal-aware with noise (beatable by beginners)
 * - `'medium'`: runway-aware movement, moderate leader awareness, solid tactical heuristics
 * - `'hard'`: full post-move runway lookahead, aggressive quadratic bash-the-leader sabotage,
 *   and joint card-placement + power-resolution turn planning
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
    const sample = pruneCandidateActions(state, actions, 24, rng, actorId);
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

  // Movement intersection choice: exact remaining-steps search PLUS post-move safe runway lookahead!
  if (state.phase.kind === 'move') {
    const move = state.phase.move;
    const maximizeForTarget = move.controllerPlayerId === move.targetPlayerId;
    const runwaySteps = difficulty === 'hard' ? state.ruleset.stepsPerMove : 3;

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
        const scoreGain = (target.score - state.players[move.targetPlayerId]!.score) * 13;
        const remainingSteps = next.phase.kind === 'move' ? next.phase.move.stepsRemaining : 0;
        const outlook = target.explorer
          ? evaluateMoveOutlook(
              next,
              move.targetPlayerId,
              target.explorer,
              remainingSteps,
              maximizeForTarget,
              runwaySteps,
            ) * 12
          : 0;
        const total = scoreGain + outlook;
        return maximizeForTarget ? total : -total;
      },
      rng,
      difficulty === 'medium' ? 0.4 : 0,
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
        synergy += (POWER_BASE_UTILITY[goal.powers[0]] + POWER_BASE_UTILITY[goal.powers[1]]) * 0.4;
        return synergy;
      },
      rng,
      difficulty === 'medium' ? 0.5 : 0,
    );
  }

  // Setup explorer: pick a tile with the strongest opening 5-step + next-turn runway outlook
  if (state.phase.kind === 'setup-explorer') {
    const sample = pruneCandidateActions(
      state,
      actions,
      difficulty === 'hard' ? 80 : 40,
      rng,
      actorId,
    );
    const runway = difficulty === 'hard' ? state.ruleset.stepsPerMove : 3;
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
          runway,
        );
      },
      rng,
      difficulty === 'medium' ? 0.35 : 0,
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
          getLegalActions(next, 140),
          difficulty === 'hard' ? 32 : 16,
          rng,
          actorId,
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
      difficulty === 'medium' ? 0.4 : 0,
    );
  }

  // General phases (play-card, resolve-power, setup-place, draw-exhausted)
  const cap = difficulty === 'hard' ? 46 : 22;
  const candidates = pruneCandidateActions(state, actions, cap, rng, actorId);

  // On hard difficulty during play-card, use a per-card beam so we evaluate all 46
  // placements quickly and run full joint (card × power × resolution) search on the
  // top placements for EVERY card in hand (~3x faster with zero blind spots).
  if (difficulty === 'hard' && state.phase.kind === 'play-card') {
    const byCard = new Map<number, { action: GameAction; next: GameState; preScore: number }[]>();
    for (const action of candidates) {
      if (action.type !== 'play-card') continue;
      const res = applyAction(state, action);
      if (!res.ok) continue;
      const preScore = evaluateStateForPlayer(res.value, actorId, 'hard');
      const list = byCard.get(action.cardId) ?? [];
      list.push({ action, next: res.value, preScore });
      byCard.set(action.cardId, list);
    }

    const beam: { action: GameAction; next: GameState }[] = [];
    for (const list of byCard.values()) {
      list.sort((a, b) => b.preScore - a.preScore);
      for (const item of list.slice(0, 5)) {
        beam.push({ action: item.action, next: item.next });
      }
    }

    if (beam.length > 0) {
      let bestScore = -Infinity;
      let bestActions: GameAction[] = [];

      for (const { action, next } of beam) {
        let score = evaluateStateAfterResolution(next, actorId, 'hard');
        if (next.phase.kind === 'choose-power') {
          const powerChoices = getLegalActions(next);
          let bestPowerVal = -Infinity;
          for (const pc of powerChoices) {
            const rPower = applyAction(next, pc);
            if (!rPower.ok) continue;
            const resActions = pruneCandidateActions(
              rPower.value,
              getLegalActions(rPower.value, 60),
              10,
              rng,
              actorId,
            );
            for (const ra of resActions) {
              const rDone = applyAction(rPower.value, ra);
              if (!rDone.ok) continue;
              const v = evaluateStateAfterResolution(rDone.value, actorId, 'hard');
              if (v > bestPowerVal) bestPowerVal = v;
            }
          }
          if (bestPowerVal > -Infinity) score = bestPowerVal;
        }

        if (score > bestScore + 1e-9) {
          bestScore = score;
          bestActions = [action];
        } else if (Math.abs(score - bestScore) <= 1e-9) {
          bestActions.push(action);
        }
      }

      return bestActions[Math.floor(rng() * bestActions.length)]!;
    }
  }

  return pickBestByScore(
    candidates,
    (action) => {
      const res = applyAction(state, action);
      if (!res.ok) return -1e9;
      return evaluateStateAfterResolution(res.value, actorId, difficulty);
    },
    rng,
    difficulty === 'medium' ? 0.45 : 0,
  );
};

const evaluateStateAfterResolution = (
  state: GameState,
  actorId: number,
  difficulty: AiDifficulty,
): number => {
  // If resolving GUSTO or COMMAND dropped us into 'move', evaluate the full movement + runway outlook!
  if (state.phase.kind === 'move') {
    const move = state.phase.move;
    const target = state.players[move.targetPlayerId]!;
    const maximize = move.controllerPlayerId === move.targetPlayerId;
    const base = evaluateStateForPlayer(state, actorId, difficulty);
    if (!target.explorer) return base;
    const runwaySteps = difficulty === 'hard' ? state.ruleset.stepsPerMove : 3;
    const outlook = evaluateMoveOutlook(
      state,
      move.targetPlayerId,
      target.explorer,
      move.stepsRemaining,
      maximize,
      runwaySteps,
    );
    if (move.targetPlayerId === actorId) {
      return base + outlook * 10;
    }
    const myScore = state.players[actorId]!.score;
    const threat = opponentThreatWeight(state, target, myScore);
    // Huge extra reward if COMMAND knocks the leader away from winning or into a dead-end/void!
    return base - outlook * (7 + threat * 2.5);
  }
  if (state.phase.kind === 'resolve-power') {
    return (
      evaluateStateForPlayer(state, actorId, difficulty) +
      POWER_BASE_UTILITY[state.phase.pending.power] * 1.4
    );
  }
  return evaluateStateForPlayer(state, actorId, difficulty);
};
