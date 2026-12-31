import {
  diffRulesetFromBase,
  getActingPlayerIndex,
  getDefaultTargetPoints,
  type CardDef,
  type GameAction,
  type GameState,
  type OnlinePolicyViolation,
  type PlayerConfig,
  type RulesetConfig,
} from '@lablife/engine';
import { useNavigate, useSearchParams } from '@solidjs/router';
import { createEffect, createMemo, createSignal, onCleanup, untrack } from 'solid-js';
import { PLAYTEST_CANONICAL_RULESET } from '../lockedRulesetAxes';
import {
  appendHistoryEntry,
  appendHistorySequence,
  getLogicalPlayerCount,
  sliceHistoryAndActions,
  type HistoryEntry,
} from '../playHelpers';
import { clearResumeSummary, writeResumeSummary } from '../prefs';
import { paths } from '../router';
import { getCardFacePowerOverrides } from '../rulesetCardCopy';
import { serializePlaySearch, snapshotPlaySearch, type AiSpeed } from '../search';
import { getAiWorkerClient } from '../worker/aiWorkerClient';
import {
  derivePlayInteractionMode,
  fetchOrStoreDeck,
  findHumanUndoIndex,
  formatActiveRulesSummary,
  hasAlphaZeroSeat,
  resolvePlaySessionConfig,
  rollRandomSeed,
  saveOrDownloadReplay,
  type PlayInteractionMode,
  type ResolvedPlaySessionConfig,
} from './playSessionHelpers';
import { MpTableSessionAdapter, type TableSessionAdapter } from './tableSessionAdapter';

export interface PlaySessionHooks {
  readonly onCancelAi: () => void;
  readonly onResetAiTurnSeq: () => void;
  readonly onClearDrafts: () => void;
  readonly onResetHandSelection: () => void;
}

