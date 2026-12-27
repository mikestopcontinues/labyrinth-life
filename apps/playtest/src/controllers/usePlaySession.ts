import {
  applyAction,
  CANONICAL_ONLINE_RULESET,
  createGame,
  getActingPlayerIndex,
  getDefaultTargetPoints,
  getLegalActions,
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
  reuseImmutableCardsById,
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
  const [state, setState] = createSignal<GameState>(
    createGame({
      seed: initialConfig.seed,
      players: initialConfig.players,
      targetPoints: initialConfig.targetPoints,
      ruleset: initialConfig.safeEngineRuleset,
    }),
  );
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
    const deck = await fetchOrStoreDeck(cfg.seed, controller.signal);
    if (disposed || reqSeq !== configReqSeq || controller.signal.aborted) return;
    if (activeConfigController === controller) {
      activeConfigController = null;
    }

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
    setState(
      createGame({
        seed: cfg.seed,
        players: cfg.players,
        targetPoints: cfg.targetPoints,
        ruleset: cfg.safeEngineRuleset,
        deck,
      }),
    );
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

  const dispatch = (action: GameAction): GameState | null => {
    const curr = state();
    const res = applyAction(curr, action);
    if (!res.ok) {
      setErrorMsg(res.error.message);
      return null;
    }
    const nextState = reuseImmutableCardsById(res.value, curr.cardsById);
    const prevActionCount = recordedActions().length;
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
    const canonicalCardsById = curr.cardsById;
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
      curr = reuseImmutableCardsById(res.value, canonicalCardsById);
    }
    setReplayIndex(null);
    setHistory((h) => appendHistorySequence(h, snapshots));
    setRecordedActions((acts) => [...acts, ...actions]);
    setSavedReplayId(null);
    setState(curr);
    hooks.onClearDrafts();
    return curr;
  };

  const handleSaveReplay = async () => {
    const outcome = await saveOrDownloadReplay({
      state: state(),
      seed: seed(),
      recordedActions: recordedActions(),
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

  const handleUndo = () => {
    hooks.onCancelAi();
    setReplayIndex(null);
    const h = history();
    if (h.length === 0) return;

    const hasHumans = state().players.some((p) => p.control === 'human');
    if (hasHumans && aiSpeed() !== 'paused') {
      const sliced = sliceHistoryAndActions(h, recordedActions(), findHumanUndoIndex(h));
      if (!sliced) return;
      setHistory(sliced.nextHistory);
      setRecordedActions(sliced.nextActions);
      setSavedReplayId(null);
      setState(sliced.targetState);
      hooks.onClearDrafts();
      return;
    }

    if (aiSpeed() !== 'paused') {
      persistPausedSpeed();
    }
    const sliced = sliceHistoryAndActions(h, recordedActions(), h.length - 1);
    if (!sliced) return;
    setHistory(sliced.nextHistory);
    setRecordedActions(sliced.nextActions);
    setSavedReplayId(null);
    setState(sliced.targetState);
    hooks.onClearDrafts();
  };

  const handleBranchFromReplay = () => {
    const idx = replayIndex();
    if (idx === null) return;
    const sliced = sliceHistoryAndActions(history(), recordedActions(), idx);
    if (!sliced) {
      setReplayIndex(null);
      return;
    }
    hooks.onCancelAi();
    setHistory(sliced.nextHistory);
    setRecordedActions(sliced.nextActions);
    setSavedReplayId(null);
    setState(sliced.targetState);
    setReplayIndex(null);
    hooks.onClearDrafts();
    const actorIdx = getActingPlayerIndex(sliced.targetState);
    const actor = actorIdx >= 0 ? sliced.targetState.players[actorIdx] : null;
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
