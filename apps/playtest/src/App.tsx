import {
  applyAction,
  coordKey,
  createGame,
  flipFacing,
  getActingPlayerIndex,
  getAllBoardTiles,
  getDefaultTargetPoints,
  getEffectivePlaymatRadius,
  getEffectivePlaymatRimMode,
  getLegalActions,
  getStealthShortcuts,
  POWER_NAMES,
  RULESET_PRESETS,
  stepExplorer,
  TILE_TYPES,
  tilePosEqual,
  type CardDef,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type GameAction,
  type GameState,
  type HexCoord,
  type PlayerConfig,
  type PowerName,
  type RulesetConfig,
  type TilePos,
} from '@labyrinth-life/engine';
import { useLocation, useNavigate, useSearchParams } from '@solidjs/router';
import type { JSX } from '@solidjs/web';
import { createEffect, createMemo, createSignal, onCleanup, Show, untrack } from 'solid-js';
import * as v from 'valibot';
import styles from './App.module.css';
import { ActionBar } from './components/ActionBar';
import { HandDock } from './components/HandDock';
import { HexBoard, type PlacementPreview, type TileHighlight } from './components/HexBoard';
import { InspectCardModal } from './components/InspectCardModal';
import { ScorekeeperSidebar } from './components/ScorekeeperSidebar';
import { SetupModal, type SetupResult } from './components/SetupModal';
import ui from './components/ui.module.css';
import { BoardReturnHrefContext, paths } from './router';
import { getCardFacePowerOverrides } from './rulesetCardCopy';
import {
  buildPlayersFromSearch,
  getPlaytestConfigKey,
  inferUniformAiTier,
  parseAiSpeed,
  resolveRulesetPreset,
  serializePlaytestSearch,
  toEdgeIdx,
  type AiSpeed,
} from './search';
import { getAiWorkerClient, isAbortError } from './worker/aiWorkerClient';

const SPEED_MS: Record<Exclude<AiSpeed, 'paused'>, number> = {
  slow: 650,
  normal: 260,
  fast: 45,
};

const MAX_HISTORY_STEPS = 160;
const EMPTY_COORD_KEYS: ReadonlySet<CoordKey> = new Set();

const rollRandomSeed = (): string => `seed-${Math.floor(100_000 + Math.random() * 900_000)}`;

const deckResponseSchema = v.object({
  cards: v.pipe(
    v.array(
      v.object({
        id: v.number(),
        roleId: v.optional(v.string()),
        roleName: v.string(),
        rolePrintName: v.optional(v.string()),
        powers: v.tuple([v.picklist(POWER_NAMES), v.picklist(POWER_NAMES)]),
        tiles: v.tuple([
          v.picklist(TILE_TYPES),
          v.picklist(TILE_TYPES),
          v.picklist(TILE_TYPES),
          v.picklist(TILE_TYPES),
          v.picklist(TILE_TYPES),
          v.picklist(TILE_TYPES),
        ]),
        roleSpin: v.picklist([0, 1]),
      }),
    ),
    v.length(120),
  ),
});

const fetchOrStoreDeck = async (seedValue: string): Promise<readonly CardDef[] | undefined> => {
  try {
    const res = await fetch(`/api/decks/${encodeURIComponent(seedValue)}`);
    if (!res.ok) return undefined;
    const raw: unknown = await res.json();
    const parsed = v.safeParse(deckResponseSchema, raw);
    return parsed.success ? parsed.output.cards : undefined;
  } catch {
    return undefined;
  }
};

const cycleRotation = (valid: readonly EdgeIdx[], current: EdgeIdx, delta: 1 | -1): EdgeIdx => {
  if (valid.length > 0) {
    const idx = valid.indexOf(current);
    const nextIdx = ((idx === -1 ? 0 : idx + delta) + valid.length) % valid.length;
    return valid[nextIdx]!;
  }
  return toEdgeIdx(current + delta);
};

const formatPhaseBadge = (s: GameState): string => {
  switch (s.phase.kind) {
    case 'setup-goal':
      return 'Setup 1/3 · Choose Goal';
    case 'setup-place':
      return 'Setup 2/3 · Place Starting Card';
    case 'setup-explorer':
      return 'Setup 3/3 · Place Explorer';
    case 'choose-turn-order':
      return `Turn ${s.turn} · Choose Turn Order`;
    case 'move': {
      const m = s.phase.move;
      const targetName = s.players[m.targetPlayerId]!.name;
      return `Turn ${s.turn} · Move ${targetName} (${m.stepsRemaining} left)`;
    }
    case 'choose-void-goal':
      return `Turn ${s.turn} · Void Hit — Keep or Swap Goal?`;
    case 'select-swapped-goal':
      return `Turn ${s.turn} · Choose New Goal`;
    case 'play-card':
      return `Turn ${s.turn} · ${s.phase.isGreedBonus ? 'GREED Bonus Play' : 'Play a Card'}`;
    case 'choose-power':
      return `Turn ${s.turn} · Choose Power`;
    case 'resolve-power':
      return `Turn ${s.turn} · Resolve ${s.phase.pending.power.toUpperCase()}`;
    case 'trim-hand':
      return `Turn ${s.turn} · Trim Hand to ${s.phase.maxHand} Cards`;
    case 'draw-exhausted':
      return `Turn ${s.turn} · Deck Empty!`;
    case 'game-over':
      return 'Game Over';
    default: {
      const exhaustive: never = s.phase;
      return String(exhaustive);
    }
  }
};