export function usePlaySession(hooks: PlaySessionHooks) {
  const [search, setSearch] = useSearchParams(paths.play);
  const navigate = useNavigate();

  const initialConfig = untrack(() =>
    resolvePlaySessionConfig(search, search.seed ?? rollRandomSeed()),
  );

  const [seed, setSeed] = createSignal(initialConfig.seed);
  const [basePreset, setBasePreset] = createSignal<RulesetConfig>(initialConfig.basePreset);
  const [playerConfigs, setPlayerConfigs] = createSignal<readonly PlayerConfig[]>(
    initialConfig.players,
  );
  const [ruleset, setRuleset] = createSignal<RulesetConfig>(initialConfig.ruleset);
  const [policyViolations, setPolicyViolations] = createSignal<readonly OnlinePolicyViolation[]>(
    initialConfig.policyViolations,
  );
  const [configLoading, setConfigLoading] = createSignal(false);

  const initialSession: TableSessionAdapter = MpTableSessionAdapter.create({
    seed: initialConfig.seed,
    players: initialConfig.players,
    targetPoints: initialConfig.targetPoints,
    ruleset: initialConfig.safeEngineRuleset,
  });
  const initialState = initialSession.getState();

  const [gameSession, setGameSession] = createSignal<TableSessionAdapter>(initialSession);
  const [state, setState] = createSignal<GameState>(initialState);
  const [activeConfigKey, setActiveConfigKey] = createSignal(initialConfig.configKey);

  const [history, setHistory] = createSignal<HistoryEntry[]>([]);
  const [savedReplayId, setSavedReplayId] = createSignal<string | null>(null);
  const [replayIndex, setReplayIndexSignal] = createSignal<number | null>(null);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [aiSpeed, setAiSpeedSignal] = createSignal<AiSpeed>(initialConfig.speed);
  const [highlightGoalMatches, setHighlightGoalMatches] = createSignal(initialConfig.goals);

  // Authoritative synchronous controller state (SolidJS 2 batches signal writes to microtasks).
  let activeSession: TableSessionAdapter = initialSession;
  let latestState: GameState = initialState;
  let latestHistory: HistoryEntry[] = [];
  let latestRecordedActions: GameAction[] = [];
  let latestPolicyViolations: readonly OnlinePolicyViolation[] = initialConfig.policyViolations;
  let latestReplayIndex: number | null = null;
  let latestConfigLoading = false;
  let latestAiSpeed: AiSpeed = initialConfig.speed;

  let configReqSeq = 0;
  let activeConfigController: AbortController | null = null;
  let disposed = false;
  const pendingDisposals = new Set<TableSessionAdapter>();

  const scheduleSessionDispose = (sess: TableSessionAdapter) => {
    pendingDisposals.add(sess);
    queueMicrotask(() => {
      if (pendingDisposals.delete(sess)) {
        sess.dispose();
      }
    });
  };

  const setReplayIndex = (next: number | null) => {
    latestReplayIndex = next;
    setReplayIndexSignal(next);
  };

  const setAiSpeedState = (next: AiSpeed) => {
    latestAiSpeed = next;
    setAiSpeedSignal(next);
  };

  const setConfigLoadingState = (loading: boolean) => {
    latestConfigLoading = loading;
    setConfigLoading(loading);
  };

  const getAuthoritativeInteractionMode = (): PlayInteractionMode =>
    derivePlayInteractionMode({
      policyViolations: latestPolicyViolations,
      configLoading: latestConfigLoading,
      replayIndex: latestReplayIndex,
      state: latestState,
    });

  onCleanup(() => {
    disposed = true;
    if (activeConfigController) {
      activeConfigController.abort();
      activeConfigController = null;
    }
    for (const pending of pendingDisposals) {
      pending.dispose();
    }
    pendingDisposals.clear();
    activeSession.dispose();
  });

  const interactionMode = createMemo<PlayInteractionMode>(() =>
    derivePlayInteractionMode({
      policyViolations: policyViolations(),
      configLoading: configLoading(),
      replayIndex: replayIndex(),
      state: state(),
    }),
  );

  const isReplayMode = createMemo(() => interactionMode().kind === 'replay');
  const displayedState = createMemo<GameState>(() => {
    const mode = interactionMode();
    if (mode.kind !== 'replay') return state();
    return history()[mode.replayIndex]?.state ?? state();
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

  const activeRulesSummary = createMemo(() => formatActiveRulesSummary(ruleset(), basePreset()));
  const activeRuleDiffCount = createMemo(
    () => diffRulesetFromBase(ruleset(), PLAYTEST_CANONICAL_RULESET).length,
  );
  const cardFaceOverrides = createMemo(() => getCardFacePowerOverrides(displayedState().ruleset));

  // Pre-warm the AlphaZero worker + weights ONLY when the active game has an `az-*` seat.
  createEffect(
    () => ({
      players: playerConfigs(),
      gated: policyViolations().length > 0,
    }),
    ({ players, gated }) => {
      if (!gated && hasAlphaZeroSeat(players)) {
        getAiWorkerClient().warmUp();
      }
    },
  );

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

  const applyUrlConfig = async (cfg: ResolvedPlaySessionConfig) => {
    const reqSeq = ++configReqSeq;
    if (activeConfigController) {
      activeConfigController.abort();
    }
    const controller = new AbortController();
    activeConfigController = controller;
    hooks.onCancelAi();
    setReplayIndex(null);
    setConfigLoadingState(true);

    let deck: readonly CardDef[] | undefined;
    try {
      deck = await fetchOrStoreDeck(cfg.seed, controller.signal);
    } catch (err) {
      if (disposed || reqSeq !== configReqSeq || controller.signal.aborted) return;
      if (activeConfigController === controller) {
        activeConfigController = null;
      }
      setConfigLoadingState(false);
      setErrorMsg(err instanceof Error ? err.message : 'Failed to load deck for configuration.');
      return;
    }
    if (disposed || reqSeq !== configReqSeq || controller.signal.aborted) return;
    if (activeConfigController === controller) {
      activeConfigController = null;
    }

    let nextSession: TableSessionAdapter | null = null;
    let nextState: GameState;
    try {
      nextSession = MpTableSessionAdapter.create({
        seed: cfg.seed,
        players: cfg.players,
        targetPoints: cfg.targetPoints,
        ruleset: cfg.safeEngineRuleset,
        deck,
      });
      nextState = nextSession.getState();
    } catch (err) {
      nextSession?.dispose();
      setConfigLoadingState(false);
      setErrorMsg(err instanceof Error ? err.message : 'Failed to initialize game session.');
      return;
    }

    const prevSession = activeSession;
    activeSession = nextSession;
    latestState = nextState;
    latestHistory = [];
    latestRecordedActions = [];
    latestPolicyViolations = cfg.policyViolations;
    latestReplayIndex = null;
    latestConfigLoading = false;

    setErrorMsg(null);
    setConfigLoading(false);
    setActiveConfigKey(cfg.configKey);
    setSeed(cfg.seed);
    setBasePreset(cfg.basePreset);
    setPlayerConfigs(cfg.players);
    setRuleset(cfg.ruleset);
    setPolicyViolations(cfg.policyViolations);
    hooks.onResetAiTurnSeq();
    setHistory([]);
    setSavedReplayId(null);
    setReplayIndexSignal(null);
    setGameSession(nextSession);
    setState(nextState);
    // Defer WASM free until after SolidJS 2 flushes `setGameSession(nextSession)`.
    scheduleSessionDispose(prevSession);
    hooks.onResetHandSelection();
    hooks.onClearDrafts();
  };

  createEffect(
    () => snapshotPlaySearch(search),
    (urlSearch) => {
      const nextSpeed: AiSpeed = urlSearch.speed ?? 'normal';
      if (nextSpeed !== latestAiSpeed) {
        setAiSpeedState(nextSpeed);
      }
      const nextGoals = urlSearch.goals ?? true;
      if (nextGoals !== untrack(highlightGoalMatches)) {
        setHighlightGoalMatches(nextGoals);
      }
      if (!urlSearch.seed) return;

      const resolved = resolvePlaySessionConfig(urlSearch, urlSearch.seed);
      if (resolved.configKey !== untrack(activeConfigKey)) {
        void applyUrlConfig(resolved);
      } else if (activeConfigController !== null) {
        // Cancel any in-flight A -> B fetch when navigating back to A before B resolves.
        configReqSeq += 1;
        activeConfigController.abort();
        activeConfigController = null;
        setConfigLoadingState(false);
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
    const mode = interactionMode();
    const sess = gameSession();
    // Subscribe to state() so legalActions recomputes after every turn transition.
    void state();
    if (mode.kind !== 'live-human') {
      return [];
    }
    return sess.legalActions();
  });

  const applyLiveAction = (
    action: GameAction,
    expectedMode: 'live-human' | 'live-ai',
  ): GameState | null => {
    if (getAuthoritativeInteractionMode().kind !== expectedMode) {
      return null;
    }
    const curr = latestState;
    const sess = activeSession;
    const prevActionCount = sess.actionCount();
    const res = sess.applyAction(action);
    if (!res.ok) {
      setErrorMsg(res.error.message);
      return null;
    }
    const nextState = res.value;
    latestState = nextState;
    latestHistory = appendHistoryEntry(latestHistory, curr, prevActionCount);
    latestRecordedActions = [...latestRecordedActions, action];
    setReplayIndex(null);
    setHistory(latestHistory);
    setSavedReplayId(null);
    setState(nextState);
    hooks.onClearDrafts();
    return nextState;
  };

  const dispatch = (action: GameAction): GameState | null => applyLiveAction(action, 'live-human');

  const dispatchAi = (action: GameAction): GameState | null => applyLiveAction(action, 'live-ai');

  const dispatchSequence = (actions: readonly GameAction[]): GameState | null => {
    if (getAuthoritativeInteractionMode().kind !== 'live-human') {
      return null;
    }
    if (actions.length === 0) return latestState;
    let curr = latestState;
    const sess = activeSession;
    const baseActionCount = sess.actionCount();
    const snapshots: HistoryEntry[] = [];
    const rollback = (message: string): null => {
      if (sess.actionCount() !== baseActionCount) {
        try {
          sess.rewindTo(baseActionCount);
        } catch (rollbackErr) {
          setErrorMsg(
            rollbackErr instanceof Error
              ? `${message} (rollback failed: ${rollbackErr.message})`
              : message,
          );
          return null;
        }
      }
      setErrorMsg(message);
      return null;
    };

    try {
      for (let i = 0; i < actions.length; i += 1) {
        const act = actions[i]!;
        const res = sess.applyAction(act);
        if (!res.ok) {
          return rollback(res.error.message);
        }
        snapshots.push({ state: curr, actionCount: baseActionCount + i });
        curr = res.value;
      }
    } catch (err) {
      return rollback(err instanceof Error ? err.message : 'Failed to apply action sequence.');
    }
    latestState = curr;
    latestHistory = appendHistorySequence(latestHistory, snapshots);
    latestRecordedActions = [...latestRecordedActions, ...actions];
    setReplayIndex(null);
    setHistory(latestHistory);
    setSavedReplayId(null);
    setState(curr);
    hooks.onClearDrafts();
    return curr;
  };

  const toReplayJson = (): string => activeSession.toReplayJson();
  const getLatestState = (): GameState => latestState;

  const handleSaveReplay = async () => {
    const outcome = await saveOrDownloadReplay({
      seed: seed(),
      getReplayJson: toReplayJson,
    });
    if (!outcome.ok) {
      setErrorMsg(outcome.error);
      return;
    }
    if (outcome.savedId !== null) {
      setSavedReplayId(outcome.savedId);
    }
  };

  const persistPausedSpeed = () => {
    setAiSpeedState('paused');
    setSearch({ speed: 'paused' }, { replace: true });
  };

  const applyRewind = (targetIdx: number): GameState | null => {
    const sliced = sliceHistoryAndActions(latestHistory, latestRecordedActions, targetIdx);
    if (!sliced) return null;
    const rewoundState = activeSession.rewindTo(sliced.nextActions.length);
    latestState = rewoundState;
    latestHistory = sliced.nextHistory;
    latestRecordedActions = sliced.nextActions;
    setHistory(latestHistory);
    setSavedReplayId(null);
    setState(rewoundState);
    hooks.onClearDrafts();
    return rewoundState;
  };

  const handleUndo = () => {
    const mode = getAuthoritativeInteractionMode();
    if (mode.kind === 'policy-blocked' || mode.kind === 'config-loading') return;
    hooks.onCancelAi();
    setReplayIndex(null);
    const h = latestHistory;
    if (h.length === 0) return;

    const hasHumans = latestState.players.some((p) => p.control === 'human');
    if (hasHumans && latestAiSpeed !== 'paused') {
      applyRewind(findHumanUndoIndex(h));
      return;
    }

    if (latestAiSpeed !== 'paused') {
      persistPausedSpeed();
    }
    applyRewind(h.length - 1);
  };

  const handleBranchFromReplay = () => {
    const mode = getAuthoritativeInteractionMode();
    if (mode.kind === 'policy-blocked' || mode.kind === 'config-loading') return;
    const idx = latestReplayIndex;
    if (idx === null) return;
    hooks.onCancelAi();
    const targetState = applyRewind(idx);
    setReplayIndex(null);
    if (!targetState) return;
    const actorIdx = getActingPlayerIndex(targetState);
    const actor = actorIdx >= 0 ? targetState.players[actorIdx] : null;
    if (actor && actor.control !== 'human' && latestAiSpeed !== 'paused') {
      persistPausedSpeed();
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
          targetPoints: latestState.targetPoints,
          speed: latestAiSpeed,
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
          ruleset: PLAYTEST_CANONICAL_RULESET,
          basePreset: PLAYTEST_CANONICAL_RULESET,
          players: playerConfigs(),
          targetPoints: getDefaultTargetPoints(playerConfigs().length, PLAYTEST_CANONICAL_RULESET),
          speed: latestAiSpeed,
          goals: highlightGoalMatches(),
        }),
      ),
      { replace: true },
    );
  };

  const changeAiSpeed = (next: AiSpeed) => {
    setAiSpeedState(next);
    setSearch({ speed: next === 'normal' ? undefined : next }, { replace: true });
  };

  const toggleHighlightGoals = (checked: boolean) => {
    setHighlightGoalMatches(checked);
    setSearch({ goals: checked ? undefined : false }, { replace: true });
  };

  return {
    gameSession,
    seed,
    playerCount: () => getLogicalPlayerCount(displayedState()),
    ruleset,
    toReplayJson,
    getLatestState,
    state,
    displayedState,
    interactionMode,
    history,
    savedReplayId,
    setSavedReplayId,
    replayIndex,
    setReplayIndex,
    isReplayMode,
    errorMsg,
    setErrorMsg,
    policyViolations,
    aiSpeed,
    highlightGoalMatches,
    settingsHref,
    activeRulesSummary,
    activeRuleDiffCount,
    cardFaceOverrides,
    actingPlayer,
    isHumanTurn,
    legalActions,
    dispatch,
    dispatchAi,
    dispatchSequence,
    handleSaveReplay,
    handleUndo,
    handleBranchFromReplay,
    handlePlayAgain,
    handleResetToCanonical,
    changeAiSpeed,
    toggleHighlightGoals,
    persistPausedSpeed,
  };
}
