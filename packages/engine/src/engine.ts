import { createCanonicalDeck, hashSeed, PLAYER_COLORS, shuffleWithRng } from './deck';
import type { DeckGenerationConfig, DeckGenerator } from './deckPairing';
import {
  flipFacing,
  getAllBoardTiles,
  getBoardCoordKeys,
  getCandidatePlacementCoords,
  getStealthShortcuts,
  hasAnyPathConnectionAt,
  isBoardConnectivityValid,
  isValidTilePos,
  stepExplorer,
  tilePosEqual,
} from './graph';
import { ALL_EDGES, coordKey } from './hex';
import { err, ok, type Result } from './result';
import {
  CANONICAL_RULESET,
  createRuleset,
  getDefaultTargetPoints,
  getEffectiveBoardRadius,
  getEffectivePlaymatRadius,
} from './ruleset';
import type {
  ActiveMoveContext,
  CardDef,
  CoordKey,
  EdgeIdx,
  EngineError,
  GameAction,
  GameEvent,
  GamePhase,
  GameState,
  HexCoord,
  PendingPowerContext,
  PlacedCard,
  PlayerConfig,
  PlayerState,
  PowerName,
  PowerSourceKey,
  RulesetConfig,
} from './types';

export type CreateGameOptions = {
  readonly seed?: string;
  readonly players?: readonly PlayerConfig[];
  readonly playerCount?: number;
  readonly targetPoints?: number;
  readonly ruleset?: Partial<RulesetConfig>;
  /** Optional pre-resolved 120-card deck (e.g., loaded from SQLite by seed). */
  readonly deck?: readonly CardDef[];
  /** Optional custom deck generation parameters (`maxDelta`, `spanValue`, `exitValue`). */
  readonly deckConfig?: Partial<DeckGenerationConfig>;
  /** Optional injectable DeckGenerator (e.g., backed by a DeckStore). */
  readonly deckGenerator?: DeckGenerator;
};

const defaultPlayers = (count: number): PlayerConfig[] =>
  Array.from({ length: count }, (_, i) => ({
    name: i === 0 ? 'You' : `AI ${i}`,
    control: i === 0 ? 'human' : 'medium',
    color: PLAYER_COLORS[i % PLAYER_COLORS.length]!,
  }));

export const createGame = (options: CreateGameOptions = {}): GameState => {
  const seed = options.seed ?? 'labyrinth-life-1';
  const ruleset = options.ruleset ? createRuleset(options.ruleset) : CANONICAL_RULESET;
  const playerConfigs = options.players ?? defaultPlayers(options.playerCount ?? 3);

  if (playerConfigs.length < 2 || playerConfigs.length > 6) {
    throw new Error(`Player count must be between 2 and 6 (received ${playerConfigs.length})`);
  }

  const targetPoints =
    options.targetPoints ?? getDefaultTargetPoints(playerConfigs.length, ruleset);
  const deck =
    options.deck ??
    (options.deckGenerator
      ? options.deckGenerator.getOrCreateDeck(seed, options.deckConfig).cards
      : createCanonicalDeck(seed, options.deckConfig));
  const cardsById: Record<number, CardDef> = {};
  for (const card of deck) {
    cardsById[card.id] = card;
  }

  const shuffled = shuffleWithRng(
    deck.map((c) => c.id),
    hashSeed(`shuffle:${seed}`),
  );
  const drawPile = [...shuffled.items];

  const players: PlayerState[] = playerConfigs.map((cfg, idx) => {
    const hand = drawPile.splice(0, ruleset.initialHandSize);
    return {
      id: idx,
      name: cfg.name,
      control: cfg.control,
      color: cfg.color,
      score: 0,
      goalCardId: null,
      hand,
      explorer: null,
      lastScoreChangeTurn: 0,
    };
  });

  return {
    seed,
    rngState: shuffled.rngState,
    ruleset,
    targetPoints,
    cardsById,
    drawPile,
    discardPile: [],
    board: {},
    players,
    activePlayerIndex: 0,
    turn: 0,
    suddenDeath: false,
    phase: { kind: 'setup-goal', playerIndex: 0 },
    events: [
      {
        seq: 1,
        turn: 0,
        playerId: 0,
        kind: 'game-start',
        summary: `Started ${players.length}-player game (target ${targetPoints} pts, ruleset: ${ruleset.id}).`,
      },
    ],
  };
};

// helpers

export const getActingPlayerIndex = (state: GameState): number => {
  switch (state.phase.kind) {
    case 'setup-goal':
    case 'setup-place':
    case 'setup-explorer':
      return state.phase.playerIndex;
    case 'move':
      return state.phase.move.controllerPlayerId;
    case 'play-card':
    case 'choose-power':
    case 'resolve-power':
      return state.activePlayerIndex;
    case 'draw-exhausted':
      return state.phase.deciderPlayerId;
    case 'game-over':
      return -1;
    default: {
      const exhaustive: never = state.phase;
      return exhaustive;
    }
  }
};

export const getInhabitedCardKeys = (state: GameState): Set<CoordKey> => {
  const keys = new Set<CoordKey>();
  for (const player of state.players) {
    if (player.explorer) {
      keys.add(player.explorer.pos.cardKey);
    }
  }
  return keys;
};

export const getUninhabitedCardKeys = (state: GameState): CoordKey[] => {
  const inhabited = getInhabitedCardKeys(state);
  return getBoardCoordKeys(state.board).filter((k) => !inhabited.has(k));
};

export const getLeaderIds = (state: GameState): number[] => {
  let best = -Infinity;
  for (const p of state.players) {
    if (p.score > best) best = p.score;
  }
  return state.players.filter((p) => p.score === best).map((p) => p.id);
};

export const getExhaustionDeciderId = (state: GameState): number => {
  const leaders = getLeaderIds(state);
  // Tie-break: player who has held the highest score the longest (smallest lastScoreChangeTurn)
  let chosen = leaders[0]!;
  for (const id of leaders.slice(1)) {
    if (state.players[id]!.lastScoreChangeTurn < state.players[chosen]!.lastScoreChangeTurn) {
      chosen = id;
    }
  }
  return chosen;
};

const sharesPowerWithGoal = (state: GameState, player: PlayerState, cardId: number): boolean => {
  if (player.goalCardId === null) return false;
  const goal = state.cardsById[player.goalCardId]!;
  const entered = state.cardsById[cardId]!;
  return (
    entered.powers[0] === goal.powers[0] ||
    entered.powers[0] === goal.powers[1] ||
    entered.powers[1] === goal.powers[0] ||
    entered.powers[1] === goal.powers[1]
  );
};

const addEvent = (
  state: GameState,
  event: Omit<GameEvent, 'seq' | 'turn'>,
): readonly GameEvent[] => {
  const nextSeq = (state.events[state.events.length - 1]?.seq ?? 0) + 1;
  return [...state.events, { ...event, seq: nextSeq, turn: state.turn }];
};

const updatePlayer = (
  players: readonly PlayerState[],
  playerId: number,
  updater: (p: PlayerState) => PlayerState,
): PlayerState[] => players.map((p) => (p.id === playerId ? updater(p) : p));

const adjustScore = (
  player: PlayerState,
  delta: number,
  turn: number,
  allowNegative: boolean,
): { readonly player: PlayerState; readonly appliedDelta: number } => {
  const raw = player.score + delta;
  const nextScore = allowNegative ? raw : Math.max(0, raw);
  const appliedDelta = nextScore - player.score;
  return {
    player: {
      ...player,
      score: nextScore,
      lastScoreChangeTurn: appliedDelta !== 0 ? turn : player.lastScoreChangeTurn,
    },
    appliedDelta,
  };
};

const withCardPlaced = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardId: number,
  coord: HexCoord,
  rotation: EdgeIdx,
  isSkyscraper: boolean,
  overflowMode: RulesetConfig['placementOverflowMode'],
): { readonly board: Record<CoordKey, PlacedCard>; readonly discardedCardId: number | null } => {
  const key = coordKey(coord);
  const existing = board[key];
  if (isSkyscraper && existing) {
    if (overflowMode === 'replace-to-discard') {
      return {
        board: {
          ...board,
          [key]: { cardId, coord, rotation, underStack: existing.underStack },
        },
        discardedCardId: existing.cardId,
      };
    }
    return {
      board: {
        ...board,
        [key]: { cardId, coord, rotation, underStack: [existing.cardId, ...existing.underStack] },
      },
      discardedCardId: null,
    };
  }
  return {
    board: {
      ...board,
      [key]: { cardId, coord, rotation, underStack: [] },
    },
    discardedCardId: null,
  };
};

const withCardRemoved = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  key: CoordKey,
): { readonly board: Record<CoordKey, PlacedCard>; readonly removedCardId: number } => {
  const existing = board[key]!;
  const next = { ...board };
  if (existing.underStack.length > 0) {
    const [topUnder, ...rest] = existing.underStack;
    next[key] = {
      cardId: topUnder!,
      coord: existing.coord,
      rotation: existing.rotation,
      underStack: rest,
    };
  } else {
    delete next[key];
  }
  return { board: next, removedCardId: existing.cardId };
};

const canChainIntoPower = (
  ruleset: RulesetConfig,
  pending: PendingPowerContext,
  nextSource: PowerSourceKey,
  nextPower: PowerName,
): boolean => {
  if (ruleset.disabledPowers.includes(nextPower)) return false;
  if (ruleset.maxChainDepth !== null && pending.chainSources.length >= ruleset.maxChainDepth) {
    return false;
  }
  if (ruleset.powerChainMode === 'no-repeat-source') {
    return !pending.chainSources.includes(nextSource);
  }
  if (ruleset.powerChainMode === 'no-repeat-power') {
    return !pending.chainPowers.includes(nextPower);
  }
  return true;
};

