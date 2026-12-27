import { RULESET_SCHEMA_VERSION } from '@lablife/contract';
import {
  applyAction,
  CANONICAL_ONLINE_RULESET,
  coordKey,
  createGame,
  diffRulesetFromBase,
  flipFacing,
  getActingPlayerIndex,
  getAllBoardTiles,
  getDefaultTargetPoints,
  getEffectivePlaymatRadius,
  getEffectivePlaymatRimMode,
  getLegalActions,
  getStealthShortcuts,
  ONLINE_RULESET_POLICY,
  POWER_NAMES,
  serializeCanonicalReplay,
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
  type OnlinePolicyViolation,
  type PlayerConfig,
  type Portal,
  type PowerName,
  type RulesetConfig,
  type TilePos,
} from '@lablife/engine';
import { useNavigate, useSearchParams } from '@solidjs/router';
import {
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  onSettled,
  Show,
  untrack,
} from 'solid-js';
import * as v from 'valibot';
import { FloatingHandDock } from '../components/FloatingHandDock';
import { FloatingScoreStrip } from '../components/FloatingScoreStrip';
import {
  HexBoard,
  type PlacementPreview,
  type StagedHexOverlay,
  type TileHighlight,
} from '../components/HexBoard';
import { HistoryDrawer } from '../components/HistoryDrawer';
import { HowToPlayModal } from '../components/HowToPlayModal';
import { InspectCardModal } from '../components/InspectCardModal';
import { TableMenuBar } from '../components/TableMenuBar';
import { TurnPromptPill } from '../components/TurnPromptPill';
import {
  appendHistoryEntry,
  appendHistorySequence,
  findLegalDevianceAction,
  getDevianceTargetableKeys,
  getLogicalPlayerCount,
  shouldIgnoreGlobalShortcut,
  sliceHistoryAndActions,
  type HistoryEntry,
} from '../playHelpers';
import { clearResumeSummary, writeResumeSummary } from '../prefs';
import { paths } from '../router';
import { getCardFacePowerOverrides } from '../rulesetCardCopy';
import {
  buildPlayersFromSearch,
  collectResolvedViolations,
  getPlayConfigKey,
  resolveRulesetFromSearch,
  serializePlaySearch,
  toEdgeIdx,
  type AiSpeed,
} from '../search';
import { getAiWorkerClient, isAbortError } from '../worker/aiWorkerClient';
import styles from './PlayPage.module.css';

const SPEED_MS: Record<Exclude<AiSpeed, 'paused'>, number> = {
  slow: 650,
  normal: 260,
  fast: 45,
};

const EMPTY_COORD_KEYS: ReadonlySet<CoordKey> = new Set();

const rollRandomSeed = (): string => `game-${Math.floor(100_000 + Math.random() * 900_000)}`;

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

