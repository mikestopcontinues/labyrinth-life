import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import {
  CANONICAL_ONLINE_RULESET,
  createGame,
  PLAYER_COLORS,
  type GameAction,
  type GameState,
  type OnlinePolicyViolation,
} from '@lablife/engine';
import type * as SolidRouter from '@solidjs/router';
import type * as SolidJs from 'solid-js';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ChooseAiActionParams, ChooseAiActionResult } from '../worker/aiWorkerClient';

vi.mock('solid-js', async () => {
  const testDir = path.dirname(fileURLToPath(import.meta.url));
  const clientSolidUrl = pathToFileURL(
    path.resolve(testDir, '../../node_modules/solid-js/dist/solid.dev.js'),
  ).href;
  return (await import(clientSolidUrl)) as typeof SolidJs;
});

type DeferredAiCall = {
  readonly params: ChooseAiActionParams;
  readonly signal: AbortSignal | undefined;
  readonly resolve: (value: ChooseAiActionResult) => void;
  readonly reject: (reason: unknown) => void;
};

const pendingAiCalls: DeferredAiCall[] = [];

type MockSearchState = {
  seed?: string;
  kit?: string;
  bd?: string;
  to?: string;
  pu?: string;
  fh?: string;
  hz?: string;
  hm?: string;
  vr?: string;
  gs?: string;
  de?: string;
  lk?: string;
  cm?: string;
  ss?: string;
  sm?: string;
  kh?: string;
  ms?: string;
  tp?: string;
  mk?: string;
  sh?: string;
  gr?: string;
  cr?: string;
  fa?: string;
  ch?: string;
  ll?: string;
  rx?: string;
  players?: number;
  ai?: string;
  seats?: string;
  names?: string;
  target?: number;
  speed?: string;
  goals?: boolean;
};

let mockSearchGetter: (() => MockSearchState) | null = null;
let mockSetSearch: ((patch: Partial<MockSearchState>) => void) | null = null;

vi.mock('@solidjs/router', async (importOriginal) => {
  const actual = await importOriginal<typeof SolidRouter>();
  return {
    ...actual,
    useNavigate: () => vi.fn(),
    useSearchParams: () => {
      const proxy = new Proxy<MockSearchState>(
        {},
        {
          get(_target, prop) {
            if (typeof prop !== 'string') return undefined;
            return mockSearchGetter?.()[prop as keyof MockSearchState];
          },
        },
      );
      return [proxy, (patch: Partial<MockSearchState>) => mockSetSearch?.(patch)] as const;
    },
  };
});

vi.mock('../worker/aiWorkerClient', () => ({
  isAbortError: (err: unknown) => err instanceof DOMException && err.name === 'AbortError',
  getAiWorkerClient: () => ({
    warmUp: vi.fn(),
    dispose: vi.fn(),
    runBalanceBatch: vi.fn(),
    chooseAiAction: (params: ChooseAiActionParams, signal?: AbortSignal) =>
      new Promise<ChooseAiActionResult>((resolve, reject) => {
        pendingAiCalls.push({ params, signal, resolve, reject });
        signal?.addEventListener(
          'abort',
          () => {
            reject(new DOMException('AI turn cancelled', 'AbortError'));
          },
          { once: true },
        );
      }),
  }),
}));

import { createRoot, createSignal, flush } from 'solid-js';
import type { AiSpeed } from '../search';
import { derivePlayInteractionMode, type PlayInteractionMode } from './playSessionHelpers';
import { useAiTurnScheduler } from './useAiTurnScheduler';
import { usePlaySession } from './usePlaySession';

function makeAiTurnState(): GameState {
  return createGame({
    seed: 'ai-scheduler-test',
    players: [
      { name: 'Bot A', control: 'easy', color: PLAYER_COLORS[0]! },
      { name: 'You', control: 'human', color: PLAYER_COLORS[1]! },
    ],
    ruleset: CANONICAL_ONLINE_RULESET,
  });
}

function makeHumanTurnState(): GameState {
  return createGame({
    seed: 'human-turn-test',
    players: [
      { name: 'You', control: 'human', color: PLAYER_COLORS[0]! },
      { name: 'Bot A', control: 'easy', color: PLAYER_COLORS[1]! },
    ],
    ruleset: CANONICAL_ONLINE_RULESET,
  });
}