const canInvokeArmageddon = (state: GameState): boolean => {
  return getUninhabitedCardKeys(state).length > 0 || state.discardPile.length > 0;
};

const reshuffleDiscardIfNeeded = (state: GameState): GameState => {
  const allowsReshuffle =
    state.ruleset.deckExhaustionMode === 'reshuffle-discard' ||
    state.ruleset.deckExhaustionMode === 'reshuffle-then-sudden-death';
  if (!allowsReshuffle || state.drawPile.length > 0 || state.discardPile.length === 0) {
    return state;
  }
  const shuffled = shuffleWithRng(state.discardPile, state.rngState);
  return {
    ...state,
    rngState: shuffled.rngState,
    drawPile: shuffled.items,
    discardPile: [],
    events: addEvent(state, {
      playerId: state.activePlayerIndex,
      kind: 'reshuffle',
      summary: `Draw pile empty — reshuffled ${shuffled.items.length} discard cards into the draw pile.`,
    }),
  };
};

// Legal action enumeration

const getLegalPlacementsForCard = (
  state: GameState,
  cardId: number,
  limit = Infinity,
): Array<{
  readonly coord: HexCoord;
  readonly rotation: EdgeIdx;
  readonly isSkyscraper: boolean;
}> => {
  const inhabited = getInhabitedCardKeys(state);
  const effectiveRadius = getEffectiveBoardRadius(state.ruleset);
  const playmatRadius = getEffectivePlaymatRadius(state.ruleset);
  const { coords, isSkyscraper } = getCandidatePlacementCoords(
    state.board,
    inhabited,
    effectiveRadius,
  );
  const boardEmpty = Object.keys(state.board).length === 0;
  const touchedOnly = state.ruleset.connectivityMode === 'touched-only';

  const evaluateCoords = (
    candidateCoords: readonly HexCoord[],
    stackMode: boolean,
  ): Array<{
    readonly coord: HexCoord;
    readonly rotation: EdgeIdx;
    readonly isSkyscraper: boolean;
  }> => {
    const found: Array<{
      readonly coord: HexCoord;
      readonly rotation: EdgeIdx;
      readonly isSkyscraper: boolean;
    }> = [];
    for (const coord of candidateCoords) {
      const key = coordKey(coord);
      for (const rotation of ALL_EDGES) {
        let valid: boolean;
        if (boardEmpty) {
          valid = true;
        } else if (touchedOnly) {
          valid = hasAnyPathConnectionAt(
            state.board,
            state.cardsById,
            cardId,
            coord,
            rotation,
            undefined,
            undefined,
            playmatRadius,
          );
        } else {
          const { board: nextBoard } = withCardPlaced(
            state.board,
            cardId,
            coord,
            rotation,
            stackMode,
            state.ruleset.placementOverflowMode,
          );
          valid = isBoardConnectivityValid(
            nextBoard,
            state.cardsById,
            [key],
            state.ruleset.connectivityMode,
            playmatRadius,
          );
        }
        if (valid) {
          found.push({ coord, rotation, isSkyscraper: stackMode });
          if (found.length >= limit) return found;
        }
      }
    }
    return found;
  };

  const primary = evaluateCoords(coords, isSkyscraper);
  if (primary.length > 0 || isSkyscraper) {
    return primary;
  }

  // Fallback 1: If board radius is bounded (including Infinite Play Mat) and remaining empty
  // spaces are walled off, enter replacement/stack overflow mode on uninhabited cards.
  if (effectiveRadius !== null) {
    const stackableCoords = Object.values(state.board)
      .filter((p) => !inhabited.has(coordKey(p.coord)))
      .map((p) => p.coord);
    const stacked = evaluateCoords(stackableCoords, true);
    if (stacked.length > 0) return stacked;
  }

  // Fallback 2: Only allow non-path-connected reopening if deadlockMode is 'fallback-place'.
  // Under canonical 'draw-tie', sealed mazes resolve cleanly as a deadlock tie.
  if (state.ruleset.deadlockMode === 'fallback-place' && coords.length > 0) {
    const reopen: Array<{
      readonly coord: HexCoord;
      readonly rotation: EdgeIdx;
      readonly isSkyscraper: boolean;
    }> = [];
    for (const coord of coords) {
      for (const rotation of ALL_EDGES) {
        reopen.push({ coord, rotation, isSkyscraper: false });
        if (reopen.length >= limit) return reopen;
      }
    }
    return reopen;
  }

  return [];
};

