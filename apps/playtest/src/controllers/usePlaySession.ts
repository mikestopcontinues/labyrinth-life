import { RULESET_SCHEMA_VERSION } from '@lablife/contract';
import {
  applyAction,
  CANONICAL_ONLINE_RULESET,
  createGame,
  diffRulesetFromBase,
  getActingPlayerIndex,
  getDefaultTargetPoints,
  getLegalActions,
  ONLINE_RULESET_POLICY,
  POWER_NAMES,
  serializeCanonicalReplay,
  TILE_TYPES,
  type CardDef,
  type GameAction,
  type GameState,
  type OnlinePolicyViolation,
  type PlayerConfig,
  type RulesetConfig,
} from '@lablife/engine';
import { useNavigate, useSearchParams } from '@solidjs/router';
import { createEffect, createMemo, createSignal, onCleanup, untrack } from 'solid-js';
import * as v from 'valibot';
import {
  appendHistoryEntry,
  appendHistorySequence,
  getLogicalPlayerCount,
  reuseImmutableCardsById,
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
  type AiSpeed,
} from '../search';
import { getAiWorkerClient } from '../worker/aiWorkerClient';
import { isAlphaZeroDifficulty } from '../worker/protocol';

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

export interface PlaySessionHooks {
  readonly onCancelAi: () => void;
  readonly onResetAiTurnSeq: () => void;
  readonly onClearDrafts: () => void;
  readonly onResetHandSelection: () => void;
}

export function usePlaySession(hooks: PlaySessionHooks) {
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

  // Pre-warm the AlphaZero worker + weights ONLY when the active game has an `az-*` seat.
  createEffect(
    () => ({
      players: playerConfigs(),
      gated: policyViolations().length > 0,
    }),
    ({ players, gated }) => {
      if (gated) return;
      const hasAlphaZeroSeat = players.some(
        (p) => p.control !== 'human' && isAlphaZeroDifficulty(p.control),
      );
      if (hasAlphaZeroSeat) {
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
    hooks.onCancelAi();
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
