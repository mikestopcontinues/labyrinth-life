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
  POWER_META,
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
import { CardSvg, PowerPill, SeatDot } from '@labyrinth-life/ui';
import { useLocation, useNavigate, useSearchParams } from '@solidjs/router';
import type { JSX } from '@solidjs/web';
import { createEffect, createMemo, createSignal, For, onCleanup, Show, untrack } from 'solid-js';
import * as v from 'valibot';
import styles from './App.module.css';
import { HexBoard, type PlacementPreview, type TileHighlight } from './components/HexBoard';
import { SetupModal, type SetupResult } from './components/SetupModal';
import ui from './components/ui.module.css';
import { BoardReturnHrefContext, paths } from './router';
import {
  getActivePowerCopy,
  getCardFacePowerOverrides,
  getPowerPillLabel,
} from './rulesetCardCopy';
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

const pluralSteps = (n: number): string => `${n} ${n === 1 ? 'step' : 'steps'}`;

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
      hadSeedInUrl: isBoardRoute && Boolean(search.seed),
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
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [aiSpeed, setAiSpeed] = createSignal<AiSpeed>(initialConfig.speed);
  const [aiThinking, setAiThinking] = createSignal(false);
  const [showSetup, setShowSetup] = createSignal(false);
  const [setupDraftSeed, setSetupDraftSeed] = createSignal(initialConfig.seed);
  const [highlightGoalMatches, setHighlightGoalMatches] = createSignal(initialConfig.goals);
  const [inspectedCardId, setInspectedCardId] = createSignal<number | null>(null);

  const isLabOpen = createMemo(() => location.pathname === '/lab');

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
  const [explorerDraft, setExplorerDraft] = createSignal<{ pos: TilePos; facing: Facing } | null>(
    null,
  );
  const [selectedBoardKey1, setSelectedBoardKey1] = createSignal<CoordKey | null>(null);
  const [selectedBoardKey2, setSelectedBoardKey2] = createSignal<CoordKey | null>(null);
  const [rotation2, setRotation2] = createSignal<EdgeIdx>(0);
  const [stealthDraft, setStealthDraft] = createSignal<{ pos: TilePos; facing: Facing } | null>(
    null,
  );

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

  const cardFaceOverrides = createMemo(() => getCardFacePowerOverrides(state().ruleset));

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

  const gameOverPhase = createMemo(() => {
    const phase = state().phase;
    return phase.kind === 'game-over' ? phase : null;
  });

  const movePhase = createMemo(() => {
    const phase = state().phase;
    return phase.kind === 'move' ? phase : null;
  });

  const resolvePowerPhase = createMemo(() => {
    const phase = state().phase;
    return phase.kind === 'resolve-power' ? phase : null;
  });

  const legalActions = createMemo(() => {
    const s = state();
    if (s.phase.kind === 'game-over' || !isHumanTurn()) return [];
    return getLegalActions(s);
  });

  const stepMoveActions = createMemo(() =>
    legalActions().filter(
      (a): a is Extract<GameAction, { type: 'step-move' }> => a.type === 'step-move',
    ),
  );

  const choosePowerActions = createMemo(() =>
    legalActions().filter(
      (a): a is Extract<GameAction, { type: 'choose-power' }> => a.type === 'choose-power',
    ),
  );

  const curiosityActions = createMemo(() =>
    legalActions().filter(
      (a): a is Extract<GameAction, { type: 'power-curiosity' }> => a.type === 'power-curiosity',
    ),
  );

  const charmOrCommandActions = createMemo(() =>
    legalActions().filter(
      (a): a is Extract<GameAction, { type: 'power-charm' | 'power-command' }> =>
        a.type === 'power-charm' || a.type === 'power-command',
    ),
  );

  const faithOrWitActions = createMemo(() =>
    legalActions().filter(
      (a): a is Extract<GameAction, { type: 'power-faith' | 'power-wit' }> =>
        a.type === 'power-faith' || a.type === 'power-wit',
    ),
  );

  const exhaustionActions = createMemo(() =>
    legalActions().filter(
      (a): a is Extract<GameAction, { type: 'choose-exhaustion' }> =>
        a.type === 'choose-exhaustion',
    ),
  );

  const hasSanctuaryActions = createMemo(() =>
    legalActions().some((a) => a.type === 'power-sanctuary'),
  );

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
    setHistory((h) => [...h.slice(-80), curr]);
    setState(res.value);
    clearDrafts();
  };

  const handleUndo = () => {
    cancelInFlightAi();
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

  const openNewGameSetup = () => {
    setSetupDraftSeed(rollRandomSeed());
    setShowSetup(true);
  };

  const stepAiOnce = async () => {
    if (aiThinking()) return;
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
      // Guard against stale state if human undid or started a new game concurrently.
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

  // Automatic AI loop when it's an AI player's turn, not paused, and no modal is open
  createEffect(
    () => ({
      curr: state(),
      speed: aiSpeed(),
      actor: actingPlayer(),
      modalOpen: showSetup() || isLabOpen(),
    }),
    ({ curr, speed, actor, modalOpen }) => {
      if (
        modalOpen ||
        curr.phase.kind === 'game-over' ||
        !actor ||
        actor.control === 'human' ||
        speed === 'paused'
      ) {
        if (modalOpen || speed === 'paused') {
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
    if (!isHumanTurn())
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
    if (!isHumanTurn() || s.phase.kind !== 'resolve-power') return keys;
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
    if (selectedBoardKey1()) keys.add(selectedBoardKey1()!);
    if (selectedBoardKey2()) keys.add(selectedBoardKey2()!);
    return keys;
  });

  const dimmedBoardKeys = createMemo(() => {
    const s = state();
    const keys = new Set<CoordKey>();
    if (!isHumanTurn() || s.phase.kind !== 'resolve-power') return keys;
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
    if (!isHumanTurn()) return [];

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
    if (!isHumanTurn()) return [];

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
      if (inspectedCardId() !== null) {
        setInspectedCardId(null);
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
      clearDrafts();
      return;
    }

    if (showSetup() || isLabOpen() || inspectedCardId() !== null) return;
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
    const p = isHumanTurn() ? actingPlayer() : state().players[0];
    if (!p || p.goalCardId === null) return null;
    return state().cardsById[p.goalCardId]!.powers;
  });

  const phaseBadgeText = createMemo(() => {
    const s = state();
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
  });

  const dockPlayer = createMemo(() => {
    const s = state();
    if (isHumanTurn() && actingPlayer()) return actingPlayer()!;
    const firstHuman = s.players.find((p) => p.control === 'human');
    return firstHuman ?? s.players[s.activePlayerIndex]!;
  });

  const onlyFizzle = createMemo(() => {
    const acts = legalActions();
    return acts.length === 1 && acts[0]!.type === 'power-fizzle';
  });

  const charmHasMultipleFacings = createMemo(() => {
    const acts = legalActions();
    const seen = new Set<number>();
    for (const a of acts) {
      if (a.type === 'power-charm') {
        if (seen.has(a.targetPlayerId)) return true;
        seen.add(a.targetPlayerId);
      }
    }
    return false;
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
            <Show when={state().ruleset.infinitePlaymat}>
              <span class={`${styles.phasePill} ${styles.isPlaymat}`}>Infinite Play Mat</span>
            </Show>
            <Show when={state().suddenDeath}>
              <span class={`${styles.phasePill} ${styles.isWarning}`}>Sudden Death</span>
            </Show>
          </div>

          <div class={styles.topControls}>
            <span class={styles.deckPill} title="Draw pile / Discard pile / Cards in maze">
              Deck {state().drawPile.length} · Board {Object.keys(state().board).length} · Discard{' '}
              {state().discardPile.length}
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

            <Show when={!isHumanTurn() && state().phase.kind !== 'game-over'}>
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
              state={state()}
              placementSlots={placementInfo().coords}
              previews={placementPreviews()}
              onSelectSlot={handleSelectSlot}
              targetableCardKeys={targetableBoardKeys()}
              selectedCardKeys={selectedBoardKeys()}
              dimmedCardKeys={dimmedBoardKeys()}
              onSelectBoardCard={handleSelectBoardCard}
              tileHighlights={tileHighlights()}
              selectedExplorerStart={explorerDraft() ?? stealthDraft()}
              goalPowerFilter={goalFilter()}
              cardTitleOverrides={cardFaceOverrides().titleOverrides}
              cardBlurbOverrides={cardFaceOverrides().blurbOverrides}
            />

            {/* Contextual Action Prompt Bar */}
            <div class={styles.actionBar}>
              <Show when={errorMsg()}>{(msg) => <div class={styles.errorToast}>{msg()}</div>}</Show>

              <Show when={gameOverPhase()}>
                {(over) => (
                  <div class={`${styles.actionPrompt} ${styles.isVictory}`}>
                    <strong>{over().reason}</strong>
                    <button type="button" class={ui.btnPrimary} onClick={openNewGameSetup}>
                      Play Again
                    </button>
                  </div>
                )}
              </Show>

              <Show when={state().phase.kind !== 'game-over' && !isHumanTurn()}>
                <div class={styles.actionPrompt}>
                  <SeatDot color={actingPlayer()?.color} />
                  <Show when={aiThinking()}>
                    <span class={styles.thinkingPulse} aria-hidden="true" />
                  </Show>
                  <span>
                    <strong>{actingPlayer()?.name}</strong> ({actingPlayer()?.control.toUpperCase()}{' '}
                    AI){' '}
                    {aiThinking()
                      ? 'is thinking in worker…'
                      : aiSpeed() === 'paused'
                        ? 'is paused.'
                        : 'is ready…'}
                  </span>
                  <Show
                    when={aiThinking()}
                    fallback={
                      <button
                        type="button"
                        class={ui.btnSecondary}
                        onClick={() => {
                          void stepAiOnce();
                        }}
                      >
                        Step Now
                      </button>
                    }
                  >
                    <button type="button" class={ui.btnSecondary} onClick={handleCancelAndPauseAi}>
                      Cancel &amp; Pause
                    </button>
                  </Show>
                </div>
              </Show>

              <Show when={isHumanTurn()}>
                <div class={styles.actionPrompt}>
                  <SeatDot color={actingPlayer()?.color} />
                  <strong>{actingPlayer()?.name}:</strong>

                  {/* CHOOSE TURN ORDER */}
                  <Show when={state().phase.kind === 'choose-turn-order'}>
                    <div class={styles.btnGroup}>
                      <span>Choose your action order for this turn:</span>
                      <button
                        type="button"
                        class={ui.btnPrimary}
                        onClick={() => dispatch({ type: 'choose-turn-order', order: 'move-first' })}
                      >
                        Move First, Then Play
                      </button>
                      <button
                        type="button"
                        class={ui.btnSecondary}
                        onClick={() => dispatch({ type: 'choose-turn-order', order: 'play-first' })}
                      >
                        Play Card First, Then Move
                      </button>
                    </div>
                  </Show>

                  {/* AVATAR ABILITY */}
                  <Show when={legalActions().some((a) => a.type === 'use-avatar-ability')}>
                    <button
                      type="button"
                      class={ui.btnSecondary}
                      onClick={() => dispatch({ type: 'use-avatar-ability' })}
                    >
                      Use Avatar Ability ({actingPlayer()?.avatarAbility ?? 'special'})
                    </button>
                  </Show>

                  {/* SETUP GOAL */}
                  <Show when={state().phase.kind === 'setup-goal'}>
                    <span>Click a card in your hand below to set as your Goal.</span>
                  </Show>

                  {/* SETUP PLACE & PLAY CARD */}
                  <Show
                    when={
                      state().phase.kind === 'setup-place' || state().phase.kind === 'play-card'
                    }
                  >
                    <span>
                      Pick a card in hand, click a <code>+</code> hex slot, rotate (<code>Q</code>/
                      <code>E</code>), and confirm.
                    </span>
                    <Show when={selectedSlot()}>
                      <div class={styles.btnGroup}>
                        <button
                          type="button"
                          class={ui.btnSecondary}
                          onClick={() => rotatePreview(-1)}
                        >
                          ↺ 60°
                        </button>
                        <button
                          type="button"
                          class={ui.btnSecondary}
                          onClick={() => rotatePreview(1)}
                        >
                          ↻ 60°
                        </button>
                        <button type="button" class={ui.btnPrimary} onClick={confirmStagedPreview}>
                          Confirm Placement
                        </button>
                      </div>
                    </Show>
                  </Show>

                  {/* SETUP EXPLORER */}
                  <Show when={state().phase.kind === 'setup-explorer'}>
                    <span>Click any highlighted gray path tile to place your explorer.</span>
                    <Show when={explorerDraft()}>
                      {(draft) => (
                        <div class={styles.btnGroup}>
                          <button
                            type="button"
                            class={ui.btnSecondary}
                            onClick={() =>
                              setExplorerDraft({
                                pos: draft().pos,
                                facing: flipFacing(draft().facing),
                              })
                            }
                          >
                            Flip Direction ({draft().facing})
                          </button>
                          <button
                            type="button"
                            class={ui.btnPrimary}
                            onClick={() =>
                              dispatch({
                                type: 'setup-explorer',
                                pos: draft().pos,
                                facing: draft().facing,
                              })
                            }
                          >
                            Place Explorer
                          </button>
                        </div>
                      )}
                    </Show>
                  </Show>

                  {/* MOVE */}
                  <Show when={movePhase()}>
                    {(mp) => (
                      <Show
                        when={stepMoveActions().length > 1}
                        fallback={
                          <div class={styles.btnGroup}>
                            <span>
                              {currentMoveStep()?.step.kind === 'void'
                                ? `Void ahead — reorient & draw a new goal (${pluralSteps(mp().move.stepsRemaining)} left)`
                                : currentMoveStep()?.step.kind === 'dead-end'
                                  ? `Dead-end ahead — reverse direction (${pluralSteps(mp().move.stepsRemaining)} left)`
                                  : `Move forward (${pluralSteps(mp().move.stepsRemaining)} left)`}
                            </span>
                            <button
                              type="button"
                              class={ui.btnPrimary}
                              onClick={() => dispatch({ type: 'step-move' })}
                            >
                              {currentMoveStep()?.step.kind === 'void'
                                ? 'Enter Void (Space)'
                                : currentMoveStep()?.step.kind === 'dead-end'
                                  ? 'Reverse Direction (Space)'
                                  : 'Step Forward (Space)'}
                            </button>
                          </div>
                        }
                      >
                        <div class={styles.btnGroup}>
                          <span>
                            Intersection! Pick branch A or B on the board (
                            {pluralSteps(mp().move.stepsRemaining)} left):
                          </span>
                          <For each={stepMoveActions()}>
                            {(act, idx) => (
                              <button
                                type="button"
                                class={ui.btnPrimary}
                                onClick={() => dispatch(act)}
                              >
                                Branch {idx() === 0 ? 'A' : 'B'} ({act.branch})
                              </button>
                            )}
                          </For>
                        </div>
                      </Show>
                    )}
                  </Show>

                  {/* CHOOSE VOID GOAL */}
                  <Show when={state().phase.kind === 'choose-void-goal'}>
                    <div class={styles.btnGroup}>
                      <span>You hit the Void! Keep your current Goal or draw a new one?</span>
                      <button
                        type="button"
                        class={ui.btnPrimary}
                        onClick={() => dispatch({ type: 'choose-void-goal', swapGoal: false })}
                      >
                        Keep Current Goal
                      </button>
                      <button
                        type="button"
                        class={ui.btnSecondary}
                        onClick={() => dispatch({ type: 'choose-void-goal', swapGoal: true })}
                      >
                        Swap for New Goal
                      </button>
                    </div>
                  </Show>

                  {/* TRIM HAND */}
                  <Show when={state().phase.kind === 'trim-hand'}>
                    <div class={styles.btnGroup}>
                      <span>Hand limit reached — choose 1 card to discard:</span>
                      <For
                        each={legalActions().filter(
                          (a): a is Extract<GameAction, { type: 'discard-hand-card' }> =>
                            a.type === 'discard-hand-card',
                        )}
                      >
                        {(act) => {
                          const card = state().cardsById[act.cardId];
                          return (
                            <button
                              type="button"
                              class={ui.btnSecondary}
                              onClick={() => dispatch(act)}
                            >
                              Discard {card?.roleName ?? `#${act.cardId}`} (
                              {card ? `${card.powers[0]}/${card.powers[1]}` : ''})
                            </button>
                          );
                        }}
                      </For>
                    </div>
                  </Show>

                  {/* CHOOSE POWER */}
                  <Show when={state().phase.kind === 'choose-power'}>
                    <div class={styles.btnGroup}>
                      <span>Choose which power to trigger:</span>
                      <For each={choosePowerActions()}>
                        {(act) => {
                          const meta = POWER_META[act.power];
                          const copy = getActivePowerCopy(act.power, state().ruleset);
                          return (
                            <button
                              type="button"
                              class={styles.powerActionBtn}
                              style={{ background: meta.hex }}
                              title={copy.description}
                              onClick={() => dispatch(act)}
                            >
                              <strong>{copy.label}</strong>
                              <span>{copy.blurb}</span>
                            </button>
                          );
                        }}
                      </For>
                    </div>
                  </Show>

                  {/* RESOLVE POWER */}
                  <Show when={resolvePowerPhase()}>
                    {(rp) => (
                      <div class={styles.btnGroup}>
                        <PowerPill
                          power={rp().pending.power}
                          label={getActivePowerCopy(rp().pending.power, state().ruleset).label}
                          title={
                            getActivePowerCopy(rp().pending.power, state().ruleset).description
                          }
                        />

                        <Show
                          when={!onlyFizzle()}
                          fallback={
                            <>
                              <span>No legal targets available.</span>
                              <button
                                type="button"
                                class={ui.btnSecondary}
                                onClick={() => dispatch({ type: 'power-fizzle' })}
                              >
                                Fizzle Power
                              </button>
                            </>
                          }
                        >
                          <Show when={rp().pending.power === 'gusto'}>
                            <button
                              type="button"
                              class={ui.btnPrimary}
                              onClick={() => dispatch({ type: 'power-gusto' })}
                            >
                              Move +{state().ruleset.gustoSteps} Tiles
                            </button>
                          </Show>

                          <Show when={hasSanctuaryActions()}>
                            <span>Activate Sanctuary shield until your next turn:</span>
                            <For
                              each={legalActions().filter(
                                (a): a is Extract<GameAction, { type: 'power-sanctuary' }> =>
                                  a.type === 'power-sanctuary',
                              )}
                            >
                              {(act) => {
                                const sm = state().ruleset.sanctuaryMode ?? 'self-or-perimeter';
                                const label =
                                  sm === 'self-and-perimeter'
                                    ? 'Protect Self + 7-Card Perimeter'
                                    : sm === 'perimeter-and-inhabitants'
                                      ? 'Protect 7-Card Perimeter + All Inhabitants'
                                      : sm === 'self-only'
                                        ? 'Protect Self (Immune to Charm/Command)'
                                        : sm === 'perimeter-only'
                                          ? 'Protect 7-Card Perimeter (No Board Mutation)'
                                          : act.protectPerimeter
                                            ? 'Protect Adjacent Ring (No Board Mutation)'
                                            : 'Protect Self (Immune to Charm/Command)';
                                return (
                                  <button
                                    type="button"
                                    class={ui.btnPrimary}
                                    onClick={() => dispatch(act)}
                                  >
                                    {label}
                                  </button>
                                );
                              }}
                            </For>
                          </Show>

                          <Show when={rp().pending.power === 'luck'}>
                            <Show when={legalActions().some((a) => a.type === 'power-luck')}>
                              <button
                                type="button"
                                class={ui.btnPrimary}
                                onClick={() => dispatch({ type: 'power-luck' })}
                              >
                                {state().ruleset.luckMode === 'draw2-keep3'
                                  ? 'Draw 2 Cards (Keep 3)'
                                  : state().ruleset.luckMode === 'draw3-keep3'
                                    ? 'Draw 3 Cards (Keep 3)'
                                    : `Discard Hand & Draw ${state().ruleset.luckDrawCount ?? 3}`}
                              </button>
                            </Show>
                          </Show>

                          <Show when={rp().pending.power === 'greed'}>
                            <button
                              type="button"
                              class={ui.btnPrimary}
                              onClick={() => dispatch({ type: 'power-greed' })}
                            >
                              Draw &amp; Play Another Card
                            </button>
                          </Show>

                          <Show when={rp().pending.power === 'curiosity'}>
                            <For each={curiosityActions()}>
                              {(act) => (
                                <button
                                  type="button"
                                  class={ui.btnPrimary}
                                  onClick={() => dispatch(act)}
                                >
                                  Reorient ({act.facing})
                                </button>
                              )}
                            </For>
                          </Show>

                          <Show
                            when={
                              rp().pending.power === 'charm' || rp().pending.power === 'command'
                            }
                          >
                            <span>
                              {rp().pending.power === 'command'
                                ? `${getActivePowerCopy('command', state().ruleset).blurb} — choose target:`
                                : 'Choose target player:'}
                            </span>
                            <For each={charmOrCommandActions()}>
                              {(act) => {
                                const target = state().players[act.targetPlayerId]!;
                                const suffix =
                                  act.type === 'power-charm' && charmHasMultipleFacings()
                                    ? ` (${act.facing})`
                                    : '';
                                return (
                                  <button
                                    type="button"
                                    class={ui.btnPrimary}
                                    onClick={() => dispatch(act)}
                                  >
                                    {target.name}
                                    {suffix}
                                  </button>
                                );
                              }}
                            </For>
                          </Show>

                          <Show
                            when={rp().pending.power === 'faith' || rp().pending.power === 'wit'}
                          >
                            <span>Choose chained power:</span>
                            <For each={faithOrWitActions()}>
                              {(act) => {
                                const copy = getActivePowerCopy(act.power, state().ruleset);
                                return (
                                  <button
                                    type="button"
                                    class={styles.powerActionBtn}
                                    style={{ background: POWER_META[act.power].hex }}
                                    title={copy.description}
                                    onClick={() => dispatch(act)}
                                  >
                                    <strong>{copy.label}</strong>
                                    <span>{copy.blurb}</span>
                                  </button>
                                );
                              }}
                            </For>
                          </Show>

                          <Show when={rp().pending.power === 'lust'}>
                            <span>Select a card in hand, then pick one of its powers:</span>
                            <For
                              each={legalActions().filter(
                                (a): a is Extract<GameAction, { type: 'power-lust' }> =>
                                  a.type === 'power-lust' && a.handCardId === selectedHandCardId(),
                              )}
                            >
                              {(act) => {
                                const copy = getActivePowerCopy(act.power, state().ruleset);
                                return (
                                  <button
                                    type="button"
                                    class={styles.powerActionBtn}
                                    style={{ background: POWER_META[act.power].hex }}
                                    title={copy.description}
                                    onClick={() => dispatch(act)}
                                  >
                                    <strong>{copy.label}</strong>
                                    <span>{copy.blurb}</span>
                                  </button>
                                );
                              }}
                            </For>
                          </Show>

                          <Show when={rp().pending.power === 'philosophy'}>
                            <span>Click a card in your hand below to become your new Goal.</span>
                          </Show>

                          <Show when={rp().pending.power === 'know-how' && !hasSanctuaryActions()}>
                            <span>
                              Click any glowing uninhabited card on the board to remove it.
                            </span>
                          </Show>

                          <Show when={rp().pending.power === 'stealth'}>
                            <span>Click a highlighted tile across white space, then confirm.</span>
                            <Show when={stealthDraft()}>
                              {(sd) => (
                                <>
                                  <button
                                    type="button"
                                    class={ui.btnSecondary}
                                    onClick={() =>
                                      setStealthDraft({
                                        pos: sd().pos,
                                        facing: flipFacing(sd().facing),
                                      })
                                    }
                                  >
                                    Flip Facing ({sd().facing})
                                  </button>
                                  <button
                                    type="button"
                                    class={ui.btnPrimary}
                                    onClick={() =>
                                      dispatch({
                                        type: 'power-stealth',
                                        dest: sd().pos,
                                        facing: sd().facing,
                                      })
                                    }
                                  >
                                    Jump Here
                                  </button>
                                </>
                              )}
                            </Show>
                          </Show>

                          <Show when={rp().pending.power === 'logic'}>
                            <span>
                              {selectedBoardKey1()
                                ? 'Rotate preview (Q/E) and confirm:'
                                : 'Click an uninhabited card on the board to rotate.'}
                            </span>
                            <Show when={selectedBoardKey1()}>
                              <button
                                type="button"
                                class={ui.btnSecondary}
                                onClick={() => rotatePreview(-1)}
                              >
                                ↺ 60°
                              </button>
                              <button
                                type="button"
                                class={ui.btnSecondary}
                                onClick={() => rotatePreview(1)}
                              >
                                ↻ 60°
                              </button>
                              <button
                                type="button"
                                class={ui.btnPrimary}
                                onClick={confirmStagedPreview}
                              >
                                Confirm Rotation ({selectedRotation() * 60}°)
                              </button>
                            </Show>
                          </Show>

                          <Show when={rp().pending.power === 'brawn'}>
                            <span>
                              {selectedBoardKey1()
                                ? 'Click a + destination slot, rotate (Q/E), and confirm:'
                                : 'Click an uninhabited card on the board to move.'}
                            </span>
                            <Show when={selectedBoardKey1() && selectedSlot()}>
                              <button
                                type="button"
                                class={ui.btnSecondary}
                                onClick={() => rotatePreview(-1)}
                              >
                                ↺ 60°
                              </button>
                              <button
                                type="button"
                                class={ui.btnSecondary}
                                onClick={() => rotatePreview(1)}
                              >
                                ↻ 60°
                              </button>
                              <button
                                type="button"
                                class={ui.btnPrimary}
                                onClick={confirmStagedPreview}
                              >
                                Move Card
                              </button>
                            </Show>
                          </Show>

                          <Show when={rp().pending.power === 'deviance' && !hasSanctuaryActions()}>
                            <span>
                              {selectedBoardKey1() && selectedBoardKey2()
                                ? `Swap (${selectedBoardKey1()}) ↔ (${selectedBoardKey2()}):`
                                : selectedBoardKey1()
                                  ? 'Now click a second uninhabited card to swap with.'
                                  : 'Click two uninhabited cards on the board to swap.'}
                            </span>
                            <Show when={selectedBoardKey1() && selectedBoardKey2()}>
                              <button
                                type="button"
                                class={ui.btnSecondary}
                                onClick={() => rotateDevianceCard('A', 1)}
                              >
                                ↻ Rotate A
                              </button>
                              <button
                                type="button"
                                class={ui.btnSecondary}
                                onClick={() => rotateDevianceCard('B', 1)}
                              >
                                ↻ Rotate B
                              </button>
                              <button
                                type="button"
                                class={ui.btnPrimary}
                                onClick={confirmStagedPreview}
                              >
                                Confirm Swap
                              </button>
                            </Show>
                          </Show>

                          <Show when={rp().pending.power === 'creativity'}>
                            <span>
                              {selectedBoardKey1()
                                ? 'Rotate preview (Q/E) and confirm exchange:'
                                : 'Select a hand card, then click an uninhabited maze card:'}
                            </span>
                            <Show when={selectedHandCardId() !== null && selectedBoardKey1()}>
                              <button
                                type="button"
                                class={ui.btnSecondary}
                                onClick={() => rotatePreview(-1)}
                              >
                                ↺ 60°
                              </button>
                              <button
                                type="button"
                                class={ui.btnSecondary}
                                onClick={() => rotatePreview(1)}
                              >
                                ↻ 60°
                              </button>
                              <button
                                type="button"
                                class={ui.btnPrimary}
                                onClick={confirmStagedPreview}
                              >
                                Exchange Card
                              </button>
                            </Show>
                          </Show>
                        </Show>
                      </div>
                    )}
                  </Show>

                  {/* DRAW EXHAUSTED */}
                  <Show when={state().phase.kind === 'draw-exhausted'}>
                    <div class={styles.btnGroup}>
                      <span>Draw pile is empty! Choose endgame mode:</span>
                      <For each={exhaustionActions()}>
                        {(act) => (
                          <button type="button" class={ui.btnPrimary} onClick={() => dispatch(act)}>
                            {act.mode === 'sudden-death' ? 'Sudden Death' : 'Armageddon'}
                          </button>
                        )}
                      </For>
                    </div>
                  </Show>
                </div>
              </Show>
            </div>

            {/* Bottom Hand Dock */}
            <section class={styles.handDock}>
              <div class={styles.handHeader}>
                <span>
                  <strong>{dockPlayer().name}&rsquo;s Hand</strong> ({dockPlayer().hand.length}{' '}
                  cards)
                </span>
                <Show when={dockPlayer().goalCardId}>
                  {(gid) => {
                    const goal = () => state().cardsById[gid()]!;
                    return (
                      <span class={styles.goalInline}>
                        Goal:
                        <PowerPill
                          power={goal().powers[0]}
                          label={getPowerPillLabel(goal().powers[0], state().ruleset)}
                          title={getActivePowerCopy(goal().powers[0], state().ruleset).description}
                        />
                        <PowerPill
                          power={goal().powers[1]}
                          label={getPowerPillLabel(goal().powers[1], state().ruleset)}
                          title={getActivePowerCopy(goal().powers[1], state().ruleset).description}
                        />
                      </span>
                    );
                  }}
                </Show>
              </div>
              <div class={styles.handCards}>
                <For each={dockPlayer().hand}>
                  {(cardId) => {
                    const card = () => state().cardsById[cardId]!;
                    const isSelected = () => selectedHandCardId() === cardId;
                    return (
                      <button
                        type="button"
                        class={`${styles.handCardBtn}${isSelected() ? ` ${styles.isSelected}` : ''}`}
                        onClick={() => {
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
                          if (
                            slot &&
                            (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card')
                          ) {
                            const rots = legalActions()
                              .filter(
                                (
                                  a,
                                ): a is Extract<
                                  GameAction,
                                  { type: 'setup-place' | 'play-card' }
                                > =>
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
                                  a.type === 'power-creativity' &&
                                  a.handCardId === cardId &&
                                  a.targetKey === key,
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
                        }}
                      >
                        <CardSvg
                          roleText={card().roleName}
                          powers={card().powers}
                          corridors={card().tiles}
                          roleSpin={card().roleSpin}
                          clipId={`hand-${cardId}`}
                          titleOverrides={cardFaceOverrides().titleOverrides}
                          blurbOverrides={cardFaceOverrides().blurbOverrides}
                        />
                        <div class={styles.handCardMeta}>
                          <span
                            class={styles.powerDot}
                            style={{ background: POWER_META[card().powers[0]].hex }}
                            title={card().powers[0]}
                          />
                          <span
                            class={styles.powerDot}
                            style={{ background: POWER_META[card().powers[1]].hex }}
                            title={card().powers[1]}
                          />
                          <span class={styles.handRole}>
                            {card().roleName.replace(/\s+/g, ' ').trim()}
                          </span>
                        </div>
                      </button>
                    );
                  }}
                </For>
              </div>
            </section>
          </main>

          {/* Right Sidebar: Scorekeeper + Face-Up Goals + Turn Log */}
          <aside class={styles.sidebar}>
            <section class={styles.scorekeeperPanel}>
              <div class={styles.panelHeading}>
                <h2>Scorekeeper</h2>
                <span class={styles.targetBadge}>Target {state().targetPoints}</span>
              </div>

              <div class={styles.scoreList}>
                <For each={state().players.map((p) => p.id)}>
                  {(playerId) => {
                    const p = () => state().players[playerId]!;
                    const pct = () =>
                      Math.max(0, Math.min(100, (p().score / state().targetPoints) * 100));
                    const isActive = () => playerId === state().activePlayerIndex;
                    const goalCard = () =>
                      p().goalCardId !== null ? state().cardsById[p().goalCardId!]! : null;
                    return (
                      <div class={`${styles.scoreRow}${isActive() ? ` ${styles.isActive}` : ''}`}>
                        <div class={styles.scoreRowTop}>
                          <div class={styles.playerId}>
                            <SeatDot color={p().color} />
                            <strong>{p().name}</strong>
                            <span class={styles.roleBadge}>{p().control}</span>
                          </div>
                          <span
                            class={`${styles.scoreValue}${p().score < 0 ? ` ${styles.isNegative}` : ''}`}
                          >
                            {p().score}
                          </span>
                        </div>
                        <div class={styles.scoreBarTrack}>
                          <div
                            class={styles.scoreBarFill}
                            style={{ width: `${pct()}%`, background: p().color }}
                          />
                        </div>
                        <Show when={goalCard()}>
                          {(g) => (
                            <button
                              type="button"
                              class={styles.goalStrip}
                              title="Click to inspect full Goal card"
                              onClick={() => setInspectedCardId(g().id)}
                            >
                              <PowerPill
                                power={g().powers[0]}
                                size="sm"
                                label={getPowerPillLabel(g().powers[0], state().ruleset)}
                              />
                              <PowerPill
                                power={g().powers[1]}
                                size="sm"
                                label={getPowerPillLabel(g().powers[1], state().ruleset)}
                              />
                              <span class={styles.goalName}>
                                {g().roleName.replace(/\s+/g, ' ').trim()}
                              </span>
                            </button>
                          )}
                        </Show>
                      </div>
                    );
                  }}
                </For>
              </div>
            </section>

            <section class={styles.logPanel}>
              <div class={styles.panelHeading}>
                <h2>Turn Log</h2>
                <span class={styles.mutedMeta}>{state().ruleset.id}</span>
              </div>
              <ol class={styles.eventLog}>
                <For each={state().events.slice(-40).toReversed()}>
                  {(ev) => (
                    <li class={`${styles.logItem}${ev.fizzled ? ` ${styles.isFizzle}` : ''}`}>
                      <span class={styles.logTurn}>T{ev.turn}</span>
                      <span>{ev.summary}</span>
                    </li>
                  )}
                </For>
              </ol>
            </section>
          </aside>
        </div>

        {/* Inspect Goal Card Popover */}
        <Show when={inspectedCardId() !== null}>
          <div
            class={ui.modalBackdrop}
            onClick={(e) => {
              if (e.target === e.currentTarget) setInspectedCardId(null);
            }}
          >
            <div class={styles.inspectCardModal}>
              <CardSvg
                roleText={state().cardsById[inspectedCardId()!]!.roleName}
                powers={state().cardsById[inspectedCardId()!]!.powers}
                corridors={state().cardsById[inspectedCardId()!]!.tiles}
                roleSpin={state().cardsById[inspectedCardId()!]!.roleSpin}
                clipId={`inspect-${inspectedCardId()}`}
                titleOverrides={cardFaceOverrides().titleOverrides}
                blurbOverrides={cardFaceOverrides().blurbOverrides}
                class={styles.inspectSvg}
              />
              <button
                type="button"
                class={ui.btnSecondary}
                onClick={() => setInspectedCardId(null)}
              >
                Close
              </button>
            </div>
          </div>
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