const getLegalPowerActions = (
  state: GameState,
  pending: PendingPowerContext,
  limit = Infinity,
): GameAction[] => {
  const { power } = pending;
  if (state.ruleset.disabledPowers.includes(power)) {
    return [{ type: 'power-fizzle' }];
  }

  const active = state.players[state.activePlayerIndex]!;
  const actions: GameAction[] = [];
  const touchedOnly = state.ruleset.connectivityMode === 'touched-only';
  const playmatRadius = getEffectivePlaymatRadius(state.ruleset);
  const effectiveRadius = getEffectiveBoardRadius(state.ruleset);

  switch (power) {
    case 'curiosity': {
      if (active.explorer) {
        const flipped = flipFacing(active.explorer.facing);
        actions.push({ type: 'power-curiosity', facing: flipped });
        if (!state.ruleset.reorientMustFlip) {
          actions.push({ type: 'power-curiosity', facing: active.explorer.facing });
        }
      }
      break;
    }

    case 'charm': {
      for (const other of state.players) {
        if (other.id === active.id || !other.explorer) continue;
        const flipped = flipFacing(other.explorer.facing);
        actions.push({ type: 'power-charm', targetPlayerId: other.id, facing: flipped });
        if (!state.ruleset.reorientMustFlip) {
          actions.push({
            type: 'power-charm',
            targetPlayerId: other.id,
            facing: other.explorer.facing,
          });
        }
        if (actions.length >= limit) break;
      }
      break;
    }

    case 'gusto': {
      if (active.explorer) {
        actions.push({ type: 'power-gusto' });
      }
      break;
    }

    case 'command': {
      for (const other of state.players) {
        if (other.id === active.id || !other.explorer) continue;
        actions.push({ type: 'power-command', targetPlayerId: other.id });
        if (actions.length >= limit) break;
      }
      break;
    }

    case 'stealth': {
      if (active.explorer) {
        const shortcuts = getStealthShortcuts(state.board, state.cardsById, active.explorer.pos, {
          allowRevisitCard: state.ruleset.stealthAllowRevisitCard,
        });
        for (const sc of shortcuts) {
          actions.push({ type: 'power-stealth', dest: sc.dest, facing: 'in' });
          if (actions.length >= limit) break;
          actions.push({ type: 'power-stealth', dest: sc.dest, facing: 'out' });
          if (actions.length >= limit) break;
        }
      }
      break;
    }

    case 'logic': {
      for (const key of getUninhabitedCardKeys(state)) {
        const placed = state.board[key]!;
        for (const rotation of ALL_EDGES) {
          if (rotation === placed.rotation) continue;
          const valid = touchedOnly
            ? hasAnyPathConnectionAt(
                state.board,
                state.cardsById,
                placed.cardId,
                placed.coord,
                rotation,
                undefined,
                undefined,
                playmatRadius,
              )
            : isBoardConnectivityValid(
                { ...state.board, [key]: { ...placed, rotation } },
                state.cardsById,
                [key],
                state.ruleset.connectivityMode,
                playmatRadius,
              );
          if (valid) {
            actions.push({ type: 'power-logic', cardKey: key, rotation });
            if (actions.length >= limit) break;
          }
        }
        if (actions.length >= limit) break;
      }
      break;
    }

    case 'brawn': {
      const uninhabited = getUninhabitedCardKeys(state);
      const inhabited = getInhabitedCardKeys(state);
      outerBrawn: for (const fromKey of uninhabited) {
        const fromPlaced = state.board[fromKey]!;
        const { board: withoutCard, removedCardId } = withCardRemoved(state.board, fromKey);
        const { coords, isSkyscraper } = getCandidatePlacementCoords(
          withoutCard,
          inhabited,
          effectiveRadius,
        );
        const hasUnder = fromPlaced.underStack.length > 0;
        for (const toCoord of coords) {
          const toKey = coordKey(toCoord);
          if (toKey === fromKey) continue;
          for (const rotation of ALL_EDGES) {
            let valid: boolean;
            if (touchedOnly && !hasUnder) {
              valid = hasAnyPathConnectionAt(
                state.board,
                state.cardsById,
                removedCardId,
                toCoord,
                rotation,
                fromKey,
                undefined,
                playmatRadius,
              );
            } else {
              const { board: nextBoard } = withCardPlaced(
                withoutCard,
                removedCardId,
                toCoord,
                rotation,
                isSkyscraper,
                state.ruleset.placementOverflowMode,
              );
              const touched = withoutCard[fromKey] ? [fromKey, toKey] : [toKey];
              valid = isBoardConnectivityValid(
                nextBoard,
                state.cardsById,
                touched,
                state.ruleset.connectivityMode,
                playmatRadius,
              );
            }
            if (valid) {
              actions.push({ type: 'power-brawn', fromKey, toCoord, rotation });
              if (actions.length >= limit) break outerBrawn;
            }
          }
        }
      }
      break;
    }

    case 'deviance': {
      const uninhabited = getUninhabitedCardKeys(state);
      outerDeviance: for (let i = 0; i < uninhabited.length; i++) {
        const keyA = uninhabited[i]!;
        const cardA = state.board[keyA]!;
        for (let j = i + 1; j < uninhabited.length; j++) {
          const keyB = uninhabited[j]!;
          const cardB = state.board[keyB]!;
          for (const rotationA of ALL_EDGES) {
            for (const rotationB of ALL_EDGES) {
              let valid: boolean;
              if (touchedOnly) {
                valid =
                  hasAnyPathConnectionAt(
                    state.board,
                    state.cardsById,
                    cardB.cardId,
                    cardA.coord,
                    rotationA,
                    undefined,
                    { key: keyB, cardId: cardA.cardId, rotation: rotationB },
                    playmatRadius,
                  ) &&
                  hasAnyPathConnectionAt(
                    state.board,
                    state.cardsById,
                    cardA.cardId,
                    cardB.coord,
                    rotationB,
                    undefined,
                    { key: keyA, cardId: cardB.cardId, rotation: rotationA },
                    playmatRadius,
                  );
              } else {
                const nextBoard: Record<CoordKey, PlacedCard> = {
                  ...state.board,
                  [keyA]: { ...cardA, cardId: cardB.cardId, rotation: rotationA },
                  [keyB]: { ...cardB, cardId: cardA.cardId, rotation: rotationB },
                };
                valid = isBoardConnectivityValid(
                  nextBoard,
                  state.cardsById,
                  [keyA, keyB],
                  state.ruleset.connectivityMode,
                  playmatRadius,
                );
              }
              if (valid) {
                actions.push({
                  type: 'power-deviance',
                  keyA,
                  keyB,
                  rotationA,
                  rotationB,
                });
                if (actions.length >= limit) break outerDeviance;
              }
            }
          }
        }
      }
      break;
    }

    case 'creativity': {
      const uninhabited = getUninhabitedCardKeys(state);
      outerCreativity: for (const handCardId of active.hand) {
        for (const targetKey of uninhabited) {
          const existing = state.board[targetKey]!;
          for (const rotation of ALL_EDGES) {
            const valid = touchedOnly
              ? hasAnyPathConnectionAt(
                  state.board,
                  state.cardsById,
                  handCardId,
                  existing.coord,
                  rotation,
                  undefined,
                  undefined,
                  playmatRadius,
                )
              : isBoardConnectivityValid(
                  { ...state.board, [targetKey]: { ...existing, cardId: handCardId, rotation } },
                  state.cardsById,
                  [targetKey],
                  state.ruleset.connectivityMode,
                  playmatRadius,
                );
            if (valid) {
              actions.push({
                type: 'power-creativity',
                handCardId,
                targetKey,
                rotation,
              });
              if (actions.length >= limit) break outerCreativity;
            }
          }
        }
      }
      break;
    }

    case 'know-how': {
      const uninhabited = getUninhabitedCardKeys(state);
      for (const key of uninhabited) {
        const { board: nextBoard } = withCardRemoved(state.board, key);
        const touched = [key];
        if (
          isBoardConnectivityValid(
            nextBoard,
            state.cardsById,
            touched,
            state.ruleset.connectivityMode,
            playmatRadius,
          )
        ) {
          actions.push({ type: 'power-know-how', cardKey: key });
          if (actions.length >= limit) break;
        }
      }
      break;
    }

    case 'luck': {
      if (
        active.hand.length > 0 ||
        state.drawPile.length > 0 ||
        state.discardPile.length > 0 ||
        !state.suddenDeath
      ) {
        actions.push({ type: 'power-luck' });
      }
      break;
    }

    case 'philosophy': {
      for (const cardId of active.hand) {
        actions.push({ type: 'power-philosophy', newGoalCardId: cardId });
      }
      break;
    }

    case 'faith': {
      if (active.goalCardId !== null) {
        const goal = state.cardsById[active.goalCardId]!;
        const nextSource: PowerSourceKey = `faith:${goal.id}`;
        for (const p of goal.powers) {
          if (canChainIntoPower(state.ruleset, pending, nextSource, p)) {
            actions.push({ type: 'power-faith', power: p });
          }
        }
      }
      break;
    }

    case 'wit': {
      if (active.explorer) {
        const placed = state.board[active.explorer.pos.cardKey];
        if (placed) {
          const card = state.cardsById[placed.cardId]!;
          const nextSource: PowerSourceKey = `wit:${active.explorer.pos.cardKey}`;
          for (const p of card.powers) {
            if (canChainIntoPower(state.ruleset, pending, nextSource, p)) {
              actions.push({ type: 'power-wit', power: p });
            }
          }
        }
      }
      break;
    }

    case 'greed': {
      const canPlayAnother =
        active.hand.length > 0 ||
        state.drawPile.length > 0 ||
        ((state.ruleset.deckExhaustionMode === 'reshuffle-discard' ||
          state.ruleset.deckExhaustionMode === 'reshuffle-then-sudden-death') &&
          state.discardPile.length > 0) ||
        (state.ruleset.deckExhaustionMode === 'armageddon-only' && canInvokeArmageddon(state)) ||
        (state.ruleset.deckExhaustionMode === 'sudden-death-or-armageddon' && !state.suddenDeath);
      const withinLimit =
        state.ruleset.greedChainLimit === null ||
        pending.greedDepth < state.ruleset.greedChainLimit;
      if (withinLimit && canPlayAnother) {
        actions.push({ type: 'power-greed' });
      }
      break;
    }

    case 'lust': {
      for (const cardId of active.hand) {
        const card = state.cardsById[cardId]!;
        const nextSource: PowerSourceKey = `lust:${cardId}`;
        for (const p of card.powers) {
          if (canChainIntoPower(state.ruleset, pending, nextSource, p)) {
            actions.push({ type: 'power-lust', handCardId: cardId, power: p });
          }
        }
      }
      break;
    }
  }

  return actions.length > 0 ? actions : [{ type: 'power-fizzle' }];
};

export const getLegalActions = (state: GameState, limit = Infinity): GameAction[] => {
  switch (state.phase.kind) {
    case 'setup-goal': {
      const player = state.players[state.phase.playerIndex]!;
      return player.hand.map((cardId) => ({ type: 'setup-goal', cardId }));
    }

    case 'setup-place': {
      const player = state.players[state.phase.playerIndex]!;
      const actions: GameAction[] = [];
      for (const cardId of player.hand) {
        for (const slot of getLegalPlacementsForCard(state, cardId, limit - actions.length)) {
          actions.push({
            type: 'setup-place',
            cardId,
            coord: slot.coord,
            rotation: slot.rotation,
          });
          if (actions.length >= limit) return actions;
        }
      }
      return actions;
    }

    case 'setup-explorer': {
      const tiles = getAllBoardTiles(state.board, state.cardsById);
      const actions: GameAction[] = [];
      for (const pos of tiles) {
        actions.push({ type: 'setup-explorer', pos, facing: 'in' });
        if (actions.length >= limit) return actions;
        actions.push({ type: 'setup-explorer', pos, facing: 'out' });
        if (actions.length >= limit) return actions;
      }
      return actions;
    }

    case 'move': {
      const mover = state.players[state.phase.move.targetPlayerId]!;
      if (!mover.explorer) return [];
      const step = stepExplorer(
        state.board,
        state.cardsById,
        mover.explorer,
        getEffectivePlaymatRadius(state.ruleset),
      );
      if (step.kind === 'choice') {
        return step.options.map((o) => ({ type: 'step-move', branch: o.branch }));
      }
      return [{ type: 'step-move' }];
    }

    case 'play-card': {
      const active = state.players[state.activePlayerIndex]!;
      const actions: GameAction[] = [];
      for (const cardId of active.hand) {
        for (const slot of getLegalPlacementsForCard(state, cardId, limit - actions.length)) {
          actions.push({
            type: 'play-card',
            cardId,
            coord: slot.coord,
            rotation: slot.rotation,
          });
          if (actions.length >= limit) return actions;
        }
      }
      return actions;
    }

    case 'choose-power': {
      const card = state.cardsById[state.phase.playedCardId]!;
      return card.powers.map((power) => ({ type: 'choose-power', power }));
    }

    case 'resolve-power': {
      return getLegalPowerActions(state, state.phase.pending, limit);
    }

    case 'draw-exhausted': {
      const actions: GameAction[] = [{ type: 'choose-exhaustion', mode: 'sudden-death' }];
      if (canInvokeArmageddon(state)) {
        actions.push({ type: 'choose-exhaustion', mode: 'armageddon' });
      }
      return actions;
    }

    case 'game-over':
      return [];
    default: {
      const exhaustive: never = state.phase;
      return exhaustive;
    }
  }
};

// Phase transition helpers

const endInDraw = (
  state: GameState,
  kind: 'draw-exhausted-draw' | 'deadlock-tie',
  reason: string,
): GameState => ({
  ...state,
  phase: {
    kind: 'game-over',
    winnerIds: [],
    reason,
  },
  events: addEvent(state, {
    playerId: state.activePlayerIndex,
    kind,
    summary: reason,
  }),
});