const fetchOrStoreDeck = async (
  seedValue: string,
  signal?: AbortSignal,
): Promise<readonly CardDef[] | undefined> => {
  try {
    const res = await fetch(`/api/decks/${encodeURIComponent(seedValue)}`, { signal });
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

export function PlayPage() {
  const [search, setSearch] = useSearchParams(paths.play);
  const navigate = useNavigate();

  const initialConfig = untrack(() => {
    const initialSeed = search.seed ?? rollRandomSeed();
    const resolved = resolveRulesetFromSearch(search, ONLINE_RULESET_POLICY);
    const initialPlayers = buildPlayersFromSearch(search);
    const initialTarget =
      search.target ?? getDefaultTargetPoints(initialPlayers.length, resolved.ruleset);
    const initialSpeed: AiSpeed = search.speed ?? 'normal';
    const initialGoals = search.goals ?? true;
    const violations = collectResolvedViolations(resolved);

    return {
      seed: initialSeed,
      basePreset: resolved.basePreset,
      ruleset: resolved.ruleset,
      safeEngineRuleset: resolved.coherenceValidation.ok
        ? resolved.ruleset
        : CANONICAL_ONLINE_RULESET,
      policyViolations: violations,
      players: initialPlayers,
      targetPoints: initialTarget,
      speed: initialSpeed,
      goals: initialGoals,
    };
  });

  const [seed, setSeed] = createSignal(initialConfig.seed);
  const [basePreset, setBasePreset] = createSignal<RulesetConfig>(initialConfig.basePreset);
  const [playerConfigs, setPlayerConfigs] = createSignal<readonly PlayerConfig[]>(
    initialConfig.players,
  );
  const [ruleset, setRuleset] = createSignal<RulesetConfig>(initialConfig.ruleset);
  const [policyViolations, setPolicyViolations] = createSignal<readonly OnlinePolicyViolation[]>(
    initialConfig.policyViolations,
  );
  const [state, setState] = createSignal<GameState>(
    createGame({
      seed: initialConfig.seed,
      players: initialConfig.players,
      targetPoints: initialConfig.targetPoints,
      ruleset: initialConfig.safeEngineRuleset,
    }),
  );
  const [activeConfigKey, setActiveConfigKey] = createSignal(
    getPlayConfigKey({
      seed: initialConfig.seed,
      ruleset: initialConfig.ruleset,
      players: initialConfig.players,
      targetPoints: initialConfig.targetPoints,
    }),
  );

  const [history, setHistory] = createSignal<HistoryEntry[]>([]);
  const [recordedActions, setRecordedActions] = createSignal<GameAction[]>([]);
  const [savedReplayId, setSavedReplayId] = createSignal<string | null>(null);
  const [replayIndex, setReplayIndex] = createSignal<number | null>(null);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [aiSpeed, setAiSpeed] = createSignal<AiSpeed>(initialConfig.speed);
  const [aiThinking, setAiThinking] = createSignal(false);
  const [highlightGoalMatches, setHighlightGoalMatches] = createSignal(initialConfig.goals);
  const [historyOpen, setHistoryOpen] = createSignal(false);
  const [showHowToPlay, setShowHowToPlay] = createSignal(false);
  const [inspectedCard, setInspectedCard] = createSignal<{
    readonly cardId: number;
    readonly subtitle?: string;
  } | null>(null);

  // Interactive staging state for direct tabletop manipulation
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
  let configReqSeq = 0;
  let activeAiController: AbortController | null = null;
  let activeConfigController: AbortController | null = null;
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
    if (activeConfigController) {
      activeConfigController.abort();
      activeConfigController = null;
    }
  });

  const isReplayMode = createMemo(() => replayIndex() !== null);
  const displayedState = createMemo<GameState>(() => {
    const idx = replayIndex();
    if (idx === null) return state();
    return history()[idx]?.state ?? state();
  });

  const currentPlayHref = createMemo(() =>
    paths.play(
      serializePlaySearch({
        seed: seed(),
        ruleset: ruleset(),
        basePreset: basePreset(),
        players: playerConfigs(),
        targetPoints: state().targetPoints,
        speed: aiSpeed(),
        goals: highlightGoalMatches(),
      }),
    ),
  );

  const settingsHref = createMemo(() =>
    paths.settings(
      serializePlaySearch({
        seed: seed(),
        ruleset: ruleset(),
        basePreset: basePreset(),
        players: playerConfigs(),
        targetPoints: state().targetPoints,
      }),
    ),
  );

  const activeRulesSummary = createMemo(() => {
    const rs = ruleset();
    const diffsFromCanonical = diffRulesetFromBase(rs, CANONICAL_ONLINE_RULESET);
    if (diffsFromCanonical.length === 0) return 'Canonical rules';
    const bp = basePreset();
    const diffsFromBase = diffRulesetFromBase(rs, bp);
    if (diffsFromBase.length === 0) return bp.name;
    return `${bp.name} · ${diffsFromCanonical.length} custom`;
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

  // Persist initial seed in SQLite deck store
  void fetchOrStoreDeck(initialConfig.seed);

  // Ensure URL always carries the active seed when navigated directly to /play without ?seed=
  createEffect(
    () => search.seed,
    (urlSeed) => {
      if (!urlSeed) {
        setSearch(
          serializePlaySearch({
            seed: seed(),
            ruleset: ruleset(),
            basePreset: basePreset(),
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

  // Sync URL navigation (shared links, browser back/forward, settings launch) into active game
  const applyUrlConfig = async (cfg: {
    readonly seed: string;
    readonly basePreset: RulesetConfig;
    readonly ruleset: RulesetConfig;
    readonly safeEngineRuleset: RulesetConfig;
    readonly policyViolations: readonly OnlinePolicyViolation[];
    readonly players: readonly PlayerConfig[];
    readonly targetPoints: number;
  }) => {
    const reqSeq = ++configReqSeq;
    if (activeConfigController) {
      activeConfigController.abort();
    }
    const controller = new AbortController();
    activeConfigController = controller;
    cancelInFlightAi();
    setReplayIndex(null);
    const deck = await fetchOrStoreDeck(cfg.seed, controller.signal);
    if (disposed || reqSeq !== configReqSeq || controller.signal.aborted) return;
    if (activeConfigController === controller) {
      activeConfigController = null;
    }

    const nextKey = getPlayConfigKey({
      seed: cfg.seed,
      ruleset: cfg.ruleset,
      players: cfg.players,
      targetPoints: cfg.targetPoints,
    });
    setActiveConfigKey(nextKey);
    setSeed(cfg.seed);
    setBasePreset(cfg.basePreset);
    setPlayerConfigs(cfg.players);
    setRuleset(cfg.ruleset);
    setPolicyViolations(cfg.policyViolations);
    aiTurnSeq = 0;
    setHistory([]);
    setRecordedActions([]);
    setSavedReplayId(null);
    setState(
      createGame({
        seed: cfg.seed,
        players: cfg.players,
        targetPoints: cfg.targetPoints,
        ruleset: cfg.safeEngineRuleset,
        deck,
      }),
    );
    setSelectedHandCardId(null);
    clearDrafts();
  };

  createEffect(
    () => ({
      urlSeed: search.seed,
      urlKit: search.kit,
      urlRules: search.rules,
      urlPlaymat: search.playmat,
      urlPlayers: search.players,
      urlAi: search.ai,
      urlSeats: search.seats,
      urlNames: search.names,
      urlTarget: search.target,
      urlSpeed: search.speed,
      urlGoals: search.goals,
    }),
    ({
      urlSeed,
      urlKit,
      urlRules,
      urlPlaymat,
      urlPlayers,
      urlAi,
      urlSeats,
      urlNames,
      urlTarget,
      urlSpeed,
      urlGoals,
    }) => {
      const nextSpeed: AiSpeed = urlSpeed ?? 'normal';
      if (nextSpeed !== untrack(aiSpeed)) {
        setAiSpeed(nextSpeed);
      }
      const nextGoals = urlGoals ?? true;
      if (nextGoals !== untrack(highlightGoalMatches)) {
        setHighlightGoalMatches(nextGoals);
      }
      if (!urlSeed) return;

      const resolved = resolveRulesetFromSearch(
        { kit: urlKit, rules: urlRules, playmat: urlPlaymat },
        ONLINE_RULESET_POLICY,
      );
      const resolvedPlayers = buildPlayersFromSearch({
        seed: urlSeed,
        kit: urlKit,
        rules: urlRules,
        playmat: urlPlaymat,
        players: urlPlayers,
        ai: urlAi,
        seats: urlSeats,
        names: urlNames,
        target: urlTarget,
        speed: urlSpeed,
        goals: urlGoals,
      });
      const resolvedTarget =
        urlTarget ?? getDefaultTargetPoints(resolvedPlayers.length, resolved.ruleset);
      const urlKey = getPlayConfigKey({
        seed: urlSeed,
        ruleset: resolved.ruleset,
        players: resolvedPlayers,
        targetPoints: resolvedTarget,
      });

      if (urlKey !== untrack(activeConfigKey)) {
        void applyUrlConfig({
          seed: urlSeed,
          basePreset: resolved.basePreset,
          ruleset: resolved.ruleset,
          safeEngineRuleset: resolved.coherenceValidation.ok
            ? resolved.ruleset
            : CANONICAL_ONLINE_RULESET,
          policyViolations: collectResolvedViolations(resolved),
          players: resolvedPlayers,
          targetPoints: resolvedTarget,
        });
      }
    },
  );

  // Track resumable game metadata for the Splash Screen
  createEffect(
    () => ({ s: state(), href: currentPlayHref(), gated: policyViolations().length > 0 }),
    ({ s, href, gated }) => {
      if (gated || s.phase.kind === 'game-over') {
        clearResumeSummary();
        return;
      }
      const boardCount = Object.keys(s.board).length;
      if (s.turn > 0 || boardCount > 0) {
        writeResumeSummary({
          href,
          turn: s.turn,
          playerCount: getLogicalPlayerCount(s),
          boardCount,
          rulesetName: s.ruleset.name,
          updatedAt: Date.now(),
        });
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
    if (
      isReplayMode() ||
      policyViolations().length > 0 ||
      s.phase.kind === 'game-over' ||
      !isHumanTurn()
    ) {
      return [];
    }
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
      s.phase.kind === 'choose-turn-order' ||
      (s.phase.kind === 'resolve-power' &&
        (s.phase.pending.power === 'creativity' || s.phase.pending.power === 'lust'))
    ) {
      return actor.hand[0] ?? null;
    }
    return null;
  });

  const dispatch = (action: GameAction): GameState | null => {
    const curr = state();
    const res = applyAction(curr, action);
    if (!res.ok) {
      setErrorMsg(res.error.message);
      return null;
    }
    const prevActionCount = recordedActions().length;
    setReplayIndex(null);
    setHistory((h) => appendHistoryEntry(h, curr, prevActionCount));
    setRecordedActions((acts) => [...acts, action]);
    setSavedReplayId(null);
    setState(res.value);
    clearDrafts();
    return res.value;
  };

  const dispatchSequence = (actions: readonly GameAction[]): GameState | null => {
    let curr = state();
    const baseActionCount = recordedActions().length;
    const snapshots: HistoryEntry[] = [];
    for (let i = 0; i < actions.length; i += 1) {
      const act = actions[i]!;
      const res = applyAction(curr, act);
      if (!res.ok) {
        setErrorMsg(res.error.message);
        return null;
      }
      snapshots.push({ state: curr, actionCount: baseActionCount + i });
      curr = res.value;
    }
    setReplayIndex(null);
    setHistory((h) => appendHistorySequence(h, snapshots));
    setRecordedActions((acts) => [...acts, ...actions]);
    setSavedReplayId(null);
    setState(curr);
    clearDrafts();
    return curr;
  };

  const handleSaveReplay = async () => {
    const curr = state();
    const wirePayload = {
      rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
      seed: seed(),
      playerCount: getLogicalPlayerCount(curr),
      targetPoints: curr.targetPoints,
      ruleset: curr.ruleset,
      actions: recordedActions(),
    };
    let canonicalJson: string;
    try {
      canonicalJson = serializeCanonicalReplay(wirePayload);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
      return;
    }
    try {
      const res = await fetch('/api/replays', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: canonicalJson,
      });
      if (res.ok) {
        const body: unknown = await res.json();
        if (body && typeof body === 'object' && 'id' in body && typeof body.id === 'string') {
          setSavedReplayId(body.id);
          return;
        }
      }
    } catch {
      // Fall back to direct JSON download when running offline
    }
    const prettyJson = `${JSON.stringify(JSON.parse(canonicalJson) as unknown, null, 2)}\n`;
    const blob = new Blob([prettyJson], {
      type: 'application/json',
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `lablife-replay-${seed()}.json`;
    a.click();
    URL.revokeObjectURL(url);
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
        const snap = h[idx]!.state;
        const actorIdx = getActingPlayerIndex(snap);
        if (actorIdx >= 0 && snap.players[actorIdx]?.control === 'human') {
          break;
        }
        idx -= 1;
      }
      const sliced = sliceHistoryAndActions(h, recordedActions(), idx);
      if (!sliced) return;
      setHistory(sliced.nextHistory);
      setRecordedActions(sliced.nextActions);
      setSavedReplayId(null);
      setState(sliced.targetState);
      clearDrafts();
      return;
    }

    if (aiSpeed() !== 'paused') {
      setAiSpeed('paused');
    }
    const sliced = sliceHistoryAndActions(h, recordedActions(), h.length - 1);
    if (!sliced) return;
    setHistory(sliced.nextHistory);
    setRecordedActions(sliced.nextActions);
    setSavedReplayId(null);
    setState(sliced.targetState);
    clearDrafts();
  };

  const handleBranchFromReplay = () => {
    const idx = replayIndex();
    if (idx === null) return;
    const sliced = sliceHistoryAndActions(history(), recordedActions(), idx);
    if (!sliced) {
      setReplayIndex(null);
      return;
    }
    cancelInFlightAi();
    setHistory(sliced.nextHistory);
    setRecordedActions(sliced.nextActions);
    setSavedReplayId(null);
    setState(sliced.targetState);
    setReplayIndex(null);
    clearDrafts();
    const actorIdx = getActingPlayerIndex(sliced.targetState);
    const actor = actorIdx >= 0 ? sliced.targetState.players[actorIdx] : null;
    if (actor && actor.control !== 'human' && aiSpeed() !== 'paused') {
      setAiSpeed('paused');
    }
  };

  const handlePlayAgain = () => {
    clearResumeSummary();
    navigate(
      paths.play(
        serializePlaySearch({
          seed: rollRandomSeed(),
          ruleset: ruleset(),
          basePreset: basePreset(),
          players: playerConfigs(),
          targetPoints: state().targetPoints,
          speed: aiSpeed(),
          goals: highlightGoalMatches(),
        }),
      ),
    );
  };

  const handleResetToCanonical = () => {
    navigate(
      paths.play(
        serializePlaySearch({
          seed: seed(),
          ruleset: CANONICAL_ONLINE_RULESET,
          basePreset: CANONICAL_ONLINE_RULESET,
          players: playerConfigs(),
          targetPoints: getDefaultTargetPoints(playerConfigs().length, CANONICAL_ONLINE_RULESET),
          speed: aiSpeed(),
          goals: highlightGoalMatches(),
        }),
      ),
      { replace: true },
    );
  };

  const stepAiOnce = async () => {
    if (aiThinking() || isReplayMode() || policyViolations().length > 0) return;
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
    setSearch({ speed: 'paused' }, { replace: true });
  };

  // Automatic AI loop when it's an AI player's turn
  createEffect(
    () => ({
      curr: state(),
      speed: aiSpeed(),
      actor: actingPlayer(),
      replaying: isReplayMode(),
      gated: policyViolations().length > 0,
      howToOpen: showHowToPlay(),
    }),
    ({ curr, speed, actor, replaying, gated, howToOpen }) => {
      if (
        gated ||
        howToOpen ||
        replaying ||
        curr.phase.kind === 'game-over' ||
        !actor ||
        actor.control === 'human' ||
        speed === 'paused'
      ) {
        if (gated || howToOpen || replaying || speed === 'paused') {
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

  // Gesture-as-mode projections during choose-turn-order
  const turnOrderPreview = createMemo(() => {
    const s = state();
    if (
      isReplayMode() ||
      policyViolations().length > 0 ||
      !isHumanTurn() ||
      s.phase.kind !== 'choose-turn-order'
    ) {
      return null;
    }
    const moveRes = applyAction(s, { type: 'choose-turn-order', order: 'move-first' });
    const playRes = applyAction(s, { type: 'choose-turn-order', order: 'play-first' });
    return {
      moveState: moveRes.ok ? moveRes.value : null,
      playState: playRes.ok ? playRes.value : null,
    };
  });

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
    if (isReplayMode() || policyViolations().length > 0 || !isHumanTurn()) {
      return { coords: [] as HexCoord[], validRotationsFor: () => [] as EdgeIdx[] };
    }

    // Direct gesture-as-mode: allow clicking any legal + slot during choose-turn-order
    if (s.phase.kind === 'choose-turn-order') {
      const cardId = selectedHandCardId();
      const simPlay = turnOrderPreview()?.playState;
      if (cardId === null || !simPlay) {
        return { coords: [] as HexCoord[], validRotationsFor: () => [] as EdgeIdx[] };
      }
      const matching = getLegalActions(simPlay).filter(
        (a): a is Extract<GameAction, { type: 'play-card' }> =>
          a.type === 'play-card' && a.cardId === cardId,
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
    if (s.phase.pending.power === 'deviance') {
      return getDevianceTargetableKeys(legalActions(), selectedBoardKey1());
    }
    for (const a of legalActions()) {
      if (a.type === 'power-logic') keys.add(a.cardKey);
      else if (a.type === 'power-brawn') keys.add(a.fromKey);
      else if (a.type === 'power-creativity') {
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
    if (isReplayMode() || policyViolations().length > 0 || !isHumanTurn()) return [];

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

    // Gesture-as-mode: click directly along the explorer's path on choose-turn-order
    if (s.phase.kind === 'choose-turn-order') {
      const simMove = turnOrderPreview()?.moveState;
      if (!simMove || simMove.phase.kind !== 'move') return [];
      const mover = simMove.players[simMove.phase.move.targetPlayerId];
      if (!mover?.explorer) return [];
      const step = stepExplorer(
        simMove.board,
        simMove.cardsById,
        mover.explorer,
        getEffectivePlaymatRadius(simMove.ruleset),
        getEffectivePlaymatRimMode(simMove.ruleset),
      );
      const startMove = (branch?: Portal) => {
        dispatchSequence([
          { type: 'choose-turn-order', order: 'move-first' },
          branch !== undefined ? { type: 'step-move', branch } : { type: 'step-move' },
        ]);
      };
      if (step.kind === 'choice') {
        return step.options.map((opt, idx) => ({
          pos: opt.next.pos,
          kind: 'branch' as const,
          label: idx === 0 ? 'A' : 'B',
          onSelect: () => startMove(opt.branch),
        }));
      }
      if (step.kind === 'move') {
        return [
          {
            pos: step.next.pos,
            kind: 'next-step' as const,
            label: '→',
            onSelect: () => startMove(),
          },
        ];
      }
      if (step.kind === 'dead-end') {
        return [
          {
            pos: mover.explorer.pos,
            kind: 'dead-end' as const,
            label: '↺',
            onSelect: () => startMove(),
          },
        ];
      }
      if (step.kind === 'void') {
        return [
          {
            pos: mover.explorer.pos,
            kind: 'void' as const,
            label: '✦',
            onSelect: () => startMove(),
          },
        ];
      }
      return [];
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
        if (!cardA || !cardB || stagedDeviancePairs().length === 0) return [];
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
    const s = state();
    // Gesture-as-mode: clicking a + hex during choose-turn-order commits play-first and stages the slot
    if (s.phase.kind === 'choose-turn-order' && isHumanTurn()) {
      const valid = placementInfo().validRotationsFor(coord);
      const next = dispatch({ type: 'choose-turn-order', order: 'play-first' });
      if (next) {
        setSelectedSlot(coord);
        if (valid.length > 0) setSelectedRotation(valid[0]!);
      }
      return;
    }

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
      const kA = selectedBoardKey1();
      if (!kA || kA === key) {
        setSelectedBoardKey1(key);
        setSelectedBoardKey2(null);
      } else {
        const match = findLegalDevianceAction(legalActions(), kA, key);
        if (!match) return;
        setSelectedBoardKey2(key);
        setSelectedRotation(match.keyA === kA ? match.rotationA : match.rotationB);
        setRotation2(match.keyA === kA ? match.rotationB : match.rotationA);
      }
    }
  };

  const handleSelectHandCard = (cardId: number) => {
    const s = state();
    if (isHumanTurn() && s.phase.kind === 'setup-goal') {
      dispatch({ type: 'setup-goal', cardId });
      return;
    }
    if (isHumanTurn() && s.phase.kind === 'trim-hand') {
      dispatch({ type: 'discard-hand-card', cardId });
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

    if (s.phase.kind === 'setup-explorer' && explorerDraft()) {
      const draft = explorerDraft()!;
      dispatch({ type: 'setup-explorer', pos: draft.pos, facing: draft.facing });
      return;
    }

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
      if (power === 'stealth' && stealthDraft()) {
        const draft = stealthDraft()!;
        dispatch({ type: 'power-stealth', dest: draft.pos, facing: draft.facing });
      } else if (power === 'brawn' && selectedBoardKey1() && selectedSlot()) {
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

  // World-anchored on-board direct manipulation controls (Rotate / Flip / Confirm / Cancel)
  const stagedOverlay = createMemo<StagedHexOverlay | null>(() => {
    const s = state();
    if (isReplayMode() || !isHumanTurn()) return null;

    if (s.phase.kind === 'setup-explorer') {
      const draft = explorerDraft();
      if (!draft) return null;
      return {
        kind: 'tile',
        pos: draft.pos,
        facing: draft.facing,
        confirmLabel: 'Place Explorer',
        onFlip: () => setExplorerDraft({ pos: draft.pos, facing: flipFacing(draft.facing) }),
        onConfirm: confirmStagedPreview,
        onCancel: clearDrafts,
      };
    }

    if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
      const slot = selectedSlot();
      if (!slot || selectedHandCardId() === null) return null;
      const valid = placementInfo().validRotationsFor(slot);
      return {
        kind: 'card',
        coord: slot,
        confirmLabel: s.phase.kind === 'setup-place' ? 'Place Card' : 'Play Card',
        canRotate: valid.length > 1,
        onRotateLeft: () => rotatePreview(-1),
        onRotateRight: () => rotatePreview(1),
        onConfirm: confirmStagedPreview,
        onCancel: clearDrafts,
      };
    }

    if (s.phase.kind === 'resolve-power') {
      const power = s.phase.pending.power;
      if (power === 'stealth') {
        const draft = stealthDraft();
        if (!draft) return null;
        return {
          kind: 'tile',
          pos: draft.pos,
          facing: draft.facing,
          confirmLabel: 'Jump Here',
          onFlip: () => setStealthDraft({ pos: draft.pos, facing: flipFacing(draft.facing) }),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
      if (power === 'brawn' && selectedBoardKey1() && selectedSlot()) {
        const slot = selectedSlot()!;
        const valid = placementInfo().validRotationsFor(slot);
        return {
          kind: 'card',
          coord: slot,
          confirmLabel: 'Move Card',
          canRotate: valid.length > 1,
          onRotateLeft: () => rotatePreview(-1),
          onRotateRight: () => rotatePreview(1),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
      if (power === 'logic' && selectedBoardKey1()) {
        const placed = s.board[selectedBoardKey1()!];
        if (!placed) return null;
        return {
          kind: 'card',
          coord: placed.coord,
          confirmLabel: 'Rotate Card',
          canRotate: stagedBoardCardRotations().length > 1,
          onRotateLeft: () => rotatePreview(-1),
          onRotateRight: () => rotatePreview(1),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
      if (power === 'creativity' && selectedBoardKey1() && selectedHandCardId() !== null) {
        const placed = s.board[selectedBoardKey1()!];
        if (!placed) return null;
        return {
          kind: 'card',
          coord: placed.coord,
          confirmLabel: 'Exchange',
          canRotate: stagedBoardCardRotations().length > 1,
          onRotateLeft: () => rotatePreview(-1),
          onRotateRight: () => rotatePreview(1),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
      if (
        power === 'deviance' &&
        selectedBoardKey1() &&
        selectedBoardKey2() &&
        stagedDeviancePairs().length > 0
      ) {
        const cardB = s.board[selectedBoardKey2()!];
        if (!cardB) return null;
        return {
          kind: 'deviance',
          coord: cardB.coord,
          onRotateA: () => rotateDevianceCard('A', 1),
          onRotateB: () => rotateDevianceCard('B', 1),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
    }

    return null;
  });

  const handleGlobalKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      if (inspectedCard() !== null) {
        setInspectedCard(null);
        return;
      }
      if (showHowToPlay()) {
        setShowHowToPlay(false);
        return;
      }
      if (historyOpen()) {
        setHistoryOpen(false);
        return;
      }
      if (isReplayMode()) {
        setReplayIndex(null);
        return;
      }
      clearDrafts();
      return;
    }

    if (shouldIgnoreGlobalShortcut(e)) return;

    if ((e.key === 'h' || e.key === 'H') && inspectedCard() === null && !showHowToPlay()) {
      e.preventDefault();
      setHistoryOpen((prev) => !prev);
      return;
    }

    if (showHowToPlay() || inspectedCard() !== null || isReplayMode()) return;
    const s = state();
    if (!isHumanTurn()) return;

    if (e.code === 'Space' && s.phase.kind === 'move') {
      const stepMoves = legalActions().filter((a) => a.type === 'step-move');
      if (stepMoves.length === 1) {
        e.preventDefault();
        dispatch(stepMoves[0]!);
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
    } else if (e.key === 'Enter' && stagedOverlay() !== null) {
      e.preventDefault();
      confirmStagedPreview();
    }
  };

  onSettled(() => {
    window.addEventListener('keydown', handleGlobalKeyDown);
    return () => window.removeEventListener('keydown', handleGlobalKeyDown);
  });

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

  const dockPlayer = createMemo(() => {
    const s = displayedState();
    if (!isReplayMode() && isHumanTurn() && actingPlayer()) return actingPlayer()!;
    const firstHuman = s.players.find((p) => p.control === 'human');
    return firstHuman ?? s.players[s.activePlayerIndex]!;
  });

  const isHandElevated = createMemo(() => {
    if (isReplayMode() || !isHumanTurn()) return false;
    const phase = state().phase;
    return (
      phase.kind === 'setup-goal' ||
      phase.kind === 'trim-hand' ||
      (phase.kind === 'resolve-power' &&
        (phase.pending.power === 'philosophy' || phase.pending.power === 'lust'))
    );
  });

  return (
    <div class={styles.playViewport}>
      {/* Full-bleed hex tabletop */}
      <main class={styles.boardCanvas}>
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
          stagedOverlay={stagedOverlay()}
          goalPowerFilter={goalFilter()}
          cardTitleOverrides={cardFaceOverrides().titleOverrides}
          cardBlurbOverrides={cardFaceOverrides().blurbOverrides}
        />
      </main>

      {/* Top-left floating Score Strip */}
      <FloatingScoreStrip
        state={displayedState()}
        aiThinking={aiThinking()}
        isReplayMode={isReplayMode()}
        onInspectGoalCard={(cardId, ownerName) =>
          setInspectedCard({ cardId, subtitle: `${ownerName}'s Goal card` })
        }
      />

      {/* Top-right floating Utility & Menu Bar */}
      <TableMenuBar
        canUndo={history().length > 0}
        historyOpen={historyOpen()}
        historyCount={history().length}
        aiSpeed={aiSpeed()}
        highlightGoalMatches={highlightGoalMatches()}
        settingsHref={settingsHref()}
        homeHref={paths()}
        activeRulesSummary={activeRulesSummary()}
        onUndo={handleUndo}
        onToggleHistory={() => setHistoryOpen((prev) => !prev)}
        onChangeAiSpeed={(next) => {
          setAiSpeed(next);
          setSearch({ speed: next === 'normal' ? undefined : next }, { replace: true });
        }}
        onToggleHighlightGoals={(checked) => {
          setHighlightGoalMatches(checked);
          setSearch({ goals: checked ? undefined : false }, { replace: true });
        }}
        onOpenHowToPlay={() => setShowHowToPlay(true)}
      />

      {/* Transient contextual turn prompt */}
      <TurnPromptPill
        state={displayedState()}
        actingPlayer={actingPlayer()}
        isHumanTurn={isHumanTurn()}
        errorMsg={errorMsg()}
        policyViolations={policyViolations()}
        aiSpeed={aiSpeed()}
        aiThinking={aiThinking()}
        replayIndex={replayIndex()}
        historyLength={history().length}
        legalActions={legalActions()}
        currentMoveStep={currentMoveStep()}
        selectedHandCardId={selectedHandCardId()}
        selectedBoardKey1={selectedBoardKey1()}
        selectedBoardKey2={selectedBoardKey2()}
        titleOverrides={cardFaceOverrides().titleOverrides}
        blurbOverrides={cardFaceOverrides().blurbOverrides}
        onDispatch={(act) => {
          dispatch(act);
        }}
        onPlayAgain={handlePlayAgain}
        savedReplayId={savedReplayId()}
        onSaveReplay={() => {
          void handleSaveReplay();
        }}
        onStepAi={() => {
          void stepAiOnce();
        }}
        onCancelAndPauseAi={handleCancelAndPauseAi}
        onExitReplay={() => setReplayIndex(null)}
        onBranchFromReplay={handleBranchFromReplay}
        onResetToCanonical={handleResetToCanonical}
      />

      {/* Bottom peeking tactile hand fan + Goal mini-card */}
      <FloatingHandDock
        player={dockPlayer()}
        state={displayedState()}
        selectedHandCardId={selectedHandCardId()}
        elevated={isHandElevated()}
        isReplayMode={isReplayMode()}
        titleOverrides={cardFaceOverrides().titleOverrides}
        blurbOverrides={cardFaceOverrides().blurbOverrides}
        onSelectHandCard={handleSelectHandCard}
        onInspectCard={(cardId, subtitle) => setInspectedCard({ cardId, subtitle })}
      />

      {/* Hidden-by-default Turn Log & Replay Drawer (H) */}
      <HistoryDrawer
        open={historyOpen()}
        state={displayedState()}
        historyLength={history().length}
        replayIndex={replayIndex()}
        onSetReplayIndex={setReplayIndex}
        onClose={() => setHistoryOpen(false)}
      />

      {/* Card Inspect Lightbox */}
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

      {/* How to Play Primer */}
      <Show when={showHowToPlay()}>
        <HowToPlayModal
          ruleset={displayedState().ruleset}
          targetPoints={displayedState().targetPoints}
          onClose={() => setShowHowToPlay(false)}
        />
      </Show>
    </div>
  );
}
