import { goto } from '$app/navigation';
import { page } from '$app/state';
import { CANONICAL_RULESET_SPEC, type RulesetSpec } from '@lablife/contract';
import {
  diffRulesetFromBase,
  getActingPlayerIndex,
  type CardDef,
  type GameAction,
  type GameState,
  type PlayerConfig,
} from '@lablife/engine';
import { untrack } from 'svelte';
import * as v from 'valibot';
import {
  appendHistoryEntry,
  appendHistorySequence,
  sliceHistoryAndActions,
  type HistoryEntry,
} from '../playHelpers';
import { clearResumeSummary, writeResumeSummary } from '../prefs';
import { paths } from '../router';
import { getCardFacePowerOverrides } from '../rulesetCardCopy';
import {
  playSearchSchema,
  resolvePresetById,
  serializePlaySearch,
  type AiSpeed,
  type PlaySearch,
  type PlaySearchInput,
} from '../search';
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

const parsePlaySearchFromUrl = (url: {
  readonly searchParams: { readonly entries: () => IterableIterator<readonly [string, string]> };
}): PlaySearch => {
  const raw: Record<string, string> = {};
  for (const [k, val] of url.searchParams.entries()) {
    raw[k] = val;
  }
  return v.parse(playSearchSchema, raw);
};

const replacePlaySearchParams = (patch: Partial<PlaySearchInput>): void => {
  const params = new URLSearchParams(page.url.search);
  for (const [key, val] of Object.entries(patch)) {
    if (val === undefined || val === null || val === '') {
      params.delete(key);
    } else if (typeof val === 'boolean') {
      params.set(key, val ? '1' : '0');
    } else {
      params.set(key, String(val));
    }
  }
  const qs = params.toString();
  const nextHref = qs.length > 0 ? `${page.url.pathname}?${qs}` : page.url.pathname;
  void goto(nextHref, { replace: true, reset: false });
};