const advanceTurn = (state: GameState): GameState => {
  // Canonical reshuffle-discard draw condition: draw pile, discard pile, and all hands are empty
  if (
    state.ruleset.deckExhaustionMode === 'reshuffle-discard' &&
    state.drawPile.length === 0 &&
    state.discardPile.length === 0 &&
    state.players.every((p) => p.hand.length === 0)
  ) {
    return endInDraw(
      state,
      'draw-exhausted-draw',
      'Draw pile, discard pile, and all hands are empty — game ends in a draw.',
    );
  }

  // Permanent-discard draw condition: draw pile and all hands are empty (discards are never reused)
  if (
    state.ruleset.deckExhaustionMode === 'no-reshuffle-draw' &&
    state.drawPile.length === 0 &&
    state.players.every((p) => p.hand.length === 0 || !hasAnyPlacementForHand(state, p.hand))
  ) {
    return endInDraw(
      state,
      'draw-exhausted-draw',
      'Draw pile and all hands are empty (discards permanent) — game ends in a draw.',
    );
  }

  // Check sudden-death end condition: when no player has a legally playable card left in hand
  if (
    state.suddenDeath &&
    state.players.every((p) => p.hand.length === 0 || !hasAnyPlacementForHand(state, p.hand))
  ) {
    const winners = getLeaderIds(state);
    return {
      ...state,
      phase: {
        kind: 'game-over',
        winnerIds: winners,
        reason: 'Sudden death ended — highest score wins.',
      },
      events: addEvent(state, {
        playerId: state.activePlayerIndex,
        kind: 'game-over',
        summary: `Sudden death complete. Winner(s): ${winners.map((id) => state.players[id]!.name).join(', ')}.`,
      }),
    };
  }

  const nextIndex = (state.activePlayerIndex + 1) % state.players.length;
  const nextTurn = state.turn + 1;
  return {
    ...state,
    activePlayerIndex: nextIndex,
    turn: nextTurn,
    phase: {
      kind: 'move',
      move: {
        targetPlayerId: nextIndex,
        controllerPlayerId: nextIndex,
        stepsRemaining: state.ruleset.stepsPerMove,
        afterMove: 'play-card',
      },
    },
  };
};

const invokeArmageddon = (
  state: GameState,
  deciderPlayerId: number,
  resume: Extract<GamePhase, { kind: 'draw-exhausted' }>['resume'],
): GameState => {
  const uninhabited = getUninhabitedCardKeys(state);
  const reclaimed: number[] = [...state.discardPile];
  const nextBoard = { ...state.board };
  for (const key of uninhabited) {
    const placed = nextBoard[key]!;
    reclaimed.push(placed.cardId, ...placed.underStack);
    delete nextBoard[key];
  }
  const shuffled = shuffleWithRng(reclaimed, state.rngState);
  const rebuilt: GameState = {
    ...state,
    rngState: shuffled.rngState,
    board: nextBoard,
    discardPile: [],
    drawPile: shuffled.items,
    events: addEvent(state, {
      playerId: deciderPlayerId,
      kind: 'armageddon',
      summary: `Armageddon! ${reclaimed.length} cards reshuffled into a new draw pile.`,
    }),
  };
  return resumeAfterExhaustion(rebuilt, resume);
};

const invokeSuddenDeath = (
  state: GameState,
  deciderPlayerId: number,
  resume: Extract<GamePhase, { kind: 'draw-exhausted' }>['resume'],
): GameState => {
  const sdState: GameState = {
    ...state,
    suddenDeath: true,
    events: addEvent(state, {
      playerId: deciderPlayerId,
      kind: 'sudden-death',
      summary: 'Sudden Death invoked — no more draws!',
    }),
  };
  return resumeAfterExhaustion(sdState, resume);
};

const drawCardForActiveOrExhaust = (
  state: GameState,
  resume: Extract<GamePhase, { kind: 'draw-exhausted' }>['resume'],
): GameState => {
  const readyState = reshuffleDiscardIfNeeded(state);

  if (readyState.drawPile.length === 0) {
    const mode = readyState.ruleset.deckExhaustionMode;
    const skipEmptyDraw =
      readyState.suddenDeath || mode === 'reshuffle-discard' || mode === 'no-reshuffle-draw';

    if (skipEmptyDraw) {
      if (resume.kind === 'end-turn' || resume.kind === 'philosophy-draw') {
        return resume.kind === 'philosophy-draw' && resume.isGreedBonus
          ? advanceTurn(readyState)
          : resume.kind === 'philosophy-draw'
            ? finishAfterPower(readyState, false)
            : advanceTurn(readyState);
      }
      if (resume.kind === 'luck-draw') {
        return finishAfterPower(readyState, resume.isGreedBonus);
      }
      if (resume.kind === 'greed-bonus') {
        return enterGreedPlay(readyState, resume.greedDepth);
      }
      return advanceTurn(readyState);
    }

    const decider = getExhaustionDeciderId(readyState);
    if (mode === 'sudden-death-only' || mode === 'reshuffle-then-sudden-death') {
      return invokeSuddenDeath(readyState, decider, resume);
    }
    if (mode === 'armageddon-only') {
      return canInvokeArmageddon(readyState)
        ? invokeArmageddon(readyState, decider, resume)
        : invokeSuddenDeath(readyState, decider, resume);
    }

    return {
      ...readyState,
      phase: { kind: 'draw-exhausted', deciderPlayerId: decider, resume },
      events: addEvent(readyState, {
        playerId: decider,
        kind: 'draw-exhausted',
        summary: `Draw pile exhausted — ${readyState.players[decider]!.name} must choose Sudden Death or Armageddon.`,
      }),
    };
  }

  const [drawn, ...restDeck] = readyState.drawPile;
  const nextPlayers = updatePlayer(readyState.players, readyState.activePlayerIndex, (p) => ({
    ...p,
    hand: [...p.hand, drawn!],
  }));

  const drawnState: GameState = {
    ...readyState,
    drawPile: restDeck,
    players: nextPlayers,
  };

  if (resume.kind === 'end-turn') {
    return advanceTurn(drawnState);
  }
  if (resume.kind === 'philosophy-draw') {
    return finishAfterPower(drawnState, resume.isGreedBonus);
  }
  if (resume.kind === 'luck-draw') {
    const remaining = resume.remaining - 1;
    if (remaining > 0) {
      return drawCardForActiveOrExhaust(drawnState, {
        kind: 'luck-draw',
        remaining,
        isGreedBonus: resume.isGreedBonus,
      });
    }
    return finishAfterPower(drawnState, resume.isGreedBonus);
  }
  if (resume.kind === 'greed-bonus') {
    return enterGreedPlay(drawnState, resume.greedDepth);
  }
  return advanceTurn(drawnState);
};

const hasAnyPlacementForHand = (state: GameState, hand: readonly number[]): boolean => {
  return hand.some((cardId) => getLegalPlacementsForCard(state, cardId, 1).length > 0);
};

const isMazeSealedDeadlock = (state: GameState): boolean => {
  if (state.ruleset.deadlockMode !== 'draw-tie') return false;
  const playersWithCards = state.players.filter((p) => p.hand.length > 0);
  if (playersWithCards.length === 0) return false;
  return playersWithCards.every((p) => !hasAnyPlacementForHand(state, p.hand));
};

const enterGreedPlay = (state: GameState, greedDepth: number): GameState => {
  const active = state.players[state.activePlayerIndex]!;
  if (active.hand.length > 0) {
    if (hasAnyPlacementForHand(state, active.hand)) {
      return {
        ...state,
        phase: { kind: 'play-card', isGreedBonus: true, greedDepth },
      };
    }
    if (isMazeSealedDeadlock(state)) {
      return endInDraw(state, 'deadlock-tie', 'Sealed-maze deadlock — game ends in a tie!');
    }
  }
  return advanceTurn(state);
};

const finishAfterPower = (state: GameState, isGreedBonus: boolean): GameState => {
  if (isGreedBonus) {
    return advanceTurn(state);
  }
  return drawCardForActiveOrExhaust(state, { kind: 'end-turn' });
};

const finishMovePhase = (state: GameState, move: ActiveMoveContext): GameState => {
  if (move.afterMove === 'play-card') {
    const active = state.players[state.activePlayerIndex]!;
    if (active.hand.length === 0) {
      return drawCardForActiveOrExhaust(state, { kind: 'end-turn' });
    }
    if (!hasAnyPlacementForHand(state, active.hand)) {
      if (isMazeSealedDeadlock(state)) {
        return endInDraw(state, 'deadlock-tie', 'Sealed-maze deadlock — game ends in a tie!');
      }
      return drawCardForActiveOrExhaust(state, { kind: 'end-turn' });
    }
    return {
      ...state,
      phase: { kind: 'play-card', isGreedBonus: false, greedDepth: 0 },
    };
  }
  if (move.afterMove === 'finish-power') {
    return finishAfterPower(state, false);
  }
  return advanceTurn(state);
};

const checkVictoryAfterScore = (state: GameState, playerId: number): GameState | null => {
  const player = state.players[playerId]!;
  if (player.score < state.targetPoints) return null;
  if (playerId !== state.activePlayerIndex && !state.ruleset.commandCanWinOnOtherTurn) {
    return null;
  }
  return {
    ...state,
    phase: {
      kind: 'game-over',
      winnerIds: [playerId],
      reason: `${player.name} reached ${player.score} points (target ${state.targetPoints}).`,
    },
    events: addEvent(state, {
      playerId,
      kind: 'game-over',
      summary: `${player.name} wins with ${player.score}/${state.targetPoints} points!`,
    }),
  };
};

// Action application

