import {
  CANONICAL_ONLINE_RULESET,
  GameSessionClient,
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
import {
  appendHistoryEntry,
  appendHistorySequence,
  getLogicalPlayerCount,
  sliceHistoryAndActions,
  type HistoryEntry,
} from '../playHelpers';
import { clearResumeSummary, writeResumeSummary } from '../prefs';
import { paths } from '../routes';
import { getCardFacePowerOverrides } from '../rulesetCardCopy';
import { serializePlaySearch, type AiSpeed } from '../search';
import { getAiWorkerClient } from '../worker/aiWorkerClient';
import {
  fetchOrStoreDeck,
  findHumanUndoIndex,
  formatActiveRulesSummary,
  hasAlphaZeroSeat,
  resolvePlaySessionConfig,
  rollRandomSeed,
  saveOrDownloadReplay,
  type ResolvedPlaySessionConfig,
} from './playSessionHelpers';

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
  const initialSession = GameSessionClient.create({
    seed: initialConfig.seed,
    players: initialConfig.players,
    targetPoints: initialConfig.targetPoints,
    ruleset: initialConfig.safeEngineRuleset,
  });
  const [gameSession, setGameSession] = createSignal<GameSessionClient>(initialSession);
  const [state, setState] = createSignal<GameState>(initialSession.getState());
  const [activeConfigKey, setActiveConfigKey] = createSignal(initialConfig.configKey);

  const [history, setHistory] = createSignal<HistoryEntry[]>([]);
  const [recordedActions, setRecordedActions] = createSignal<GameAction[]>([]);
  const [savedReplayId, setSavedReplayId] = createSignal<string | null>(null);
  const [replayIndex, setReplayIndex] = createSignal<number | null>(null);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [aiSpeed, setAiSpeed] = createSignal<AiSpeed>(initialConfig.speed);
  const [highlightGoalMatches, setHighlightGoalMatches] = createSignal(initialConfig.goals);

  let configReqSeq = 0;
  let activeConfigController: AbortController | null = null;
  const initialDeckController = new AbortController();
  let disposed = false;

  onCleanup(() => {
    disposed = true;
    initialDeckController.abort();
    if (activeConfigController) {
      activeConfigController.abort();
      activeConfigController = null;
    }
    untrack(gameSession).dispose();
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

  const activeRulesSummary = createMemo(() => formatActiveRulesSummary(ruleset(), basePreset()));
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

  // Persist initial seed in SQLite deck store
  void fetchOrStoreDeck(initialConfig.seed, initialDeckController.signal);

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
    let deck: readonly CardDef[] | undefined;
    try {
      deck = await fetchOrStoreDeck(cfg.seed, controller.signal);
    } catch (err) {
      if (disposed || reqSeq !== configReqSeq || controller.signal.aborted) return;
      setErrorMsg(err instanceof Error ? err.message : 'Failed to load deck for configuration.');
      return;
    }
    if (disposed || reqSeq !== configReqSeq || controller.signal.aborted) return;
    if (activeConfigController === controller) {
      activeConfigController = null;
    }

    let nextSession: GameSessionClient | null = null;
    let nextState: GameState;
    try {
      nextSession = GameSessionClient.create({
        seed: cfg.seed,
        players: cfg.players,
        targetPoints: cfg.targetPoints,
        ruleset: cfg.safeEngineRuleset,
        deck,
      });
      nextState = nextSession.getState();
    } catch (err) {
      nextSession?.dispose();
      setErrorMsg(err instanceof Error ? err.message : 'Failed to initialize game session.');
      return;
    }
    const prevSession = untrack(gameSession);

    setActiveConfigKey(cfg.configKey);
    setSeed(cfg.seed);
    setBasePreset(cfg.basePreset);
    setPlayerConfigs(cfg.players);
    setRuleset(cfg.ruleset);
    setPolicyViolations(cfg.policyViolations);
    hooks.onResetAiTurnSeq();
    setHistory([]);
    setRecordedActions([]);
    setSavedReplayId(null);
    setGameSession(nextSession);
    setState(nextState);
    prevSession.dispose();
    hooks.onResetHandSelection();
    hooks.onClearDrafts();
  };

  createEffect(
    () => ({
      seed: search.seed,
      kit: search.kit,
      rules: search.rules,
      playmat: search.playmat,
      players: search.players,
      ai: search.ai,
      seats: search.seats,
      names: search.names,
      target: search.target,
      speed: search.speed,
      goals: search.goals,
    }),
    (urlSearch) => {
      const nextSpeed: AiSpeed = urlSearch.speed ?? 'normal';
      if (nextSpeed !== untrack(aiSpeed)) {
        setAiSpeed(nextSpeed);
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
    const sess = gameSession();
    if (
      isReplayMode() ||
      policyViolations().length > 0 ||
      s.phase.kind === 'game-over' ||
      !isHumanTurn()
    ) {
      return [];
    }
    return sess.legalActions();
  });

  const dispatch = (action: GameAction): GameState | null => {
    const curr = state();
    const sess = untrack(gameSession);
    const prevActionCount = sess.actionCount();
    const res = sess.applyAction(action);
    if (!res.ok) {
      setErrorMsg(res.error.message);
      return null;
    }
    const nextState = res.value;
    setReplayIndex(null);
    setHistory((h) => appendHistoryEntry(h, curr, prevActionCount));
    setRecordedActions((acts) => [...acts, action]);
    setSavedReplayId(null);
    setState(nextState);
    hooks.onClearDrafts();
    return nextState;
  };

  const dispatchSequence = (actions: readonly GameAction[]): GameState | null => {
    let curr = state();
    const sess = untrack(gameSession);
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
    setReplayIndex(null);
    setHistory((h) => appendHistorySequence(h, snapshots));
    setRecordedActions((acts) => [...acts, ...actions]);
    setSavedReplayId(null);
    setState(curr);
    hooks.onClearDrafts();
    return curr;
  };

  const toReplayJson = (): string => untrack(gameSession).toReplayJson();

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
    setAiSpeed('paused');
    setSearch({ speed: 'paused' }, { replace: true });
  };

  const applyRewind = (targetIdx: number): GameState | null => {
    const sliced = sliceHistoryAndActions(history(), recordedActions(), targetIdx);
    if (!sliced) return null;
    const rewoundState = untrack(gameSession).rewindTo(sliced.nextActions.length);
    setHistory(sliced.nextHistory);
    setRecordedActions(sliced.nextActions);
    setSavedReplayId(null);
    setState(rewoundState);
    hooks.onClearDrafts();
    return rewoundState;
  };

  const handleUndo = () => {
    hooks.onCancelAi();
    setReplayIndex(null);
    const h = history();
    if (h.length === 0) return;

    const hasHumans = state().players.some((p) => p.control === 'human');
    if (hasHumans && aiSpeed() !== 'paused') {
      applyRewind(findHumanUndoIndex(h));
      return;
    }

    if (aiSpeed() !== 'paused') {
      persistPausedSpeed();
    }
    applyRewind(h.length - 1);
  };

  const handleBranchFromReplay = () => {
    const idx = replayIndex();
    if (idx === null) return;
    hooks.onCancelAi();
    const targetState = applyRewind(idx);
    setReplayIndex(null);
    if (!targetState) return;
    const actorIdx = getActingPlayerIndex(targetState);
    const actor = actorIdx >= 0 ? targetState.players[actorIdx] : null;
    if (actor && actor.control !== 'human' && aiSpeed() !== 'paused') {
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

  const changeAiSpeed = (next: AiSpeed) => {
    setAiSpeed(next);
    setSearch({ speed: next === 'normal' ? undefined : next }, { replace: true });
  };

  const toggleHighlightGoals = (checked: boolean) => {
    setHighlightGoalMatches(checked);
    setSearch({ goals: checked ? undefined : false }, { replace: true });
  };

  return {
    gameSession,
    toReplayJson,
    state,
    displayedState,
    history,
    savedReplayId,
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
    cardFaceOverrides,
    actingPlayer,
    isHumanTurn,
    legalActions,
    dispatch,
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