export function usePlaySession(hooks: PlaySessionHooks) {
  const initialSearch = untrack(() => parsePlaySearchFromUrl(page.url));
  const initialConfig = untrack(() =>
    resolvePlaySessionConfig(initialSearch, initialSearch.seed ?? rollRandomSeed()),
  );

  let seed = $state(initialConfig.seed);
  let basePresetId = $state(initialConfig.basePresetId);
  let playerConfigs = $state.raw<readonly PlayerConfig[]>(initialConfig.players);
  let ruleset = $state.raw<RulesetSpec>(initialConfig.ruleset);
  let configLoading = $state(false);

  const initialSession: TableSessionAdapter = MpTableSessionAdapter.create({
    seed: initialConfig.seed,
    players: initialConfig.players,
    targetPoints: initialConfig.targetPoints,
    ruleset: initialConfig.ruleset,
  });
  const initialGameSnapshot = initialSession.getState();

  let gameSession = $state.raw<TableSessionAdapter>(initialSession);
  let currentGame = $state.raw<GameState>(initialGameSnapshot);
  let activeConfigKey = $state(initialConfig.configKey);

  let history = $state.raw<HistoryEntry[]>([]);
  let savedReplayId = $state<string | null>(null);
  let replayIndex = $state<number | null>(null);
  let rewindEpoch = $state(0);
  let errorMsg = $state<string | null>(null);
  let aiSpeed = $state<AiSpeed>(initialConfig.speed);
  let highlightGoalMatches = $state(initialConfig.goals);

  let activeSession: TableSessionAdapter = initialSession;
  let latestGameSnapshot: GameState = initialGameSnapshot;
  let latestHistory: HistoryEntry[] = [];
  let latestRecordedActions: GameAction[] = [];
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
    replayIndex = next;
  };

  const setAiSpeedState = (next: AiSpeed) => {
    latestAiSpeed = next;
    aiSpeed = next;
  };

  const setConfigLoadingState = (loading: boolean) => {
    latestConfigLoading = loading;
    configLoading = loading;
  };

  const getAuthoritativeInteractionMode = (): PlayInteractionMode =>
    derivePlayInteractionMode({
      configLoading: latestConfigLoading,
      replayIndex: latestReplayIndex,
      state: latestGameSnapshot,
    });

  $effect(() => () => {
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

  // Normalize missing ?seed= once outside $effect so shared URLs stay reproducible.
  if (!initialSearch.seed && typeof window !== 'undefined') {
    queueMicrotask(() => {
      if (disposed) return;
      replacePlaySearchParams(
        serializePlaySearch({
          seed: initialConfig.seed,
          ruleset: initialConfig.ruleset,
          basePresetId: initialConfig.basePresetId,
          players: initialConfig.players,
          targetPoints: initialGameSnapshot.targetPoints,
          speed: initialConfig.speed,
          goals: initialConfig.goals,
        }),
      );
    });
  }

  const interactionMode = $derived<PlayInteractionMode>(
    derivePlayInteractionMode({
      configLoading,
      replayIndex,
      state: currentGame,
    }),
  );

  const isReplayMode = $derived(interactionMode.kind === 'replay');
  const displayedState = $derived.by<GameState>(() => {
    if (interactionMode.kind !== 'replay') return currentGame;
    return history[interactionMode.replayIndex]?.state ?? currentGame;
  });

  const currentPlayHref = $derived(
    paths.play(
      serializePlaySearch({
        seed,
        ruleset,
        basePresetId,
        players: playerConfigs,
        targetPoints: currentGame.targetPoints,
        speed: aiSpeed,
        goals: highlightGoalMatches,
      }),
    ),
  );

  const settingsHref = $derived(
    paths.settings(
      serializePlaySearch({
        seed,
        ruleset,
        basePresetId,
        players: playerConfigs,
        targetPoints: currentGame.targetPoints,
      }),
    ),
  );

  const presetName = $derived(resolvePresetById(basePresetId).name);
  const activeRulesSummary = $derived(formatActiveRulesSummary(ruleset, basePresetId));
  const activeRuleDiffCount = $derived(diffRulesetFromBase(ruleset, CANONICAL_RULESET_SPEC).length);
  const cardFaceOverrides = $derived(getCardFacePowerOverrides(displayedState.ruleset));

  $effect(() => {
    const players = playerConfigs;
    if (hasAlphaZeroSeat(players)) {
      untrack(() => {
        getAiWorkerClient().warmUp();
      });
    }
  });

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

    const syncUrlBackToActiveSession = () => {
      if (typeof window === 'undefined') return;
      replacePlaySearchParams(
        serializePlaySearch({
          seed,
          ruleset,
          basePresetId,
          players: playerConfigs,
          targetPoints: latestGameSnapshot.targetPoints,
          speed: latestAiSpeed,
          goals: highlightGoalMatches,
        }),
      );
    };

    let deck: readonly CardDef[] | undefined;
    try {
      deck = await fetchOrStoreDeck(cfg.seed, controller.signal);
    } catch (err) {
      if (disposed || reqSeq !== configReqSeq || controller.signal.aborted) return;
      if (activeConfigController === controller) {
        activeConfigController = null;
      }
      setConfigLoadingState(false);
      errorMsg = err instanceof Error ? err.message : 'Failed to load deck for configuration.';
      syncUrlBackToActiveSession();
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
        ruleset: cfg.ruleset,
        deck,
      });
      nextState = nextSession.getState();
    } catch (err) {
      nextSession?.dispose();
      setConfigLoadingState(false);
      errorMsg = err instanceof Error ? err.message : 'Failed to initialize game session.';
      syncUrlBackToActiveSession();
      return;
    }

    const prevSession = activeSession;
    activeSession = nextSession;
    latestGameSnapshot = nextState;
    latestHistory = [];
    latestRecordedActions = [];
    latestReplayIndex = null;
    latestConfigLoading = false;

    errorMsg = null;
    configLoading = false;
    activeConfigKey = cfg.configKey;
    seed = cfg.seed;
    basePresetId = cfg.basePresetId;
    playerConfigs = cfg.players;
    ruleset = cfg.ruleset;
    hooks.onResetAiTurnSeq();
    history = [];
    savedReplayId = null;
    replayIndex = null;
    gameSession = nextSession;
    currentGame = nextState;
    scheduleSessionDispose(prevSession);
    hooks.onResetHandSelection();
    hooks.onClearDrafts();
  };

  $effect(() => {
    const urlSearch = parsePlaySearchFromUrl(page.url);
    const nextSpeed: AiSpeed = urlSearch.speed ?? 'normal';
    const nextGoals = urlSearch.goals ?? true;
    untrack(() => {
      if (nextSpeed !== latestAiSpeed) {
        setAiSpeedState(nextSpeed);
      }
      if (nextGoals !== highlightGoalMatches) {
        highlightGoalMatches = nextGoals;
      }
      if (!urlSearch.seed) return;
      const resolved = resolvePlaySessionConfig(urlSearch, urlSearch.seed);
      if (resolved.configKey !== activeConfigKey) {
        void applyUrlConfig(resolved);
      } else if (activeConfigController !== null) {
        configReqSeq += 1;
        activeConfigController.abort();
        activeConfigController = null;
        setConfigLoadingState(false);
      }
    });
  });

  $effect(() => {
    const s = currentGame;
    const href = currentPlayHref;
    const name = presetName;
    untrack(() => {
      if (s.phase.kind === 'game-over') {
        clearResumeSummary();
        return;
      }
      const boardCount = Object.keys(s.board).length;
      if (s.turn > 0 || boardCount > 0) {
        writeResumeSummary({
          href,
          turn: s.turn,
          playerCount: s.players.length,
          boardCount,
          rulesetName: name,
          updatedAt: Date.now(),
        });
      }
    });
  });

  const actingIndex = $derived(getActingPlayerIndex(currentGame));
  const actingPlayer = $derived(
    actingIndex >= 0 ? (currentGame.players[actingIndex] ?? null) : null,
  );
  const isHumanTurn = $derived(actingPlayer?.control === 'human');

  const legalActions = $derived.by(() => {
    const mode = interactionMode;
    const sess = gameSession;
    const snapshot = currentGame;
    if (mode.kind !== 'live-human' || !snapshot) {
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
    const curr = latestGameSnapshot;
    const sess = activeSession;
    const prevActionCount = sess.actionCount();
    const res = sess.applyAction(action);
    if (!res.ok) {
      errorMsg = res.error.message;
      return null;
    }
    const nextState = res.value;
    latestGameSnapshot = nextState;
    latestHistory = appendHistoryEntry(latestHistory, curr, prevActionCount);
    latestRecordedActions = [...latestRecordedActions, action];
    setReplayIndex(null);
    history = latestHistory;
    savedReplayId = null;
    currentGame = nextState;
    hooks.onClearDrafts();
    return nextState;
  };

  const dispatch = (action: GameAction): GameState | null => applyLiveAction(action, 'live-human');
  const dispatchAi = (action: GameAction): GameState | null => applyLiveAction(action, 'live-ai');

  const dispatchSequence = (actions: readonly GameAction[]): GameState | null => {
    if (getAuthoritativeInteractionMode().kind !== 'live-human') {
      return null;
    }
    if (actions.length === 0) return latestGameSnapshot;
    let curr = latestGameSnapshot;
    const sess = activeSession;
    const baseActionCount = sess.actionCount();
    const snapshots: HistoryEntry[] = [];
    const rollback = (message: string): null => {
      if (sess.actionCount() !== baseActionCount) {
        try {
          sess.rewindTo(baseActionCount);
        } catch (rollbackErr) {
          errorMsg =
            rollbackErr instanceof Error
              ? `${message} (rollback failed: ${rollbackErr.message})`
              : message;
          return null;
        }
      }
      errorMsg = message;
      return null;
    };

    try {
      for (let i = 0; i < actions.length; i += 1) {
        const act = actions[i];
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
    latestGameSnapshot = curr;
    latestHistory = appendHistorySequence(latestHistory, snapshots);
    latestRecordedActions = [...latestRecordedActions, ...actions];
    setReplayIndex(null);
    history = latestHistory;
    savedReplayId = null;
    currentGame = curr;
    hooks.onClearDrafts();
    return curr;
  };

  const toReplayJson = (): string => activeSession.toReplayJson();
  const getLatestState = (): GameState => latestGameSnapshot;

  const handleSaveReplay = async () => {
    const outcome = await saveOrDownloadReplay({
      seed,
      getReplayJson: toReplayJson,
    });
    if (!outcome.ok) {
      errorMsg = outcome.error;
      return;
    }
    if (outcome.savedId !== null) {
      savedReplayId = outcome.savedId;
    }
  };

  const persistPausedSpeed = () => {
    setAiSpeedState('paused');
    replacePlaySearchParams({ speed: 'paused' });
  };

  const applyRewind = (targetIdx: number): GameState | null => {
    const sliced = sliceHistoryAndActions(latestHistory, latestRecordedActions, targetIdx);
    if (!sliced) return null;
    const rewoundState = activeSession.rewindTo(sliced.nextActions.length);
    latestGameSnapshot = rewoundState;
    latestHistory = sliced.nextHistory;
    latestRecordedActions = sliced.nextActions;
    history = latestHistory;
    savedReplayId = null;
    rewindEpoch += 1;
    currentGame = rewoundState;
    hooks.onClearDrafts();
    return rewoundState;
  };

  const handleUndo = () => {
    const mode = getAuthoritativeInteractionMode();
    if (mode.kind === 'config-loading') return;
    hooks.onCancelAi();
    setReplayIndex(null);
    const h = latestHistory;
    if (h.length === 0) return;

    const hasHumans = latestGameSnapshot.players.some((p) => p.control === 'human');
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
    if (mode.kind === 'config-loading') return;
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
    void goto(
      paths.play(
        serializePlaySearch({
          seed: rollRandomSeed(),
          ruleset,
          basePresetId,
          players: playerConfigs,
          targetPoints: latestGameSnapshot.targetPoints,
          speed: latestAiSpeed,
          goals: highlightGoalMatches,
        }),
      ),
    );
  };

  const changeAiSpeed = (next: AiSpeed) => {
    setAiSpeedState(next);
    replacePlaySearchParams({ speed: next === 'normal' ? undefined : next });
  };

  const toggleHighlightGoals = (checked: boolean) => {
    highlightGoalMatches = checked;
    replacePlaySearchParams({ goals: checked ? undefined : false });
  };

  return {
    gameSession: () => gameSession,
    seed: () => seed,
    playerCount: () => displayedState.players.length,
    ruleset: () => ruleset,
    presetName: () => presetName,
    toReplayJson,
    getLatestState,
    state: () => currentGame,
    displayedState: () => displayedState,
    interactionMode: () => interactionMode,
    history: () => history,
    savedReplayId: () => savedReplayId,
    setSavedReplayId: (id: string | null) => {
      savedReplayId = id;
    },
    replayIndex: () => replayIndex,
    rewindEpoch: () => rewindEpoch,
    setReplayIndex,
    isReplayMode: () => isReplayMode,
    errorMsg: () => errorMsg,
    setErrorMsg: (msg: string | null) => {
      errorMsg = msg;
    },
    aiSpeed: () => aiSpeed,
    highlightGoalMatches: () => highlightGoalMatches,
    settingsHref: () => settingsHref,
    activeRulesSummary: () => activeRulesSummary,
    activeRuleDiffCount: () => activeRuleDiffCount,
    cardFaceOverrides: () => cardFaceOverrides,
    actingPlayer: () => actingPlayer,
    isHumanTurn: () => isHumanTurn,
    legalActions: () => legalActions,
    dispatch,
    dispatchAi,
    dispatchSequence,
    handleSaveReplay,
    handleUndo,
    handleBranchFromReplay,
    handlePlayAgain,
    changeAiSpeed,
    toggleHighlightGoals,
    persistPausedSpeed,
  };
}