export const applyAction = (
  state: GameState,
  action: GameAction,
): Result<GameState, EngineError> => {
  if (state.phase.kind === 'game-over') {
    return err({ code: 'GAME_OVER', message: 'Game is already over.' });
  }

  switch (state.phase.kind) {
    case 'setup-goal': {
      if (action.type !== 'setup-goal') {
        return err({ code: 'INVALID_PHASE', message: 'Expected setup-goal action.' });
      }
      const pIdx = state.phase.playerIndex;
      const player = state.players[pIdx]!;
      if (!player.hand.includes(action.cardId)) {
        return err({ code: 'INVALID_ACTION', message: 'Goal card is not in hand.' });
      }
      const nextPlayers = updatePlayer(state.players, pIdx, (p) => ({
        ...p,
        goalCardId: action.cardId,
        hand: p.hand.filter((id) => id !== action.cardId),
      }));
      const nextPhase: GamePhase =
        pIdx + 1 < state.players.length
          ? { kind: 'setup-goal', playerIndex: pIdx + 1 }
          : { kind: 'setup-place', playerIndex: 0 };

      return ok({
        ...state,
        players: nextPlayers,
        phase: nextPhase,
        events: addEvent(state, {
          playerId: pIdx,
          kind: 'setup-goal',
          summary: `${player.name} chose goal "${state.cardsById[action.cardId]!.roleName.replace(/\s+/g, ' ').trim()}".`,
        }),
      });
    }

    case 'setup-place': {
      if (action.type !== 'setup-place') {
        return err({ code: 'INVALID_PHASE', message: 'Expected setup-place action.' });
      }
      const pIdx = state.phase.playerIndex;
      const player = state.players[pIdx]!;
      if (!player.hand.includes(action.cardId)) {
        return err({ code: 'INVALID_ACTION', message: 'Card is not in hand.' });
      }
      const legal = getLegalPlacementsForCard(state, action.cardId);
      const matchedSlot = legal.find(
        (s) =>
          s.coord.q === action.coord.q &&
          s.coord.r === action.coord.r &&
          s.rotation === action.rotation,
      );
      if (!matchedSlot) {
        return err({ code: 'ILLEGAL_PLACEMENT', message: 'Illegal setup card placement.' });
      }

      const { board: nextBoard, discardedCardId } = withCardPlaced(
        state.board,
        action.cardId,
        action.coord,
        action.rotation,
        matchedSlot.isSkyscraper,
        state.ruleset.placementOverflowMode,
      );
      const nextDiscard =
        discardedCardId !== null ? [...state.discardPile, discardedCardId] : state.discardPile;
      const nextPlayers = updatePlayer(state.players, pIdx, (p) => ({
        ...p,
        hand: p.hand.filter((id) => id !== action.cardId),
      }));
      const nextPhase: GamePhase =
        pIdx + 1 < state.players.length
          ? { kind: 'setup-place', playerIndex: pIdx + 1 }
          : { kind: 'setup-explorer', playerIndex: 0 };

      const placedState: GameState = {
        ...state,
        board: nextBoard,
        discardPile: nextDiscard,
        players: nextPlayers,
        phase: nextPhase,
        events: addEvent(state, {
          playerId: pIdx,
          kind: 'setup-place',
          summary: `${player.name} placed starting card at (${action.coord.q}, ${action.coord.r}).`,
        }),
      };

      // Check for Turn-0 sealed-maze deadlock under canonical 'draw-tie'
      if (nextPhase.kind === 'setup-place' && state.ruleset.deadlockMode === 'draw-tie') {
        const nextPlayer = placedState.players[nextPhase.playerIndex]!;
        if (!hasAnyPlacementForHand(placedState, nextPlayer.hand)) {
          return ok(
            endInDraw(
              placedState,
              'deadlock-tie',
              'Sealed-maze deadlock during setup — game ends in a tie!',
            ),
          );
        }
      }

      return ok(placedState);
    }

    case 'setup-explorer': {
      if (action.type !== 'setup-explorer') {
        return err({ code: 'INVALID_PHASE', message: 'Expected setup-explorer action.' });
      }
      const pIdx = state.phase.playerIndex;
      const player = state.players[pIdx]!;
      if (!isValidTilePos(state.board, state.cardsById, action.pos)) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Invalid explorer starting tile.' });
      }
      const nextPlayers = updatePlayer(state.players, pIdx, (p) => ({
        ...p,
        explorer: { pos: action.pos, facing: action.facing },
      }));

      const allPlaced = pIdx + 1 >= state.players.length;
      const nextPhase: GamePhase = allPlaced
        ? {
            kind: 'move',
            move: {
              targetPlayerId: 0,
              controllerPlayerId: 0,
              stepsRemaining: state.ruleset.stepsPerMove,
              afterMove: 'play-card',
            },
          }
        : { kind: 'setup-explorer', playerIndex: pIdx + 1 };

      return ok({
        ...state,
        players: nextPlayers,
        activePlayerIndex: 0,
        turn: allPlaced ? 1 : 0,
        phase: nextPhase,
        events: addEvent(state, {
          playerId: pIdx,
          kind: 'setup-explorer',
          summary: `${player.name} placed explorer on (${action.pos.cardKey}).`,
        }),
      });
    }

    case 'move': {
      if (action.type !== 'step-move') {
        return err({ code: 'INVALID_PHASE', message: 'Expected step-move action.' });
      }
      const move = state.phase.move;
      const mover = state.players[move.targetPlayerId]!;
      if (!mover.explorer) {
        return err({ code: 'INVALID_ACTION', message: 'Explorer is not on the board.' });
      }

      const step = stepExplorer(
        state.board,
        state.cardsById,
        mover.explorer,
        getEffectivePlaymatRadius(state.ruleset),
      );

      if (step.kind === 'dead-end') {
        const { player: scoredMover, appliedDelta } = adjustScore(
          mover,
          state.ruleset.deadEndPenalty,
          state.turn,
          state.ruleset.allowNegativeScores,
        );
        const nextPlayers = updatePlayer(state.players, mover.id, () => ({
          ...scoredMover,
          explorer: { pos: mover.explorer!.pos, facing: flipFacing(mover.explorer!.facing) },
        }));
        const updated: GameState = {
          ...state,
          players: nextPlayers,
          events: addEvent(state, {
            playerId: mover.id,
            kind: 'dead-end',
            pointsDelta: appliedDelta,
            summary: `${mover.name} hit a dead-end, reoriented (${appliedDelta} pt).`,
          }),
        };
        return ok(finishMovePhase(updated, move));
      }

      if (step.kind === 'void') {
        const reoriented = updatePlayer(state.players, mover.id, (p) => ({
          ...p,
          explorer: { pos: mover.explorer!.pos, facing: flipFacing(mover.explorer!.facing) },
        }));
        const baseState = reshuffleDiscardIfNeeded({ ...state, players: reoriented });

        if (baseState.drawPile.length > 0) {
          const [newGoalId, ...restDeck] = baseState.drawPile;
          const discardPile =
            mover.goalCardId !== null
              ? [...baseState.discardPile, mover.goalCardId]
              : baseState.discardPile;
          const playersWithGoal = updatePlayer(baseState.players, mover.id, (p) => ({
            ...p,
            goalCardId: newGoalId!,
          }));
          const updated: GameState = {
            ...baseState,
            drawPile: restDeck,
            discardPile,
            players: playersWithGoal,
            events: addEvent(baseState, {
              playerId: mover.id,
              kind: 'void',
              summary: `${mover.name} entered the void, reoriented, and drew a new goal.`,
            }),
          };
          return ok(finishMovePhase(updated, move));
        }

        // Draw pile still empty on void
        const voidMode = baseState.ruleset.deckExhaustionMode;
        const voidResume = { kind: 'void-goal', playerId: mover.id, move } as const;
        if (!baseState.suddenDeath) {
          const decider = getExhaustionDeciderId(baseState);
          if (voidMode === 'sudden-death-only' || voidMode === 'reshuffle-then-sudden-death') {
            return ok(invokeSuddenDeath(baseState, decider, voidResume));
          }
          if (voidMode === 'armageddon-only') {
            return ok(
              canInvokeArmageddon(baseState)
                ? invokeArmageddon(baseState, decider, voidResume)
                : invokeSuddenDeath(baseState, decider, voidResume),
            );
          }
          if (voidMode === 'sudden-death-or-armageddon') {
            return ok({
              ...baseState,
              phase: {
                kind: 'draw-exhausted',
                deciderPlayerId: decider,
                resume: voidResume,
              },
              events: addEvent(baseState, {
                playerId: mover.id,
                kind: 'void',
                summary: `${mover.name} entered the void with an empty draw pile.`,
              }),
            });
          }
        }

        // Sudden death, reshuffle-discard, or no-reshuffle-draw with empty draw pile
        return ok(resolveVoidOnEmptyDeck(baseState, mover.id, move));
      }

      let chosen: {
        readonly next: typeof mover.explorer;
        readonly enteredCardKey: CoordKey | null;
      };
      if (step.kind === 'choice') {
        const match = step.options.find((o) => o.branch === action.branch);
        if (!match) {
          return err({
            code: 'INVALID_ACTION',
            message: 'Must pick a valid fork branch at intersection.',
          });
        }
        chosen = match;
      } else {
        chosen = step;
      }

      let nextPlayers = updatePlayer(state.players, mover.id, (p) => ({
        ...p,
        explorer: chosen.next,
      }));
      let events = state.events;

      if (chosen.enteredCardKey !== null) {
        const enteredCard = state.board[chosen.enteredCardKey]!;
        const matches = sharesPowerWithGoal(state, mover, enteredCard.cardId);
        const delta = matches ? state.ruleset.matchPoints : state.ruleset.mismatchPoints;
        const { player: scoredMover, appliedDelta } = adjustScore(
          nextPlayers[mover.id]!,
          delta,
          state.turn,
          state.ruleset.allowNegativeScores,
        );
        nextPlayers = updatePlayer(nextPlayers, mover.id, () => scoredMover);
        events = addEvent(state, {
          playerId: mover.id,
          kind: 'enter-card',
          pointsDelta: appliedDelta,
          summary: `${mover.name} entered (${chosen.enteredCardKey}): ${appliedDelta >= 0 ? `+${appliedDelta}` : appliedDelta} pts (now ${scoredMover.score}).`,
        });
      }

      const steppedState: GameState = {
        ...state,
        players: nextPlayers,
        events,
      };

      const victory = checkVictoryAfterScore(steppedState, mover.id);
      if (victory) return ok(victory);

      const remaining = move.stepsRemaining - 1;
      if (remaining > 0) {
        return ok({
          ...steppedState,
          phase: { kind: 'move', move: { ...move, stepsRemaining: remaining } },
        });
      }

      return ok(finishMovePhase(steppedState, move));
    }

    case 'play-card': {
      if (action.type !== 'play-card') {
        return err({ code: 'INVALID_PHASE', message: 'Expected play-card action.' });
      }
      const active = state.players[state.activePlayerIndex]!;
      if (!active.hand.includes(action.cardId)) {
        return err({ code: 'INVALID_ACTION', message: 'Card is not in active player hand.' });
      }
      const legal = getLegalPlacementsForCard(state, action.cardId);
      const matchedSlot = legal.find(
        (s) =>
          s.coord.q === action.coord.q &&
          s.coord.r === action.coord.r &&
          s.rotation === action.rotation,
      );
      if (!matchedSlot) {
        return err({ code: 'ILLEGAL_PLACEMENT', message: 'Card placement violates connectivity.' });
      }

      const { board: nextBoard, discardedCardId } = withCardPlaced(
        state.board,
        action.cardId,
        action.coord,
        action.rotation,
        matchedSlot.isSkyscraper,
        state.ruleset.placementOverflowMode,
      );
      const nextDiscard =
        discardedCardId !== null ? [...state.discardPile, discardedCardId] : state.discardPile;
      const nextPlayers = updatePlayer(state.players, active.id, (p) => ({
        ...p,
        hand: p.hand.filter((id) => id !== action.cardId),
      }));

      return ok({
        ...state,
        board: nextBoard,
        discardPile: nextDiscard,
        players: nextPlayers,
        phase: {
          kind: 'choose-power',
          playedCardId: action.cardId,
          isGreedBonus: state.phase.isGreedBonus,
          greedDepth: state.phase.greedDepth,
        },
        events: addEvent(state, {
          playerId: active.id,
          kind: 'play-card',
          summary:
            discardedCardId !== null
              ? `${active.name} replaced card #${discardedCardId} with #${action.cardId} at (${action.coord.q}, ${action.coord.r}).`
              : `${active.name} placed card #${action.cardId} at (${action.coord.q}, ${action.coord.r}).`,
        }),
      });
    }

    case 'choose-power': {
      if (action.type !== 'choose-power') {
        return err({ code: 'INVALID_PHASE', message: 'Expected choose-power action.' });
      }
      const card = state.cardsById[state.phase.playedCardId]!;
      if (!card.powers.includes(action.power)) {
        return err({ code: 'INVALID_ACTION', message: 'Chosen power is not on played card.' });
      }
      const sourceKey: PowerSourceKey = `played:${card.id}`;
      return ok({
        ...state,
        phase: {
          kind: 'resolve-power',
          pending: {
            power: action.power,
            sourceKey,
            chainSources: [sourceKey],
            chainPowers: [action.power],
            greedDepth: state.phase.greedDepth,
          },
          isGreedBonus: state.phase.isGreedBonus,
        },
      });
    }

    case 'resolve-power': {
      return applyPowerAction(state, state.phase.pending, state.phase.isGreedBonus, action);
    }

    case 'draw-exhausted': {
      if (action.type !== 'choose-exhaustion') {
        return err({ code: 'INVALID_PHASE', message: 'Expected choose-exhaustion action.' });
      }
      const resume = state.phase.resume;
      if (action.mode === 'armageddon') {
        if (!canInvokeArmageddon(state)) {
          return err({
            code: 'INVALID_ACTION',
            message: 'Armageddon unavailable: no uninhabited or discarded cards exist.',
          });
        }
        return ok(invokeArmageddon(state, state.phase.deciderPlayerId, resume));
      }

      // Sudden death
      return ok(invokeSuddenDeath(state, state.phase.deciderPlayerId, resume));
    }
    default: {
      const exhaustive: never = state.phase;
      return exhaustive;
    }
  }
};