describe('derivePlayInteractionMode', () => {
  it('enforces strict precedence across all 6 interaction modes', () => {
    const humanState = makeHumanTurnState();
    const aiState = makeAiTurnState();
    const gameOverState: GameState = {
      ...humanState,
      phase: { kind: 'game-over', winnerIds: [0], reason: 'Winner' },
    };
    const violations: readonly OnlinePolicyViolation[] = [
      { key: 'sabotageCooldownTurns', label: 'Sabotage cooldown', value: 2, reason: 'Disabled' },
    ];

    expect(
      derivePlayInteractionMode({
        policyViolations: violations,
        configLoading: true,
        replayIndex: 0,
        state: gameOverState,
      }),
    ).toEqual({ kind: 'policy-blocked', violations });

    expect(
      derivePlayInteractionMode({
        policyViolations: [],
        configLoading: true,
        replayIndex: 0,
        state: humanState,
      }),
    ).toEqual({ kind: 'config-loading' });

    expect(
      derivePlayInteractionMode({
        policyViolations: [],
        configLoading: false,
        replayIndex: 3,
        state: humanState,
      }),
    ).toEqual({ kind: 'replay', replayIndex: 3 });

    expect(
      derivePlayInteractionMode({
        policyViolations: [],
        configLoading: false,
        replayIndex: null,
        state: gameOverState,
      }),
    ).toEqual({ kind: 'game-over' });

    expect(
      derivePlayInteractionMode({
        policyViolations: [],
        configLoading: false,
        replayIndex: null,
        state: aiState,
      }),
    ).toEqual({ kind: 'live-ai' });

    expect(
      derivePlayInteractionMode({
        policyViolations: [],
        configLoading: false,
        replayIndex: null,
        state: humanState,
      }),
    ).toEqual({ kind: 'live-human' });
  });
});