export function App(props: { readonly children?: JSX.Element }) {
  const [search, setSearch] = useSearchParams(paths);
  const location = useLocation();
  const navigate = useNavigate();

  const initialConfig = untrack(() => {
    const isBoardRoute = location.pathname === '/';
    const initialSeed = (isBoardRoute ? search.seed : undefined) ?? rollRandomSeed();
    const initialRuleset = resolveRulesetPreset(isBoardRoute ? search.kit : undefined);
    const initialPlayers = buildPlayersFromSearch(
      isBoardRoute
        ? search
        : {
            seed: undefined,
            kit: undefined,
            players: undefined,
            ai: undefined,
            seats: undefined,
            target: undefined,
            speed: undefined,
            goals: undefined,
          },
    );
    const initialTarget =
      (isBoardRoute ? search.target : undefined) ??
      getDefaultTargetPoints(initialPlayers.length, initialRuleset);
    const initialSpeed: AiSpeed = (isBoardRoute ? search.speed : undefined) ?? 'normal';
    const initialGoals = (isBoardRoute ? search.goals : undefined) ?? true;
    return {
      seed: initialSeed,
      ruleset: initialRuleset,
      players: initialPlayers,
      targetPoints: initialTarget,
      speed: initialSpeed,
      goals: initialGoals,
    };
  });

  const [seed, setSeed] = createSignal(initialConfig.seed);
  const [playerConfigs, setPlayerConfigs] = createSignal<readonly PlayerConfig[]>(
    initialConfig.players,
  );
  const [ruleset, setRuleset] = createSignal<RulesetConfig>(initialConfig.ruleset);
  const [state, setState] = createSignal<GameState>(
    createGame({
      seed: initialConfig.seed,
      players: initialConfig.players,
      targetPoints: initialConfig.targetPoints,
      ruleset: initialConfig.ruleset,
    }),
  );
  const [activeConfigKey, setActiveConfigKey] = createSignal(
    getPlaytestConfigKey({
      seed: initialConfig.seed,
      kit: initialConfig.ruleset.id,
      players: initialConfig.players,
      targetPoints: initialConfig.targetPoints,
    }),
  );
  const [history, setHistory] = createSignal<GameState[]>([]);
  const [replayIndex, setReplayIndex] = createSignal<number | null>(null);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [aiSpeed, setAiSpeed] = createSignal<AiSpeed>(initialConfig.speed);
  const [aiThinking, setAiThinking] = createSignal(false);
  const [showSetup, setShowSetup] = createSignal(false);
  const [setupDraftSeed, setSetupDraftSeed] = createSignal(initialConfig.seed);
  const [highlightGoalMatches, setHighlightGoalMatches] = createSignal(initialConfig.goals);
  const [inspectedCard, setInspectedCard] = createSignal<{
    readonly cardId: number;
    readonly subtitle?: string;
  } | null>(null);

  const isLabOpen = createMemo(() => location.pathname === '/lab');
  const isReplayMode = createMemo(() => replayIndex() !== null);
  const displayedState = createMemo<GameState>(() => {
    const idx = replayIndex();
    if (idx === null) return state();
    return history()[idx] ?? state();
  });

  const boardHref = createMemo(() =>
    paths(
      serializePlaytestSearch({
        seed: seed(),
        ruleset: ruleset(),
        players: playerConfigs(),
        targetPoints: state().targetPoints,
        speed: aiSpeed(),
        goals: highlightGoalMatches(),
      }),
    ),
  );

  const labHref = createMemo(() => {
    const activeKit = ruleset().id;
    const altKit = RULESET_PRESETS.find((r) => r.id !== activeKit)?.id ?? RULESET_PRESETS[0]!.id;
    return paths.lab({
      games: 20,
      players: playerConfigs().length,
      ai: inferUniformAiTier(playerConfigs()) ?? 'medium',
      a: activeKit,
      b: altKit,
    });
  });

  // Persist initial seed into SQLite deck store in dev mode
  void fetchOrStoreDeck(initialConfig.seed);

  // Write canonical shareable URL on initial board load when no seed query param was supplied
  createEffect(
    () => location.pathname,
    (pathname) => {
      if (pathname === '/' && !search.seed) {
        setSearch(
          serializePlaytestSearch({
            seed: seed(),
            ruleset: ruleset(),
            players: playerConfigs(),
            targetPoints: state().targetPoints,
            speed: aiSpeed(),
            goals: highlightGoalMatches(),
          }),
          { replace: true },
        );
      }
    },
  );

  // Interactive staging state for multi-click human actions
  const [rawSelectedHandCardId, setSelectedHandCardId] = createSignal<number | null>(null);
  const [selectedSlot, setSelectedSlot] = createSignal<HexCoord | null>(null);
  const [selectedRotation, setSelectedRotation] = createSignal<EdgeIdx>(0);
  const [explorerDraft, setExplorerDraft] = createSignal<{
    readonly pos: TilePos;
    readonly facing: Facing;
  } | null>(null);
  const [selectedBoardKey1, setSelectedBoardKey1] = createSignal<CoordKey | null>(null);
  const [selectedBoardKey2, setSelectedBoardKey2] = createSignal<CoordKey | null>(null);
  const [rotation2, setRotation2] = createSignal<EdgeIdx>(0);
  const [stealthDraft, setStealthDraft] = createSignal<{
    readonly pos: TilePos;
    readonly facing: Facing;
  } | null>(null);

  let aiTurnSeq = 0;
  let aiReqSeq = 0;
  let activeAiController: AbortController | null = null;
  let disposed = false;

  const abortInFlightAi = () => {
    if (activeAiController) {
      activeAiController.abort();
      activeAiController = null;
    }
  };

  const cancelInFlightAi = () => {
    abortInFlightAi();
    setAiThinking(false);
  };

  onCleanup(() => {
    disposed = true;
    abortInFlightAi();
  });

  const cardFaceOverrides = createMemo(() => getCardFacePowerOverrides(displayedState().ruleset));

  const clearDrafts = () => {
    setSelectedSlot(null);
    setSelectedRotation(0);
    setExplorerDraft(null);
    setSelectedBoardKey1(null);
    setSelectedBoardKey2(null);
    setRotation2(0);
    setStealthDraft(null);
    setErrorMsg(null);
  };

  const applyGameConfig = async (cfg: SetupResult, syncUrl: boolean) => {
    cancelInFlightAi();
    setReplayIndex(null);
    const deck = await fetchOrStoreDeck(cfg.seed);
    const nextKey = getPlaytestConfigKey({
      seed: cfg.seed,
      kit: cfg.ruleset.id,
      players: cfg.players,
      targetPoints: cfg.targetPoints,
    });
    setActiveConfigKey(nextKey);
    setSeed(cfg.seed);
    setPlayerConfigs(cfg.players);
    setRuleset(cfg.ruleset);
    aiTurnSeq = 0;
    setHistory([]);
    setState(
      createGame({
        seed: cfg.seed,
        players: cfg.players,
        targetPoints: cfg.targetPoints,
        ruleset: cfg.ruleset,
        deck,
      }),
    );
    setSelectedHandCardId(null);
    clearDrafts();
    setShowSetup(false);

    if (syncUrl) {
      setSearch(
        serializePlaytestSearch({
          seed: cfg.seed,
          ruleset: cfg.ruleset,
          players: cfg.players,
          targetPoints: cfg.targetPoints,
          speed: aiSpeed(),
          goals: highlightGoalMatches(),
        }),
      );
    }
  };

  // Sync URL navigation (shared links, browser back/forward) back into active game state
  createEffect(
    () => ({
      pathname: location.pathname,
      urlSeed: search.seed,
      urlKit: search.kit,
      urlPlayers: search.players,
      urlAi: search.ai,
      urlSeats: search.seats,
      urlTarget: search.target,
      urlSpeed: search.speed,
      urlGoals: search.goals,
    }),
    ({ pathname, urlSeed, urlKit, urlPlayers, urlAi, urlSeats, urlTarget, urlSpeed, urlGoals }) => {
      if (pathname !== '/') return;
      if (urlSpeed && urlSpeed !== aiSpeed()) {
        setAiSpeed(urlSpeed);
      }
      if (urlGoals !== undefined && urlGoals !== highlightGoalMatches()) {
        setHighlightGoalMatches(urlGoals);
      }
      if (!urlSeed) return;

      const resolvedRuleset = resolveRulesetPreset(urlKit);
      const resolvedPlayers = buildPlayersFromSearch({
        seed: urlSeed,
        kit: urlKit,
        players: urlPlayers,
        ai: urlAi,
        seats: urlSeats,
        target: urlTarget,
        speed: urlSpeed,
        goals: urlGoals,
      });
      const resolvedTarget =
        urlTarget ?? getDefaultTargetPoints(resolvedPlayers.length, resolvedRuleset);
      const urlKey = getPlaytestConfigKey({
        seed: urlSeed,
        kit: resolvedRuleset.id,
        players: resolvedPlayers,
        targetPoints: resolvedTarget,
      });

      if (urlKey !== untrack(activeConfigKey)) {
        void applyGameConfig(
          {
            seed: urlSeed,
            players: resolvedPlayers,
            targetPoints: resolvedTarget,
            ruleset: resolvedRuleset,
          },
          false,
        );
      }
    },
  );

  const actingIndex = createMemo(() => getActingPlayerIndex(state()));
  const actingPlayer = createMemo(() => {
    const idx = actingIndex();
    return idx >= 0 ? state().players[idx]! : null;
  });
  const isHumanTurn = createMemo(() => actingPlayer()?.control === 'human');

  const legalActions = createMemo(() => {
    const s = state();
    if (isReplayMode() || s.phase.kind === 'game-over' || !isHumanTurn()) return [];
    return getLegalActions(s);
  });

  const selectedHandCardId = createMemo<number | null>(() => {
    const s = state();
    const actor = actingPlayer();
    const raw = rawSelectedHandCardId();
    if (!actor || actor.control !== 'human') return raw;
    if (raw !== null && actor.hand.includes(raw)) return raw;
    if (
      s.phase.kind === 'setup-place' ||
      s.phase.kind === 'play-card' ||
      (s.phase.kind === 'resolve-power' &&
        (s.phase.pending.power === 'creativity' || s.phase.pending.power === 'lust'))
    ) {
      return actor.hand[0] ?? null;
    }
    return null;
  });

  const dispatch = (action: GameAction) => {
    const curr = state();
    const res = applyAction(curr, action);
    if (!res.ok) {
      setErrorMsg(res.error.message);
      return;
    }
    setReplayIndex(null);
    setHistory((h) => [...h.slice(-(MAX_HISTORY_STEPS - 1)), curr]);
    setState(res.value);
    clearDrafts();
  };

  const handleUndo = () => {
    cancelInFlightAi();
    setReplayIndex(null);
    const h = history();
    if (h.length === 0) return;

    const hasHumans = state().players.some((p) => p.control === 'human');
    if (hasHumans && aiSpeed() !== 'paused') {
      let idx = h.length - 1;
      while (idx > 0) {
        const snap = h[idx]!;
        const actorIdx = getActingPlayerIndex(snap);
        if (actorIdx >= 0 && snap.players[actorIdx]?.control === 'human') {
          break;
        }
        idx -= 1;
      }
      const target = h[idx]!;
      setHistory(h.slice(0, idx));
      setState(target);
      clearDrafts();
      return;
    }

    if (aiSpeed() !== 'paused') {
      setAiSpeed('paused');
    }
    const prev = h[h.length - 1]!;
    setHistory(h.slice(0, -1));
    setState(prev);
    clearDrafts();
  };

  const handleBranchFromReplay = () => {
    const idx = replayIndex();
    if (idx === null) return;
    const h = history();
    const target = h[idx];
    if (!target) {
      setReplayIndex(null);
      return;
    }
    cancelInFlightAi();
    setHistory(h.slice(0, idx));
    setState(target);
    setReplayIndex(null);
    clearDrafts();
    const actorIdx = getActingPlayerIndex(target);
    const actor = actorIdx >= 0 ? target.players[actorIdx] : null;
    if (actor && actor.control !== 'human' && aiSpeed() !== 'paused') {
      setAiSpeed('paused');
    }
  };

  const openNewGameSetup = () => {
    setSetupDraftSeed(rollRandomSeed());
    setShowSetup(true);
  };

  const stepAiOnce = async () => {
    if (aiThinking() || isReplayMode()) return;
    const curr = state();
    const actor = actingPlayer();
    if (!actor || actor.control === 'human' || curr.phase.kind === 'game-over') return;

    const reqId = ++aiReqSeq;
    const controller = new AbortController();
    activeAiController = controller;
    setAiThinking(true);
    setErrorMsg(null);
    const rngSeed = `ui-ai:${curr.seed}:${curr.turn}:${curr.events.length}:${aiTurnSeq++}`;

    try {
      const res = await getAiWorkerClient().chooseAiAction(
        {
          state: curr,
          difficulty: actor.control,
          rngSeed,
        },
        controller.signal,
      );
      if (disposed || controller.signal.aborted || activeAiController !== controller) return;
      if (state() !== curr) return;
      dispatch(res.action);
    } catch (err: unknown) {
      if (disposed || isAbortError(err)) return;
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      if (activeAiController === controller) {
        activeAiController = null;
      }
      if (!disposed && aiReqSeq === reqId) {
        setAiThinking(false);
      }
    }
  };

  const handleCancelAndPauseAi = () => {
    cancelInFlightAi();
    setAiSpeed('paused');
    if (location.pathname === '/') {
      setSearch({ speed: 'paused' }, { replace: true });
    }
  };

  // Automatic AI loop when it's an AI player's turn, not paused, not in replay, and no modal is open
  createEffect(
    () => ({
      curr: state(),
      speed: aiSpeed(),
      actor: actingPlayer(),
      modalOpen: showSetup() || isLabOpen(),
      replaying: isReplayMode(),
    }),
    ({ curr, speed, actor, modalOpen, replaying }) => {
      if (
        modalOpen ||
        replaying ||
        curr.phase.kind === 'game-over' ||
        !actor ||
        actor.control === 'human' ||
        speed === 'paused'
      ) {
        if (modalOpen || replaying || speed === 'paused') {
          abortInFlightAi();
        }
        return undefined;
      }
      const timer = window.setTimeout(() => {
        void stepAiOnce();
      }, SPEED_MS[speed]);
      return () => {
        window.clearTimeout(timer);
      };
    },
  );

  const currentMoveStep = createMemo(() => {
    const s = state();
    if (s.phase.kind !== 'move') return null;
    const mover = s.players[s.phase.move.targetPlayerId];
    if (!mover?.explorer) return null;
    return {
      mover,
      step: stepExplorer(
        s.board,
        s.cardsById,
        mover.explorer,
        getEffectivePlaymatRadius(s.ruleset),
        getEffectivePlaymatRimMode(s.ruleset),
      ),
    };
  });

  const placementInfo = createMemo(() => {
    const s = state();
    if (isReplayMode() || !isHumanTurn())
      return { coords: [] as HexCoord[], validRotationsFor: () => [] as EdgeIdx[] };

    if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
      const cardId = selectedHandCardId();
      if (cardId === null) {
        return { coords: [] as HexCoord[], validRotationsFor: () => [] as EdgeIdx[] };
      }
      const matching = legalActions().filter(
        (a): a is Extract<GameAction, { type: 'setup-place' | 'play-card' }> =>
          (a.type === 'setup-place' || a.type === 'play-card') && a.cardId === cardId,
      );
      const coordMap = new Map<CoordKey, HexCoord>();
      const rotMap = new Map<CoordKey, EdgeIdx[]>();
      for (const a of matching) {
        const k = coordKey(a.coord);
        coordMap.set(k, a.coord);
        const list = rotMap.get(k) ?? [];
        if (!list.includes(a.rotation)) list.push(a.rotation);
        rotMap.set(k, list);
      }
      return {
        coords: Array.from(coordMap.values()),
        validRotationsFor: (c: HexCoord) => rotMap.get(coordKey(c)) ?? [],
      };
    }

    if (s.phase.kind === 'resolve-power' && s.phase.pending.power === 'brawn') {
      const fromKey = selectedBoardKey1();
      if (!fromKey) {
        return { coords: [] as HexCoord[], validRotationsFor: () => [] as EdgeIdx[] };
      }
      const matching = legalActions().filter(
        (a): a is Extract<GameAction, { type: 'power-brawn' }> =>
          a.type === 'power-brawn' && a.fromKey === fromKey,
      );
      const coordMap = new Map<CoordKey, HexCoord>();
      const rotMap = new Map<CoordKey, EdgeIdx[]>();
      for (const a of matching) {
        const k = coordKey(a.toCoord);
        coordMap.set(k, a.toCoord);
        const list = rotMap.get(k) ?? [];
        if (!list.includes(a.rotation)) list.push(a.rotation);
        rotMap.set(k, list);
      }
      return {
        coords: Array.from(coordMap.values()),
        validRotationsFor: (c: HexCoord) => rotMap.get(coordKey(c)) ?? [],
      };
    }

    return { coords: [] as HexCoord[], validRotationsFor: () => [] as EdgeIdx[] };
  });

  const stagedBoardCardRotations = createMemo<EdgeIdx[]>(() => {
    const s = state();
    const k = selectedBoardKey1();
    if (!isHumanTurn() || s.phase.kind !== 'resolve-power' || !k) return [];
    const power = s.phase.pending.power;
    if (power === 'logic') {
      return legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-logic' }> =>
            a.type === 'power-logic' && a.cardKey === k,
        )
        .map((a) => a.rotation);
    }
    if (power === 'creativity') {
      const handId = selectedHandCardId();
      if (handId === null) return [];
      return legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && a.targetKey === k && a.handCardId === handId,
        )
        .map((a) => a.rotation);
    }
    return [];
  });

  const stagedDeviancePairs = createMemo<readonly { rotA: EdgeIdx; rotB: EdgeIdx }[]>(() => {
    const s = state();
    const kA = selectedBoardKey1();
    const kB = selectedBoardKey2();
    if (
      !isHumanTurn() ||
      s.phase.kind !== 'resolve-power' ||
      s.phase.pending.power !== 'deviance' ||
      !kA ||
      !kB
    ) {
      return [];
    }
    const pairs: { rotA: EdgeIdx; rotB: EdgeIdx }[] = [];
    for (const a of legalActions()) {
      if (a.type !== 'power-deviance') continue;
      if (a.keyA === kA && a.keyB === kB) {
        pairs.push({ rotA: a.rotationA, rotB: a.rotationB });
      } else if (a.keyA === kB && a.keyB === kA) {
        pairs.push({ rotA: a.rotationB, rotB: a.rotationA });
      }
    }
    return pairs;
  });

  const targetableBoardKeys = createMemo(() => {
    const s = state();
    const keys = new Set<CoordKey>();
    if (isReplayMode() || !isHumanTurn() || s.phase.kind !== 'resolve-power') return keys;
    const acts = legalActions();
    for (const a of acts) {
      if (a.type === 'power-logic') keys.add(a.cardKey);
      else if (a.type === 'power-brawn') keys.add(a.fromKey);
      else if (a.type === 'power-deviance') {
        keys.add(a.keyA);
        keys.add(a.keyB);
      } else if (a.type === 'power-creativity') {
        if (selectedHandCardId() === null || a.handCardId === selectedHandCardId()) {
          keys.add(a.targetKey);
        }
      } else if (a.type === 'power-know-how') keys.add(a.cardKey);
    }
    return keys;
  });

  const selectedBoardKeys = createMemo(() => {
    const keys = new Set<CoordKey>();
    if (isReplayMode()) return keys;
    if (selectedBoardKey1()) keys.add(selectedBoardKey1()!);
    if (selectedBoardKey2()) keys.add(selectedBoardKey2()!);
    return keys;
  });

  const dimmedBoardKeys = createMemo(() => {
    const s = state();
    const keys = new Set<CoordKey>();
    if (isReplayMode() || !isHumanTurn() || s.phase.kind !== 'resolve-power') return keys;
    const p = s.phase.pending.power;
    if ((p === 'logic' || p === 'creativity') && selectedBoardKey1()) {
      keys.add(selectedBoardKey1()!);
    } else if (p === 'brawn' && selectedBoardKey1() && selectedSlot()) {
      keys.add(selectedBoardKey1()!);
    } else if (p === 'deviance' && selectedBoardKey1() && selectedBoardKey2()) {
      keys.add(selectedBoardKey1()!);
      keys.add(selectedBoardKey2()!);
    }
    return keys;
  });

  const tileHighlights = createMemo<TileHighlight[]>(() => {
    const s = state();
    if (isReplayMode() || !isHumanTurn()) return [];

    if (s.phase.kind === 'setup-explorer') {
      return getAllBoardTiles(s.board, s.cardsById).map((pos) => ({
        pos,
        kind: 'explorer-start' as const,
        onSelect: () => {
          const curr = explorerDraft();
          if (curr && tilePosEqual(curr.pos, pos)) {
            setExplorerDraft({ pos, facing: flipFacing(curr.facing) });
          } else {
            setExplorerDraft({ pos, facing: 'out' });
          }
        },
      }));
    }

    if (s.phase.kind === 'move') {
      const moveInfo = currentMoveStep();
      const explorer = moveInfo?.mover.explorer;
      if (!moveInfo || !explorer) return [];
      const { step } = moveInfo;
      if (step.kind === 'choice') {
        return step.options.map((opt, idx) => ({
          pos: opt.next.pos,
          kind: 'branch' as const,
          label: idx === 0 ? 'A' : 'B',
          onSelect: () => dispatch({ type: 'step-move', branch: opt.branch }),
        }));
      }
      if (step.kind === 'move') {
        return [
          {
            pos: step.next.pos,
            kind: 'next-step' as const,
            label: '→',
            onSelect: () => dispatch({ type: 'step-move' }),
          },
        ];
      }
      if (step.kind === 'dead-end') {
        return [
          {
            pos: explorer.pos,
            kind: 'dead-end' as const,
            label: '↺',
            onSelect: () => dispatch({ type: 'step-move' }),
          },
        ];
      }
      if (step.kind === 'void') {
        return [
          {
            pos: explorer.pos,
            kind: 'void' as const,
            label: '✦',
            onSelect: () => dispatch({ type: 'step-move' }),
          },
        ];
      }
    }

    if (s.phase.kind === 'resolve-power' && s.phase.pending.power === 'stealth') {
      const active = s.players[s.activePlayerIndex];
      if (!active?.explorer) return [];
      return getStealthShortcuts(s.board, s.cardsById, active.explorer.pos, {
        allowRevisitCard: s.ruleset.stealthAllowRevisitCard,
      }).map((sc) => ({
        pos: sc.dest,
        kind: 'stealth' as const,
        onSelect: () => {
          const curr = stealthDraft();
          if (curr && tilePosEqual(curr.pos, sc.dest)) {
            setStealthDraft({ pos: sc.dest, facing: flipFacing(curr.facing) });
          } else {
            setStealthDraft({ pos: sc.dest, facing: 'out' });
          }
        },
      }));
    }

    return [];
  });

  const placementPreviews = createMemo<readonly PlacementPreview[]>(() => {
    const s = state();
    if (isReplayMode() || !isHumanTurn()) return [];

    if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
      const slot = selectedSlot();
      const cardId = selectedHandCardId();
      if (!slot || cardId === null) return [];
      return [{ cardId, coord: slot, rotation: selectedRotation() }];
    }

    if (s.phase.kind === 'resolve-power') {
      const power = s.phase.pending.power;
      if (power === 'brawn') {
        const slot = selectedSlot();
        const fromKey = selectedBoardKey1();
        const placed = fromKey ? s.board[fromKey] : undefined;
        if (!slot || !placed) return [];
        return [{ cardId: placed.cardId, coord: slot, rotation: selectedRotation() }];
      }
      if (power === 'logic') {
        const key = selectedBoardKey1();
        const placed = key ? s.board[key] : undefined;
        if (!placed) return [];
        return [{ cardId: placed.cardId, coord: placed.coord, rotation: selectedRotation() }];
      }
      if (power === 'creativity') {
        const key = selectedBoardKey1();
        const handId = selectedHandCardId();
        const placed = key ? s.board[key] : undefined;
        if (!placed || handId === null) return [];
        return [{ cardId: handId, coord: placed.coord, rotation: selectedRotation() }];
      }
      if (power === 'deviance') {
        const kA = selectedBoardKey1();
        const kB = selectedBoardKey2();
        const cardA = kA ? s.board[kA] : undefined;
        const cardB = kB ? s.board[kB] : undefined;
        if (!cardA || !cardB) return [];
        return [
          { cardId: cardB.cardId, coord: cardA.coord, rotation: selectedRotation() },
          { cardId: cardA.cardId, coord: cardB.coord, rotation: rotation2() },
        ];
      }
    }

    return [];
  });

  const rotatePreview = (delta: 1 | -1) => {
    const s = state();
    if (
      s.phase.kind === 'resolve-power' &&
      (s.phase.pending.power === 'logic' || s.phase.pending.power === 'creativity')
    ) {
      setSelectedRotation(cycleRotation(stagedBoardCardRotations(), selectedRotation(), delta));
      return;
    }
    const slot = selectedSlot();
    const valid = slot ? placementInfo().validRotationsFor(slot) : [];
    setSelectedRotation(cycleRotation(valid, selectedRotation(), delta));
  };

  const rotateDevianceCard = (which: 'A' | 'B', delta: 1 | -1) => {
    const pairs = stagedDeviancePairs();
    if (pairs.length === 0) return;
    if (which === 'A') {
      const currB = rotation2();
      const sameB = Array.from(new Set(pairs.filter((p) => p.rotB === currB).map((p) => p.rotA)));
      if (sameB.length > 1) {
        setSelectedRotation(cycleRotation(sameB, selectedRotation(), delta));
        return;
      }
      const allA = Array.from(new Set(pairs.map((p) => p.rotA)));
      const nextA = cycleRotation(allA, selectedRotation(), delta);
      const match = pairs.find((p) => p.rotA === nextA) ?? pairs[0]!;
      setSelectedRotation(match.rotA);
      setRotation2(match.rotB);
    } else {
      const currA = selectedRotation();
      const sameA = Array.from(new Set(pairs.filter((p) => p.rotA === currA).map((p) => p.rotB)));
      if (sameA.length > 1) {
        setRotation2(cycleRotation(sameA, rotation2(), delta));
        return;
      }
      const allB = Array.from(new Set(pairs.map((p) => p.rotB)));
      const nextB = cycleRotation(allB, rotation2(), delta);
      const match = pairs.find((p) => p.rotB === nextB) ?? pairs[0]!;
      setSelectedRotation(match.rotA);
      setRotation2(match.rotB);
    }
  };

  const handleSelectSlot = (coord: HexCoord) => {
    setSelectedSlot(coord);
    const valid = placementInfo().validRotationsFor(coord);
    if (valid.length > 0) {
      setSelectedRotation(valid[0]!);
    }
  };

  const handleSelectBoardCard = (key: CoordKey) => {
    const s = state();
    if (s.phase.kind !== 'resolve-power') return;
    const power = s.phase.pending.power;

    if (power === 'know-how') {
      dispatch({ type: 'power-know-how', cardKey: key });
      return;
    }
    if (power === 'logic') {
      setSelectedBoardKey1(key);
      const validRots = legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-logic' }> =>
            a.type === 'power-logic' && a.cardKey === key,
        )
        .map((a) => a.rotation);
      if (validRots.length > 0) setSelectedRotation(validRots[0]!);
      return;
    }
    if (power === 'brawn') {
      setSelectedBoardKey1(key);
      setSelectedSlot(null);
      return;
    }
    if (power === 'creativity') {
      setSelectedBoardKey1(key);
      const handId = selectedHandCardId();
      const validRots = legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && a.targetKey === key && a.handCardId === handId,
        )
        .map((a) => a.rotation);
      if (validRots.length > 0) setSelectedRotation(validRots[0]!);
      return;
    }
    if (power === 'deviance') {
      if (!selectedBoardKey1() || selectedBoardKey1() === key) {
        setSelectedBoardKey1(key);
        setSelectedBoardKey2(null);
      } else {
        setSelectedBoardKey2(key);
        const kA = selectedBoardKey1()!;
        const match = legalActions().find(
          (a): a is Extract<GameAction, { type: 'power-deviance' }> =>
            a.type === 'power-deviance' &&
            ((a.keyA === kA && a.keyB === key) || (a.keyA === key && a.keyB === kA)),
        );
        if (match) {
          setSelectedRotation(match.keyA === kA ? match.rotationA : match.rotationB);
          setRotation2(match.keyA === kA ? match.rotationB : match.rotationA);
        }
      }
    }
  };

  const handleSelectHandCard = (cardId: number) => {
    const s = state();
    if (isHumanTurn() && s.phase.kind === 'setup-goal') {
      dispatch({ type: 'setup-goal', cardId });
      return;
    }
    if (
      isHumanTurn() &&
      s.phase.kind === 'resolve-power' &&
      s.phase.pending.power === 'philosophy'
    ) {
      dispatch({ type: 'power-philosophy', newGoalCardId: cardId });
      return;
    }
    setSelectedHandCardId(cardId);
    const slot = selectedSlot();
    if (slot && (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card')) {
      const rots = legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'setup-place' | 'play-card' }> =>
            (a.type === 'setup-place' || a.type === 'play-card') &&
            a.cardId === cardId &&
            a.coord.q === slot.q &&
            a.coord.r === slot.r,
        )
        .map((a) => a.rotation);
      if (rots.length > 0) {
        setSelectedRotation(rots[0]!);
      } else {
        setSelectedSlot(null);
      }
    } else if (
      s.phase.kind === 'resolve-power' &&
      s.phase.pending.power === 'creativity' &&
      selectedBoardKey1()
    ) {
      const key = selectedBoardKey1()!;
      const rots = legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && a.handCardId === cardId && a.targetKey === key,
        )
        .map((a) => a.rotation);
      if (rots.length > 0) {
        setSelectedRotation(rots[0]!);
      } else {
        setSelectedBoardKey1(null);
      }
    } else {
      setSelectedSlot(null);
    }
  };

  const confirmStagedPreview = () => {
    const s = state();
    if (!isHumanTurn()) return;

    if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
      const slot = selectedSlot();
      const cardId = selectedHandCardId();
      if (!slot || cardId === null) return;
      dispatch({
        type: s.phase.kind === 'setup-place' ? 'setup-place' : 'play-card',
        cardId,
        coord: slot,
        rotation: selectedRotation(),
      });
      return;
    }

    if (s.phase.kind === 'resolve-power') {
      const power = s.phase.pending.power;
      if (power === 'brawn' && selectedBoardKey1() && selectedSlot()) {
        dispatch({
          type: 'power-brawn',
          fromKey: selectedBoardKey1()!,
          toCoord: selectedSlot()!,
          rotation: selectedRotation(),
        });
      } else if (power === 'logic' && selectedBoardKey1()) {
        dispatch({
          type: 'power-logic',
          cardKey: selectedBoardKey1()!,
          rotation: selectedRotation(),
        });
      } else if (power === 'creativity' && selectedHandCardId() !== null && selectedBoardKey1()) {
        dispatch({
          type: 'power-creativity',
          handCardId: selectedHandCardId()!,
          targetKey: selectedBoardKey1()!,
          rotation: selectedRotation(),
        });
      } else if (power === 'deviance' && selectedBoardKey1() && selectedBoardKey2()) {
        dispatch({
          type: 'power-deviance',
          keyA: selectedBoardKey1()!,
          keyB: selectedBoardKey2()!,
          rotationA: selectedRotation(),
          rotationB: rotation2(),
        });
      }
    }
  };

  const handleGlobalKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      if (inspectedCard() !== null) {
        setInspectedCard(null);
        return;
      }
      if (showSetup()) {
        setShowSetup(false);
        return;
      }
      if (isLabOpen()) {
        navigate(boardHref());
        return;
      }
      if (isReplayMode()) {
        setReplayIndex(null);
        return;
      }
      clearDrafts();
      return;
    }

    if (showSetup() || isLabOpen() || inspectedCard() !== null || isReplayMode()) return;
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
    const s = state();
    if (!isHumanTurn()) return;

    if (e.code === 'Space' && s.phase.kind === 'move') {
      const acts = legalActions();
      if (acts.length === 1) {
        e.preventDefault();
        dispatch(acts[0]!);
      }
      return;
    }

    const hasRotatableDraft =
      selectedSlot() !== null ||
      (s.phase.kind === 'resolve-power' &&
        (s.phase.pending.power === 'logic' || s.phase.pending.power === 'creativity') &&
        selectedBoardKey1() !== null);

    if ((e.key === 'e' || e.key === 'E' || e.key === 'r' || e.key === 'R') && hasRotatableDraft) {
      e.preventDefault();
      rotatePreview(1);
    } else if ((e.key === 'q' || e.key === 'Q') && hasRotatableDraft) {
      e.preventDefault();
      rotatePreview(-1);
    } else if (e.key === 'Enter' && placementPreviews().length > 0) {
      e.preventDefault();
      confirmStagedPreview();
    }
  };

  createEffect(
    () => true,
    () => {
      window.addEventListener('keydown', handleGlobalKeyDown);
      return () => window.removeEventListener('keydown', handleGlobalKeyDown);
    },
  );

  const goalFilter = createMemo<readonly [PowerName, PowerName] | null>(() => {
    if (!highlightGoalMatches()) return null;
    const s = displayedState();
    const p =
      !isReplayMode() && isHumanTurn()
        ? actingPlayer()
        : (s.players.find((pl) => pl.control === 'human') ?? s.players[0]);
    if (!p || p.goalCardId === null) return null;
    return s.cardsById[p.goalCardId]!.powers;
  });

  const phaseBadgeText = createMemo(() => formatPhaseBadge(displayedState()));

  const dockPlayer = createMemo(() => {
    const s = displayedState();
    if (!isReplayMode() && isHumanTurn() && actingPlayer()) return actingPlayer()!;
    const firstHuman = s.players.find((p) => p.control === 'human');
    return firstHuman ?? s.players[s.activePlayerIndex]!;
  });

  return (
    <BoardReturnHrefContext value={boardHref}>
      <div class={styles.appShell}>
        {/* Top Bar */}
        <header class={styles.topBar}>
          <div class={styles.brandGroup}>
            <h1 class={styles.brandTitle}>
              <a href={boardHref()}>Labyrinth Life</a>
            </h1>
            <span class={styles.phasePill}>{phaseBadgeText()}</span>
            <Show when={isReplayMode()}>
              <span class={`${styles.phasePill} ${styles.isWarning}`}>Replay</span>
            </Show>
            <Show when={displayedState().ruleset.infinitePlaymat}>
              <span class={`${styles.phasePill} ${styles.isPlaymat}`}>Infinite Play Mat</span>
            </Show>
            <Show when={displayedState().suddenDeath}>
              <span class={`${styles.phasePill} ${styles.isWarning}`}>Sudden Death</span>
            </Show>
          </div>

          <div class={styles.topControls}>
            <span class={styles.deckPill} title="Draw pile / Discard pile / Cards in maze">
              Deck {displayedState().drawPile.length} · Board{' '}
              {Object.keys(displayedState().board).length} · Discard{' '}
              {displayedState().discardPile.length}
            </span>

            <label class={styles.speedControl} for="top-ai-speed">
              <span>AI</span>
              <select
                id="top-ai-speed"
                name="aiSpeed"
                value={aiSpeed()}
                onChange={(e) => {
                  const next = parseAiSpeed(e.currentTarget.value, aiSpeed());
                  setAiSpeed(next);
                  if (location.pathname === '/') {
                    setSearch({ speed: next === 'normal' ? undefined : next }, { replace: true });
                  }
                }}
              >
                <option value="fast">Fast</option>
                <option value="normal">Normal</option>
                <option value="slow">Slow</option>
                <option value="paused">Paused</option>
              </select>
            </label>

            <Show when={!isReplayMode() && !isHumanTurn() && state().phase.kind !== 'game-over'}>
              <button
                type="button"
                class={ui.btnSecondary}
                disabled={aiThinking()}
                onClick={() => {
                  void stepAiOnce();
                }}
              >
                {aiThinking() ? 'Thinking…' : 'Step AI'}
              </button>
            </Show>

            <label class={styles.toggleChip} for="top-highlight-goals">
              <input
                id="top-highlight-goals"
                name="highlightGoalMatches"
                type="checkbox"
                checked={highlightGoalMatches()}
                onChange={(e) => {
                  const next = e.currentTarget.checked;
                  setHighlightGoalMatches(next);
                  if (location.pathname === '/') {
                    setSearch({ goals: next ? undefined : false }, { replace: true });
                  }
                }}
              />
              <span>Highlight Goal Matches</span>
            </label>

            <button
              type="button"
              class={ui.btnSecondary}
              disabled={history().length === 0}
              onClick={handleUndo}
            >
              Undo
            </button>
            <a href={labHref()} class={ui.btnSecondary}>
              Balance Lab
            </a>
            <button type="button" class={ui.btnPrimary} onClick={openNewGameSetup}>
              New Game
            </button>
          </div>
        </header>

        {/* Main Split: Infinite Hex SVG Board + Scorekeeper Sidebar */}
        <div class={styles.workspaceGrid}>
          <main class={styles.boardColumn}>
            <HexBoard
              state={displayedState()}
              placementSlots={isReplayMode() ? [] : placementInfo().coords}
              previews={isReplayMode() ? [] : placementPreviews()}
              onSelectSlot={handleSelectSlot}
              targetableCardKeys={isReplayMode() ? EMPTY_COORD_KEYS : targetableBoardKeys()}
              selectedCardKeys={isReplayMode() ? EMPTY_COORD_KEYS : selectedBoardKeys()}
              dimmedCardKeys={isReplayMode() ? EMPTY_COORD_KEYS : dimmedBoardKeys()}
              onSelectBoardCard={handleSelectBoardCard}
              onInspectBoardCard={(cardId, coord) =>
                setInspectedCard({
                  cardId,
                  subtitle: `Board card at (${coord.q}, ${coord.r})`,
                })
              }
              tileHighlights={isReplayMode() ? [] : tileHighlights()}
              selectedExplorerStart={isReplayMode() ? null : (explorerDraft() ?? stealthDraft())}
              goalPowerFilter={goalFilter()}
              cardTitleOverrides={cardFaceOverrides().titleOverrides}
              cardBlurbOverrides={cardFaceOverrides().blurbOverrides}
            />

            <ActionBar
              state={displayedState()}
              actingPlayer={actingPlayer()}
              isHumanTurn={isHumanTurn()}
              errorMsg={errorMsg()}
              aiSpeed={aiSpeed()}
              aiThinking={aiThinking()}
              replayIndex={replayIndex()}
              historyLength={history().length}
              legalActions={legalActions()}
              currentMoveStep={currentMoveStep()}
              selectedHandCardId={selectedHandCardId()}
              selectedSlot={selectedSlot()}
              selectedRotation={selectedRotation()}
              explorerDraft={explorerDraft()}
              selectedBoardKey1={selectedBoardKey1()}
              selectedBoardKey2={selectedBoardKey2()}
              stealthDraft={stealthDraft()}
              onDispatch={dispatch}
              onOpenNewGame={openNewGameSetup}
              onStepAi={() => {
                void stepAiOnce();
              }}
              onCancelAndPauseAi={handleCancelAndPauseAi}
              onRotatePreview={rotatePreview}
              onRotateDevianceCard={rotateDevianceCard}
              onConfirmStagedPreview={confirmStagedPreview}
              onSetExplorerDraft={setExplorerDraft}
              onSetStealthDraft={setStealthDraft}
              onExitReplay={() => setReplayIndex(null)}
              onBranchFromReplay={handleBranchFromReplay}
            />

            <HandDock
              player={dockPlayer()}
              state={displayedState()}
              selectedHandCardId={selectedHandCardId()}
              isReplayMode={isReplayMode()}
              titleOverrides={cardFaceOverrides().titleOverrides}
              blurbOverrides={cardFaceOverrides().blurbOverrides}
              onSelectHandCard={handleSelectHandCard}
              onInspectCard={(cardId, subtitle) => setInspectedCard({ cardId, subtitle })}
            />
          </main>

          <ScorekeeperSidebar
            state={displayedState()}
            historyLength={history().length}
            replayIndex={replayIndex()}
            onSetReplayIndex={setReplayIndex}
            onInspectGoalCard={(cardId, ownerName) =>
              setInspectedCard({ cardId, subtitle: `${ownerName}'s Goal card` })
            }
          />
        </div>

        {/* Inspect Goal / Board Card Popover */}
        <Show when={inspectedCard()}>
          {(inspected) => {
            const card = () => displayedState().cardsById[inspected().cardId];
            return (
              <Show when={card()}>
                {(c) => (
                  <InspectCardModal
                    card={c()}
                    ruleset={displayedState().ruleset}
                    subtitle={inspected().subtitle}
                    titleOverrides={cardFaceOverrides().titleOverrides}
                    blurbOverrides={cardFaceOverrides().blurbOverrides}
                    onClose={() => setInspectedCard(null)}
                  />
                )}
              </Show>
            );
          }}
        </Show>

        <Show when={showSetup()}>
          <SetupModal
            initialPlayers={playerConfigs()}
            initialTarget={state().targetPoints}
            initialSeed={setupDraftSeed()}
            initialRuleset={ruleset()}
            onCancel={() => setShowSetup(false)}
            onStart={(cfg) => {
              void applyGameConfig(cfg, true);
            }}
          />
        </Show>

        {/* Active child route overlay (e.g. /lab -> BalanceLabModal) */}
        {props.children}
      </div>
    </BoardReturnHrefContext>
  );
}