const resolveVoidOnEmptyDeck = (
  state: GameState,
  playerId: number,
  move: ActiveMoveContext,
): GameState => {
  const mover = state.players[playerId]!;
  if (state.ruleset.voidOnEmptyDeck === 'keep-goal') {
    const updated: GameState = {
      ...state,
      events: addEvent(state, {
        playerId,
        kind: 'void',
        summary: `${mover.name} entered the void during Sudden Death and kept their goal.`,
      }),
    };
    return finishMovePhase(updated, move);
  }

  if (state.ruleset.voidOnEmptyDeck === 'draw-discard' && state.discardPile.length > 0) {
    const shuffled = shuffleWithRng(state.discardPile, state.rngState);
    const [newGoalId, ...restDiscard] = shuffled.items;
    const nextDiscard =
      mover.goalCardId !== null ? [...restDiscard, mover.goalCardId] : restDiscard;
    const nextPlayers = updatePlayer(state.players, playerId, (p) => ({
      ...p,
      goalCardId: newGoalId!,
    }));
    const updated: GameState = {
      ...state,
      rngState: shuffled.rngState,
      discardPile: nextDiscard,
      players: nextPlayers,
      events: addEvent(state, {
        playerId,
        kind: 'void',
        summary: `${mover.name} entered the void during Sudden Death and drew a new goal from discards.`,
      }),
    };
    return finishMovePhase(updated, move);
  }

  // 'no-goal' (or draw-discard with empty discard)
  const nextDiscard =
    mover.goalCardId !== null ? [...state.discardPile, mover.goalCardId] : state.discardPile;
  const nextPlayers = updatePlayer(state.players, playerId, (p) => ({
    ...p,
    goalCardId: null,
  }));
  const updated: GameState = {
    ...state,
    discardPile: nextDiscard,
    players: nextPlayers,
    events: addEvent(state, {
      playerId,
      kind: 'void',
      summary: `${mover.name} entered the void during Sudden Death and now has no goal.`,
    }),
  };
  return finishMovePhase(updated, move);
};

const resumeAfterExhaustion = (
  state: GameState,
  resume: Extract<GamePhase, { kind: 'draw-exhausted' }>['resume'],
): GameState => {
  if (resume.kind === 'void-goal') {
    if (state.drawPile.length > 0) {
      const mover = state.players[resume.playerId]!;
      const [newGoalId, ...restDeck] = state.drawPile;
      const nextDiscard =
        mover.goalCardId !== null ? [...state.discardPile, mover.goalCardId] : state.discardPile;
      const nextPlayers = updatePlayer(state.players, resume.playerId, (p) => ({
        ...p,
        goalCardId: newGoalId!,
      }));
      return finishMovePhase(
        { ...state, drawPile: restDeck, discardPile: nextDiscard, players: nextPlayers },
        resume.move,
      );
    }
    return resolveVoidOnEmptyDeck(state, resume.playerId, resume.move);
  }

  return drawCardForActiveOrExhaust(state, resume);
};