describe('useAiTurnScheduler explicit state machine', () => {
  beforeEach(() => {
    pendingAiCalls.length = 0;
    vi.useFakeTimers();
    vi.stubGlobal('window', {
      setTimeout: globalThis.setTimeout.bind(globalThis),
      clearTimeout: globalThis.clearTimeout.bind(globalThis),
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('recovers immediately without stalling across rapid modal/replay/pause toggles while AI is in-flight', async () => {
    const initial = makeAiTurnState();
    const dispatched: GameAction[] = [];
    const errors: (string | null)[] = [];
    const onPauseSpeed = vi.fn();

    const { scheduler, setMode, setSpeed, setPausedByModal, dispose } = createRoot((d) => {
      const [state] = createSignal<GameState>(initial);
      const [mode, setM] = createSignal<PlayInteractionMode>({ kind: 'live-ai' });
      const [speed, setSp] = createSignal<AiSpeed>('fast');
      const [pausedByModal, setModal] = createSignal(false);
      const s = useAiTurnScheduler({
        state,
        getLatestState: () => initial,
        toReplayJson: () => '{"mock":true}',
        interactionMode: mode,
        aiSpeed: speed,
        pausedByModal,
        dispatch: (act) => {
          dispatched.push(act);
          return initial;
        },
        onError: (msg) => errors.push(msg),
        onPauseSpeed,
      });
      return {
        scheduler: s,
        setMode: setM,
        setSpeed: setSp,
        setPausedByModal: setModal,
        dispose: d,
      };
    });

    try {
      flush();
      vi.advanceTimersByTime(50);
      flush();

      expect(pendingAiCalls).toHaveLength(1);
      expect(scheduler.aiThinking()).toBe(true);
      const firstCall = pendingAiCalls[0]!;

      // Rapid modal open -> immediately aborts first call AND clears aiThinking synchronously
      setPausedByModal(true);
      flush();
      expect(firstCall.signal?.aborted).toBe(true);
      expect(scheduler.aiThinking()).toBe(false);

      // Rapid modal close BEFORE awaiting microtasks -> schedules cleanly without stalling!
      setPausedByModal(false);
      flush();
      vi.advanceTimersByTime(50);
      flush();
      expect(pendingAiCalls).toHaveLength(2);
      expect(scheduler.aiThinking()).toBe(true);
      const secondCall = pendingAiCalls[1]!;

      // Rapid replay toggle -> aborts second call & clears thinking
      setMode({ kind: 'replay', replayIndex: 0 });
      flush();
      expect(secondCall.signal?.aborted).toBe(true);
      expect(scheduler.aiThinking()).toBe(false);

      // Exit replay -> schedules 3rd call cleanly
      setMode({ kind: 'live-ai' });
      flush();
      vi.advanceTimersByTime(50);
      flush();
      expect(pendingAiCalls).toHaveLength(3);
      expect(scheduler.aiThinking()).toBe(true);
      const thirdCall = pendingAiCalls[2]!;

      // Pause then unpause -> aborts 3rd call and schedules 4th call cleanly
      setSpeed('paused');
      flush();
      expect(thirdCall.signal?.aborted).toBe(true);
      expect(scheduler.aiThinking()).toBe(false);

      setSpeed('fast');
      flush();
      vi.advanceTimersByTime(50);
      flush();
      expect(pendingAiCalls).toHaveLength(4);
      expect(scheduler.aiThinking()).toBe(true);

      // Resolve 4th call -> dispatches action once and clears aiThinking
      const fourthCall = pendingAiCalls[3]!;
      fourthCall.resolve({
        action: { type: 'setup-goal', cardId: initial.players[0]!.hand[0]! },
        elapsedMs: 1,
        hasAlphaZeroWeights: false,
      });
      await Promise.resolve();
      await Promise.resolve();
      flush();

      expect(dispatched).toEqual([{ type: 'setup-goal', cardId: initial.players[0]!.hand[0]! }]);
      expect(scheduler.aiThinking()).toBe(false);
      expect(errors.filter((e) => e !== null)).toEqual([]);
    } finally {
      dispose();
    }
  });
});

describe('usePlaySession batching soundness and PlayInteractionMode guards', () => {
  afterEach(() => {
    mockSearchGetter = null;
    mockSetSearch = null;
    vi.unstubAllGlobals();
  });

  it('keeps authoritative state/history monotonic across rapid double-dispatch before microtask flush and blocks non-live-human mutations', () => {
    vi.stubGlobal('window', {
      localStorage: {
        getItem: () => null,
        setItem: vi.fn(),
        removeItem: vi.fn(),
      },
    });

    const { session, dispose } = createRoot((d) => {
      const [searchState, setSearchState] = createSignal<MockSearchState>({
        seed: 'double-dispatch-seed',
        players: 2,
        seats: 'human,human',
      });
      mockSearchGetter = searchState;
      mockSetSearch = (patch) => setSearchState((prev) => ({ ...prev, ...patch }));

      const s = usePlaySession({
        onCancelAi: vi.fn(),
        onResetAiTurnSeq: vi.fn(),
        onClearDrafts: vi.fn(),
        onResetHandSelection: vi.fn(),
      });
      return { session: s, dispose: d };
    });

    try {
      flush();
      expect(session.interactionMode()).toEqual({ kind: 'live-human' });

      // Rapid synchronous double-dispatch WITHOUT flushing SolidJS 2 microtasks between calls:
      // Player 0 picks goal -> Player 1 picks goal in the same tick!
      const p0Card = session.getLatestState().players[0]!.hand[0]!;
      const afterP0 = session.dispatch({ type: 'setup-goal', cardId: p0Card });
      expect(afterP0).not.toBeNull();
      expect(afterP0?.phase).toEqual({ kind: 'setup-goal', playerIndex: 1 });

      const p1Card = session.getLatestState().players[1]!.hand[0]!;
      const afterP1 = session.dispatch({ type: 'setup-goal', cardId: p1Card });
      expect(afterP1).not.toBeNull();
      expect(afterP1?.phase).toEqual({ kind: 'setup-place', playerIndex: 0 });

      flush();
      // History must contain two distinct monotonic snapshots (actionCount 0 then 1), never duplicated!
      expect(session.history()).toHaveLength(2);
      expect(session.history()[0]?.actionCount).toBe(0);
      expect(session.history()[1]?.actionCount).toBe(1);
      expect(session.history()[0]?.state.phase).toEqual({ kind: 'setup-goal', playerIndex: 0 });
      expect(session.history()[1]?.state.phase).toEqual({ kind: 'setup-goal', playerIndex: 1 });

      // Entering replay mode blocks dispatch & dispatchSequence synchronously!
      session.setReplayIndex(0);
      expect(session.dispatch({ type: 'step-move' })).toBeNull();
      expect(session.dispatchSequence([{ type: 'step-move' }])).toBeNull();
      expect(session.history()).toHaveLength(2);
    } finally {
      dispose();
    }
  });

  it('blocks dispatch & dispatchSequence when policy-blocked and defers prevSession.dispose() on config swap', async () => {
    vi.stubGlobal('window', {
      localStorage: {
        getItem: () => null,
        setItem: vi.fn(),
        removeItem: vi.fn(),
      },
    });
    let resolveDeckFetch: ((res: Response) => void) | null = null;
    vi.stubGlobal(
      'fetch',
      vi.fn(
        () =>
          new Promise<Response>((resolve) => {
            resolveDeckFetch = resolve;
          }),
      ),
    );

    const { session, setSearchState, dispose } = createRoot((d) => {
      const [searchState, setSearch] = createSignal<MockSearchState>({
        seed: 'policy-blocked-seed',
        players: 2,
        seats: 'human,human',
        rx: 'sabotageCooldownTurns:2',
      });
      mockSearchGetter = searchState;
      mockSetSearch = (patch) => setSearch((prev) => ({ ...prev, ...patch }));

      const s = usePlaySession({
        onCancelAi: vi.fn(),
        onResetAiTurnSeq: vi.fn(),
        onClearDrafts: vi.fn(),
        onResetHandSelection: vi.fn(),
      });
      return { session: s, setSearchState: setSearch, dispose: d };
    });

    try {
      flush();
      expect(session.interactionMode().kind).toBe('policy-blocked');
      expect(session.legalActions()).toEqual([]);

      const handCard = session.getLatestState().players[0]!.hand[0]!;
      expect(session.dispatch({ type: 'setup-goal', cardId: handCard })).toBeNull();
      expect(session.dispatchSequence([{ type: 'setup-goal', cardId: handCard }])).toBeNull();

      // Switch to canonical rules -> enters configLoading until fetch resolves, then swaps sessions
      const prevSession = session.gameSession();
      const disposeSpy = vi.spyOn(prevSession, 'dispose');

      setSearchState({
        seed: 'canonical-swap-seed',
        players: 2,
        seats: 'human,human',
        rx: undefined,
      });
      flush();

      // Resolve deck fetch with 404 (falls back to deterministic local WASM deck)
      expect(resolveDeckFetch).not.toBeNull();
      resolveDeckFetch!(new Response(null, { status: 404 }));
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();

      // SolidJS 2 commits the new session before the queued microtask disposes prevSession
      flush();
      expect(session.gameSession()).not.toBe(prevSession);
      expect(session.interactionMode()).toEqual({ kind: 'live-human' });
      expect(session.errorMsg()).toBeNull();

      await Promise.resolve();
      expect(disposeSpy).toHaveBeenCalledTimes(1);
    } finally {
      dispose();
    }
  });

  it('exercises dispatchSequence rollback, undo, replay branching, save replay, speed/goal toggles, and navigation helpers', async () => {
    vi.stubGlobal('window', {
      localStorage: {
        getItem: () => null,
        setItem: vi.fn(),
        removeItem: vi.fn(),
      },
    });
    vi.stubGlobal(
      'fetch',
      vi.fn(() =>
        Promise.resolve(new Response(JSON.stringify({ id: 'rpl-saved-123' }), { status: 201 })),
      ),
    );

    const onCancelAi = vi.fn();
    const { session, dispose } = createRoot((d) => {
      const [searchState, setSearch] = createSignal<MockSearchState>({
        seed: 'session-ops-seed',
        players: 2,
        seats: 'human,human',
      });
      mockSearchGetter = searchState;
      mockSetSearch = (patch) => setSearch((prev) => ({ ...prev, ...patch }));

      const s = usePlaySession({
        onCancelAi,
        onResetAiTurnSeq: vi.fn(),
        onClearDrafts: vi.fn(),
        onResetHandSelection: vi.fn(),
      });
      return { session: s, dispose: d };
    });

    try {
      flush();
      expect(session.settingsHref()).toContain('/settings');
      expect(session.activeRulesSummary().length).toBeGreaterThan(0);
      expect(session.cardFaceOverrides()).toBeDefined();
      expect(session.isHumanTurn()).toBe(true);

      // Empty dispatchSequence returns current state without mutating history
      const beforeState = session.getLatestState();
      expect(session.dispatchSequence([])).toBe(beforeState);

      // Valid sequence of two setup-goal actions advances both players atomically
      const p0Goal = beforeState.players[0]!.hand[0]!;
      const p1Goal = beforeState.players[1]!.hand[0]!;
      const seqResult = session.dispatchSequence([
        { type: 'setup-goal', cardId: p0Goal },
        { type: 'setup-goal', cardId: p1Goal },
      ]);
      expect(seqResult?.phase).toEqual({ kind: 'setup-place', playerIndex: 0 });
      flush();
      expect(session.history()).toHaveLength(2);

      // Sequence where second action is illegal rolls back cleanly to pre-sequence actionCount
      const legalSetupPlace = session.legalActions()[0]!;
      const failedSeq = session.dispatchSequence([
        legalSetupPlace,
        { type: 'setup-goal', cardId: 999_999 },
      ]);
      flush();
      expect(failedSeq).toBeNull();
      expect(session.errorMsg()).toBeTruthy();
      expect(session.history()).toHaveLength(2);

      // Scrub into replay mode, inspect displayedState, then branch from replay index 0
      session.setReplayIndex(0);
      flush();
      expect(session.isReplayMode()).toBe(true);
      expect(session.displayedState().phase).toEqual({ kind: 'setup-goal', playerIndex: 0 });
      session.handleBranchFromReplay();
      flush();
      expect(session.isReplayMode()).toBe(false);
      expect(session.history()).toHaveLength(0);
      expect(session.getLatestState().phase).toEqual({ kind: 'setup-goal', playerIndex: 0 });

      // Apply 1 move then undo back to 0
      session.dispatch({ type: 'setup-goal', cardId: p0Goal });
      flush();
      expect(session.history()).toHaveLength(1);
      session.handleUndo();
      flush();
      expect(session.history()).toHaveLength(0);
      expect(onCancelAi).toHaveBeenCalled();

      // Speed, goal highlight toggles, replay save, and navigation triggers
      session.changeAiSpeed('fast');
      session.changeAiSpeed('normal');
      session.persistPausedSpeed();
      session.toggleHighlightGoals(false);
      session.toggleHighlightGoals(true);
      await session.handleSaveReplay();
      flush();
      expect(session.savedReplayId()).toBe('rpl-saved-123');

      session.handlePlayAgain();
      session.handleResetToCanonical();
    } finally {
      dispose();
    }
  });

  it('surfaces non-abort AI worker failures and supports handleCancelAndPauseAi', async () => {
    pendingAiCalls.length = 0;
    vi.useFakeTimers();
    vi.stubGlobal('window', {
      setTimeout: globalThis.setTimeout.bind(globalThis),
      clearTimeout: globalThis.clearTimeout.bind(globalThis),
    });
    const onError = vi.fn();
    const onPauseSpeed = vi.fn();
    const aiState = makeAiTurnState();

    const { scheduler, dispose } = createRoot((d) => {
      const s = useAiTurnScheduler({
        state: () => aiState,
        getLatestState: () => aiState,
        toReplayJson: () => '{}',
        interactionMode: () => ({ kind: 'live-ai' }),
        aiSpeed: () => 'fast',
        pausedByModal: () => false,
        dispatch: vi.fn(),
        onError,
        onPauseSpeed,
      });
      return { scheduler: s, dispose: d };
    });

    try {
      flush();
      await vi.advanceTimersByTimeAsync(50);
      expect(pendingAiCalls).toHaveLength(1);
      pendingAiCalls[0]!.reject(new Error('WASM OOM'));
      await Promise.resolve();
      await Promise.resolve();
      expect(onError).toHaveBeenCalledWith('WASM OOM');

      scheduler.resetTurnSeq();
      scheduler.handleCancelAndPauseAi();
      expect(onPauseSpeed).toHaveBeenCalledTimes(1);
    } finally {
      dispose();
    }
  });
});