const applyPowerAction = (
  state: GameState,
  pending: PendingPowerContext,
  isGreedBonus: boolean,
  action: GameAction,
): Result<GameState, EngineError> => {
  const active = state.players[state.activePlayerIndex]!;
  const legal = getLegalPowerActions(state, pending, 1);
  const onlyFizzle = legal.length === 1 && legal[0]!.type === 'power-fizzle';

  if (action.type === 'power-fizzle') {
    if (!onlyFizzle) {
      return err({
        code: 'INVALID_ACTION',
        message: `Power ${pending.power} has available targets and cannot fizzle.`,
      });
    }
    const fizzled: GameState = {
      ...state,
      events: addEvent(state, {
        playerId: active.id,
        kind: 'power',
        power: pending.power,
        fizzled: true,
        summary: `${active.name}'s ${pending.power.toUpperCase()} fizzled.`,
      }),
    };
    return ok(finishAfterPower(fizzled, isGreedBonus));
  }

  if (onlyFizzle) {
    return err({
      code: 'ILLEGAL_TARGET',
      message: `Power ${pending.power} has no legal targets and must fizzle.`,
    });
  }

  switch (pending.power) {
    case 'curiosity': {
      if (action.type !== 'power-curiosity' || !active.explorer) {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-curiosity.' });
      }
      if (state.ruleset.reorientMustFlip && action.facing === active.explorer.facing) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Curiosity must flip facing.' });
      }
      const nextPlayers = updatePlayer(state.players, active.id, (p) => ({
        ...p,
        explorer: { pos: p.explorer!.pos, facing: action.facing },
      }));
      return ok(
        finishAfterPower(
          {
            ...state,
            players: nextPlayers,
            events: addEvent(state, {
              playerId: active.id,
              kind: 'power',
              power: 'curiosity',
              summary: `${active.name} used CURIOSITY to reorient.`,
            }),
          },
          isGreedBonus,
        ),
      );
    }

    case 'charm': {
      if (action.type !== 'power-charm') {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-charm.' });
      }
      const target = state.players[action.targetPlayerId];
      if (!target || target.id === active.id || !target.explorer) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Invalid CHARM target.' });
      }
      if (state.ruleset.reorientMustFlip && action.facing === target.explorer.facing) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Charm must flip target facing.' });
      }
      const nextPlayers = updatePlayer(state.players, target.id, (p) => ({
        ...p,
        explorer: { pos: p.explorer!.pos, facing: action.facing },
      }));
      return ok(
        finishAfterPower(
          {
            ...state,
            players: nextPlayers,
            events: addEvent(state, {
              playerId: active.id,
              kind: 'power',
              power: 'charm',
              summary: `${active.name} used CHARM on ${target.name}.`,
            }),
          },
          isGreedBonus,
        ),
      );
    }

    case 'gusto': {
      if (action.type !== 'power-gusto') {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-gusto.' });
      }
      return ok({
        ...state,
        phase: {
          kind: 'move',
          move: {
            targetPlayerId: active.id,
            controllerPlayerId: active.id,
            stepsRemaining: state.ruleset.gustoSteps,
            afterMove: isGreedBonus ? 'end-turn' : 'finish-power',
          },
        },
        events: addEvent(state, {
          playerId: active.id,
          kind: 'power',
          power: 'gusto',
          summary: `${active.name} used GUSTO (+${state.ruleset.gustoSteps} movement).`,
        }),
      });
    }

    case 'command': {
      if (action.type !== 'power-command') {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-command.' });
      }
      const target = state.players[action.targetPlayerId];
      if (!target || target.id === active.id || !target.explorer) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Invalid COMMAND target.' });
      }
      const controller =
        state.ruleset.commandController === 'active-player' ? active.id : target.id;
      return ok({
        ...state,
        phase: {
          kind: 'move',
          move: {
            targetPlayerId: target.id,
            controllerPlayerId: controller,
            stepsRemaining: state.ruleset.commandSteps,
            afterMove: isGreedBonus ? 'end-turn' : 'finish-power',
          },
        },
        events: addEvent(state, {
          playerId: active.id,
          kind: 'power',
          power: 'command',
          summary: `${active.name} used COMMAND to move ${target.name} ${state.ruleset.commandSteps} tiles.`,
        }),
      });
    }

    case 'stealth': {
      if (action.type !== 'power-stealth' || !active.explorer) {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-stealth.' });
      }
      const shortcuts = getStealthShortcuts(state.board, state.cardsById, active.explorer.pos, {
        allowRevisitCard: state.ruleset.stealthAllowRevisitCard,
      });
      const match = shortcuts.find((sc) => tilePosEqual(sc.dest, action.dest));
      if (!match) {
        return err({
          code: 'ILLEGAL_TARGET',
          message: 'Destination is not reachable via STEALTH.',
        });
      }
      const scoredKeys =
        state.ruleset.stealthScoring === 'all-entered'
          ? match.enteredCardKeys
          : match.dest.cardKey !== active.explorer.pos.cardKey
            ? [match.dest.cardKey]
            : [];

      let currentPlayer: PlayerState = {
        ...active,
        explorer: { pos: action.dest, facing: action.facing },
      };
      let totalDelta = 0;
      for (const cardKey of scoredKeys) {
        const card = state.board[cardKey]!;
        const matchesGoal = sharesPowerWithGoal(state, currentPlayer, card.cardId);
        const delta = matchesGoal ? state.ruleset.matchPoints : state.ruleset.mismatchPoints;
        const adj = adjustScore(
          currentPlayer,
          delta,
          state.turn,
          state.ruleset.allowNegativeScores,
        );
        currentPlayer = adj.player;
        totalDelta += adj.appliedDelta;
      }

      const nextState: GameState = {
        ...state,
        players: updatePlayer(state.players, active.id, () => currentPlayer),
        events: addEvent(state, {
          playerId: active.id,
          kind: 'power',
          power: 'stealth',
          pointsDelta: totalDelta,
          summary: `${active.name} used STEALTH to (${action.dest.cardKey}) (${totalDelta >= 0 ? `+${totalDelta}` : totalDelta} pts).`,
        }),
      };

      const victory = checkVictoryAfterScore(nextState, active.id);
      if (victory) return ok(victory);
      return ok(finishAfterPower(nextState, isGreedBonus));
    }

    case 'logic': {
      if (action.type !== 'power-logic') {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-logic.' });
      }
      const inhabited = getInhabitedCardKeys(state);
      const placed = state.board[action.cardKey];
      if (!placed || inhabited.has(action.cardKey) || action.rotation === placed.rotation) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Invalid LOGIC card or rotation.' });
      }
      const nextBoard = {
        ...state.board,
        [action.cardKey]: { ...placed, rotation: action.rotation },
      };
      const playmatRadius = getEffectivePlaymatRadius(state.ruleset);
      if (
        !isBoardConnectivityValid(
          nextBoard,
          state.cardsById,
          [action.cardKey],
          state.ruleset.connectivityMode,
          playmatRadius,
        )
      ) {
        return err({ code: 'ILLEGAL_PLACEMENT', message: 'LOGIC rotation breaks connectivity.' });
      }
      return ok(
        finishAfterPower(
          {
            ...state,
            board: nextBoard,
            events: addEvent(state, {
              playerId: active.id,
              kind: 'power',
              power: 'logic',
              summary: `${active.name} used LOGIC to rotate (${action.cardKey}).`,
            }),
          },
          isGreedBonus,
        ),
      );
    }

    case 'brawn': {
      if (action.type !== 'power-brawn') {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-brawn.' });
      }
      const inhabited = getInhabitedCardKeys(state);
      if (!state.board[action.fromKey] || inhabited.has(action.fromKey)) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Cannot move inhabited or missing card.' });
      }
      const toKey = coordKey(action.toCoord);
      if (toKey === action.fromKey) {
        return err({ code: 'ILLEGAL_PLACEMENT', message: 'BRAWN must move card to a new slot.' });
      }
      const { board: withoutCard, removedCardId } = withCardRemoved(state.board, action.fromKey);
      const effectiveRadius = getEffectiveBoardRadius(state.ruleset);
      const playmatRadius = getEffectivePlaymatRadius(state.ruleset);
      const { coords, isSkyscraper } = getCandidatePlacementCoords(
        withoutCard,
        inhabited,
        effectiveRadius,
      );
      if (!coords.some((c) => c.q === action.toCoord.q && c.r === action.toCoord.r)) {
        return err({ code: 'ILLEGAL_PLACEMENT', message: 'Invalid BRAWN destination.' });
      }
      const { board: nextBoard, discardedCardId } = withCardPlaced(
        withoutCard,
        removedCardId,
        action.toCoord,
        action.rotation,
        isSkyscraper,
        state.ruleset.placementOverflowMode,
      );
      const nextDiscard =
        discardedCardId !== null ? [...state.discardPile, discardedCardId] : state.discardPile;
      const touched = withoutCard[action.fromKey] ? [action.fromKey, toKey] : [toKey];
      if (
        !isBoardConnectivityValid(
          nextBoard,
          state.cardsById,
          touched,
          state.ruleset.connectivityMode,
          playmatRadius,
        )
      ) {
        return err({ code: 'ILLEGAL_PLACEMENT', message: 'BRAWN move breaks connectivity.' });
      }
      return ok(
        finishAfterPower(
          {
            ...state,
            board: nextBoard,
            discardPile: nextDiscard,
            events: addEvent(state, {
              playerId: active.id,
              kind: 'power',
              power: 'brawn',
              summary: `${active.name} used BRAWN to move (${action.fromKey}) -> (${toKey}).`,
            }),
          },
          isGreedBonus,
        ),
      );
    }

    case 'deviance': {
      if (action.type !== 'power-deviance') {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-deviance.' });
      }
      const inhabited = getInhabitedCardKeys(state);
      const cardA = state.board[action.keyA];
      const cardB = state.board[action.keyB];
      if (
        !cardA ||
        !cardB ||
        action.keyA === action.keyB ||
        inhabited.has(action.keyA) ||
        inhabited.has(action.keyB)
      ) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Invalid DEVIANCE swap targets.' });
      }
      const nextBoard: Record<CoordKey, PlacedCard> = {
        ...state.board,
        [action.keyA]: { ...cardA, cardId: cardB.cardId, rotation: action.rotationA },
        [action.keyB]: { ...cardB, cardId: cardA.cardId, rotation: action.rotationB },
      };
      const playmatRadius = getEffectivePlaymatRadius(state.ruleset);
      if (
        !isBoardConnectivityValid(
          nextBoard,
          state.cardsById,
          [action.keyA, action.keyB],
          state.ruleset.connectivityMode,
          playmatRadius,
        )
      ) {
        return err({ code: 'ILLEGAL_PLACEMENT', message: 'DEVIANCE swap breaks connectivity.' });
      }
      return ok(
        finishAfterPower(
          {
            ...state,
            board: nextBoard,
            events: addEvent(state, {
              playerId: active.id,
              kind: 'power',
              power: 'deviance',
              summary: `${active.name} used DEVIANCE to swap (${action.keyA}) and (${action.keyB}).`,
            }),
          },
          isGreedBonus,
        ),
      );
    }

    case 'creativity': {
      if (action.type !== 'power-creativity') {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-creativity.' });
      }
      const inhabited = getInhabitedCardKeys(state);
      const existing = state.board[action.targetKey];
      if (
        !existing ||
        inhabited.has(action.targetKey) ||
        !active.hand.includes(action.handCardId)
      ) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Invalid CREATIVITY exchange.' });
      }
      const nextBoard: Record<CoordKey, PlacedCard> = {
        ...state.board,
        [action.targetKey]: { ...existing, cardId: action.handCardId, rotation: action.rotation },
      };
      const playmatRadius = getEffectivePlaymatRadius(state.ruleset);
      if (
        !isBoardConnectivityValid(
          nextBoard,
          state.cardsById,
          [action.targetKey],
          state.ruleset.connectivityMode,
          playmatRadius,
        )
      ) {
        return err({ code: 'ILLEGAL_PLACEMENT', message: 'CREATIVITY breaks connectivity.' });
      }
      const nextPlayers = updatePlayer(state.players, active.id, (p) => ({
        ...p,
        hand: [...p.hand.filter((id) => id !== action.handCardId), existing.cardId],
      }));
      return ok(
        finishAfterPower(
          {
            ...state,
            board: nextBoard,
            players: nextPlayers,
            events: addEvent(state, {
              playerId: active.id,
              kind: 'power',
              power: 'creativity',
              summary: `${active.name} used CREATIVITY to swap a hand card with (${action.targetKey}).`,
            }),
          },
          isGreedBonus,
        ),
      );
    }

    case 'know-how': {
      if (action.type !== 'power-know-how') {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-know-how.' });
      }
      const inhabited = getInhabitedCardKeys(state);
      if (!state.board[action.cardKey] || inhabited.has(action.cardKey)) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Invalid KNOW-HOW target.' });
      }
      const { board: nextBoard, removedCardId } = withCardRemoved(state.board, action.cardKey);
      const touched = [action.cardKey];
      const playmatRadius = getEffectivePlaymatRadius(state.ruleset);
      if (
        !isBoardConnectivityValid(
          nextBoard,
          state.cardsById,
          touched,
          state.ruleset.connectivityMode,
          playmatRadius,
        )
      ) {
        return err({ code: 'ILLEGAL_PLACEMENT', message: 'KNOW-HOW breaks connectivity.' });
      }
      return ok(
        finishAfterPower(
          {
            ...state,
            board: nextBoard,
            discardPile: [...state.discardPile, removedCardId],
            events: addEvent(state, {
              playerId: active.id,
              kind: 'power',
              power: 'know-how',
              summary: `${active.name} used KNOW-HOW to discard (${action.cardKey}).`,
            }),
          },
          isGreedBonus,
        ),
      );
    }

    case 'luck': {
      if (action.type !== 'power-luck') {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-luck.' });
      }
      const nextDiscard = [...state.discardPile, ...active.hand];
      const nextPlayers = updatePlayer(state.players, active.id, (p) => ({ ...p, hand: [] }));
      const base: GameState = {
        ...state,
        discardPile: nextDiscard,
        players: nextPlayers,
        events: addEvent(state, {
          playerId: active.id,
          kind: 'power',
          power: 'luck',
          summary: `${active.name} used LUCK (discarded ${active.hand.length}, drawing 3).`,
        }),
      };
      return ok(
        drawCardForActiveOrExhaust(base, { kind: 'luck-draw', remaining: 3, isGreedBonus }),
      );
    }

    case 'philosophy': {
      if (action.type !== 'power-philosophy' || !active.hand.includes(action.newGoalCardId)) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Invalid PHILOSOPHY goal card.' });
      }
      const nextDiscard =
        active.goalCardId !== null ? [...state.discardPile, active.goalCardId] : state.discardPile;
      const nextPlayers = updatePlayer(state.players, active.id, (p) => ({
        ...p,
        goalCardId: action.newGoalCardId,
        hand: p.hand.filter((id) => id !== action.newGoalCardId),
      }));
      const base: GameState = {
        ...state,
        discardPile: nextDiscard,
        players: nextPlayers,
        events: addEvent(state, {
          playerId: active.id,
          kind: 'power',
          power: 'philosophy',
          summary: `${active.name} used PHILOSOPHY to choose a new goal.`,
        }),
      };
      return ok(drawCardForActiveOrExhaust(base, { kind: 'philosophy-draw', isGreedBonus }));
    }

    case 'faith': {
      if (action.type !== 'power-faith' || active.goalCardId === null) {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-faith.' });
      }
      const goal = state.cardsById[active.goalCardId]!;
      const nextSource: PowerSourceKey = `faith:${goal.id}`;
      if (
        !goal.powers.includes(action.power) ||
        !canChainIntoPower(state.ruleset, pending, nextSource, action.power)
      ) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Illegal FAITH chain power.' });
      }
      return ok({
        ...state,
        phase: {
          kind: 'resolve-power',
          pending: {
            power: action.power,
            sourceKey: nextSource,
            chainSources: [...pending.chainSources, nextSource],
            chainPowers: [...pending.chainPowers, action.power],
            greedDepth: pending.greedDepth,
          },
          isGreedBonus,
        },
        events: addEvent(state, {
          playerId: active.id,
          kind: 'power',
          power: 'faith',
          summary: `${active.name} used FAITH -> ${action.power.toUpperCase()}.`,
        }),
      });
    }

    case 'wit': {
      if (action.type !== 'power-wit' || !active.explorer) {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-wit.' });
      }
      const placed = state.board[active.explorer.pos.cardKey];
      if (!placed) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Explorer card missing.' });
      }
      const card = state.cardsById[placed.cardId]!;
      const nextSource: PowerSourceKey = `wit:${active.explorer.pos.cardKey}`;
      if (
        !card.powers.includes(action.power) ||
        !canChainIntoPower(state.ruleset, pending, nextSource, action.power)
      ) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Illegal WIT chain power.' });
      }
      return ok({
        ...state,
        phase: {
          kind: 'resolve-power',
          pending: {
            power: action.power,
            sourceKey: nextSource,
            chainSources: [...pending.chainSources, nextSource],
            chainPowers: [...pending.chainPowers, action.power],
            greedDepth: pending.greedDepth,
          },
          isGreedBonus,
        },
        events: addEvent(state, {
          playerId: active.id,
          kind: 'power',
          power: 'wit',
          summary: `${active.name} used WIT -> ${action.power.toUpperCase()}.`,
        }),
      });
    }

    case 'greed': {
      if (action.type !== 'power-greed') {
        return err({ code: 'INVALID_ACTION', message: 'Expected power-greed.' });
      }
      const nextDepth = pending.greedDepth + 1;
      const logged: GameState = {
        ...state,
        events: addEvent(state, {
          playerId: active.id,
          kind: 'power',
          power: 'greed',
          summary: `${active.name} used GREED (draw & play again, chain #${nextDepth}).`,
        }),
      };
      if (isGreedBonus) {
        // Already in bonus play: draw 1 card to maintain hand size, then play again
        return ok(
          drawCardForActiveOrExhaust(logged, { kind: 'greed-bonus', greedDepth: nextDepth }),
        );
      }
      // Normal play: finish turn by drawing 1 card, then draw another card and play a card
      let s = reshuffleDiscardIfNeeded(logged);
      if (s.drawPile.length > 0) {
        const [firstDraw, ...rest] = s.drawPile;
        s = {
          ...s,
          drawPile: rest,
          players: updatePlayer(s.players, active.id, (p) => ({
            ...p,
            hand: [...p.hand, firstDraw!],
          })),
        };
      }
      return ok(drawCardForActiveOrExhaust(s, { kind: 'greed-bonus', greedDepth: nextDepth }));
    }

    case 'lust': {
      if (action.type !== 'power-lust' || !active.hand.includes(action.handCardId)) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Invalid LUST hand card.' });
      }
      const card = state.cardsById[action.handCardId]!;
      const nextSource: PowerSourceKey = `lust:${card.id}`;
      if (
        !card.powers.includes(action.power) ||
        !canChainIntoPower(state.ruleset, pending, nextSource, action.power)
      ) {
        return err({ code: 'ILLEGAL_TARGET', message: 'Illegal LUST chain power.' });
      }
      return ok({
        ...state,
        phase: {
          kind: 'resolve-power',
          pending: {
            power: action.power,
            sourceKey: nextSource,
            chainSources: [...pending.chainSources, nextSource],
            chainPowers: [...pending.chainPowers, action.power],
            greedDepth: pending.greedDepth,
          },
          isGreedBonus,
        },
        events: addEvent(state, {
          playerId: active.id,
          kind: 'power',
          power: 'lust',
          summary: `${active.name} used LUST -> ${action.power.toUpperCase()}.`,
        }),
      });
    }
    default: {
      const exhaustive: never = pending.power;
      return exhaustive;
    }
  }
};

/**
 * Verifies core formal invariants on any GameState:
 * 1. Exact card conservation (all 120 cards accounted for with zero duplicates or leaks)
 * 2. Every placed explorer stands on a valid gray tile of an existing board card
 * 3. Non-negative score invariant when `allowNegativeScores` is false
 * 4. Every non-terminal state has at least one legal action (zero deadlocks!)
 */
export const validateStateInvariants = (state: GameState): string[] => {
  const violations: string[] = [];

  const seen = new Set<number>();
  const addCard = (id: number, zone: string): void => {
    if (!state.cardsById[id]) {
      violations.push(`Unknown card ${id} in ${zone}`);
    }
    if (seen.has(id)) {
      violations.push(`Duplicate card ${id} found in ${zone}`);
    }
    seen.add(id);
  };

  for (const id of state.drawPile) addCard(id, 'drawPile');
  for (const id of state.discardPile) addCard(id, 'discardPile');
  for (const placed of Object.values(state.board)) {
    addCard(placed.cardId, `board(${placed.coord.q},${placed.coord.r})`);
    for (const u of placed.underStack) {
      addCard(u, `underStack(${placed.coord.q},${placed.coord.r})`);
    }
  }
  for (const p of state.players) {
    if (p.goalCardId !== null) addCard(p.goalCardId, `player${p.id}.goal`);
    for (const id of p.hand) addCard(id, `player${p.id}.hand`);
    if (p.explorer && !isValidTilePos(state.board, state.cardsById, p.explorer.pos)) {
      violations.push(`Player ${p.id} explorer stands on invalid tile`);
    }
    if (!state.ruleset.allowNegativeScores && p.score < 0) {
      violations.push(`Player ${p.id} score ${p.score} violated non-negative invariant`);
    }
  }

  const totalCards = Object.keys(state.cardsById).length;
  if (seen.size !== totalCards) {
    violations.push(
      `Card conservation violated: accounted for ${seen.size} of ${totalCards} cards`,
    );
  }

  if (state.phase.kind !== 'game-over' && getLegalActions(state, 1).length === 0) {
    violations.push(`Deadlock: zero legal actions in phase ${state.phase.kind}`);
  }

  return violations;
};
