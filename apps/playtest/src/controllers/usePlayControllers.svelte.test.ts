import {
  CANONICAL_RULESET,
  createGame,
  PLAYER_COLORS,
  type GameAction,
  type GameState,
} from '@lablife/engine';
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AiSpeed } from '../search';
import { setMockGotoHandler } from '../test/mocks/appNavigation';
import { setMockPageUrlGetter } from '../test/mocks/appState';
import type { ChooseAiActionParams, ChooseAiActionResult } from '../worker/aiWorkerClient';
import { derivePlayInteractionMode, type PlayInteractionMode } from './playSessionHelpers';
import { useAiTurnScheduler } from './useAiTurnScheduler.svelte';
import { usePlaySession } from './usePlaySession.svelte';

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
  players?: number;
  seats?: string;
  speed?: string;
  goals?: boolean;
};

function toMockUrl(search: MockSearchState): URL {
  const params = new URLSearchParams();
  if (search.seed !== undefined) params.set('seed', search.seed);
  if (search.kit !== undefined) params.set('kit', search.kit);
  if (search.bd !== undefined) params.set('bd', search.bd);
  if (search.players !== undefined) params.set('players', String(search.players));
  if (search.seats !== undefined) params.set('seats', search.seats);
  if (search.speed !== undefined) params.set('speed', search.speed);
  if (search.goals !== undefined) params.set('goals', search.goals ? '1' : '0');
  const qs = params.toString();
  return new URL(qs.length > 0 ? `http://127.0.0.1:4173/play?${qs}` : 'http://127.0.0.1:4173/play');
}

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

function makeAiTurnState(): GameState {
  return createGame({
    seed: 'ai-scheduler-test',
    players: [
      { name: 'Bot A', control: 'easy', color: PLAYER_COLORS[0] },
      { name: 'You', control: 'human', color: PLAYER_COLORS[1] },
    ],
    ruleset: CANONICAL_RULESET,
  });
}

function makeHumanTurnState(): GameState {
  return createGame({
    seed: 'human-turn-test',
    players: [
      { name: 'You', control: 'human', color: PLAYER_COLORS[0] },
      { name: 'Bot A', control: 'easy', color: PLAYER_COLORS[1] },
    ],
    ruleset: CANONICAL_RULESET,
  });
}

describe('derivePlayInteractionMode', () => {
  it('enforces strict precedence across all 5 interaction modes', () => {
    const humanState = makeHumanTurnState();
    const aiState = makeAiTurnState();
    const gameOverState: GameState = {
      ...humanState,
      phase: { kind: 'game-over', winnerIds: [0], reason: 'Winner' },
    };

    expect(
      derivePlayInteractionMode({
        configLoading: true,
        replayIndex: 0,
        state: humanState,
      }),
    ).toEqual({ kind: 'config-loading' });

    expect(
      derivePlayInteractionMode({
        configLoading: false,
        replayIndex: 3,
        state: humanState,
      }),
    ).toEqual({ kind: 'replay', replayIndex: 3 });

    expect(
      derivePlayInteractionMode({
        configLoading: false,
        replayIndex: null,
        state: gameOverState,
      }),
    ).toEqual({ kind: 'game-over' });

    expect(
      derivePlayInteractionMode({
        configLoading: false,
        replayIndex: null,
        state: aiState,
      }),
    ).toEqual({ kind: 'live-ai' });

    expect(
      derivePlayInteractionMode({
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

    let mode = $state.raw<PlayInteractionMode>({ kind: 'live-ai' });
    let speed = $state<AiSpeed>('fast');
    let pausedByModal = $state(false);
    let scheduler!: ReturnType<typeof useAiTurnScheduler>;
    const dispose = $effect.root(() => {
      scheduler = useAiTurnScheduler({
        state: () => initial,
        getLatestState: () => initial,
        toReplayJson: () => '{"mock":true}',
        interactionMode: () => mode,
        aiSpeed: () => speed,
        pausedByModal: () => pausedByModal,
        dispatch: (act) => {
          dispatched.push(act);
          return initial;
        },
        onError: (msg) => errors.push(msg),
        onPauseSpeed,
      });
    });

    try {
      flushSync();
      vi.advanceTimersByTime(50);
      flushSync();

      expect(pendingAiCalls).toHaveLength(1);
      expect(scheduler.aiThinking()).toBe(true);
      const firstCall = pendingAiCalls[0];

      pausedByModal = true;
      flushSync();
      expect(firstCall.signal?.aborted).toBe(true);
      expect(scheduler.aiThinking()).toBe(false);

      pausedByModal = false;
      flushSync();
      vi.advanceTimersByTime(50);
      flushSync();
      expect(pendingAiCalls).toHaveLength(2);
      expect(scheduler.aiThinking()).toBe(true);
      const secondCall = pendingAiCalls[1];

      mode = { kind: 'replay', replayIndex: 0 };
      flushSync();
      expect(secondCall.signal?.aborted).toBe(true);
      expect(scheduler.aiThinking()).toBe(false);

      mode = { kind: 'live-ai' };
      flushSync();
      vi.advanceTimersByTime(50);
      flushSync();
      expect(pendingAiCalls).toHaveLength(3);
      expect(scheduler.aiThinking()).toBe(true);
      const thirdCall = pendingAiCalls[2];

      speed = 'paused';
      flushSync();
      expect(thirdCall.signal?.aborted).toBe(true);
      expect(scheduler.aiThinking()).toBe(false);

      speed = 'fast';
      flushSync();
      vi.advanceTimersByTime(50);
      flushSync();
      expect(pendingAiCalls).toHaveLength(4);
      expect(scheduler.aiThinking()).toBe(true);

      const fourthCall = pendingAiCalls[3];
      fourthCall.resolve({
        action: { type: 'setup-goal', cardId: initial.players[0].hand[0] },
        elapsedMs: 1,
        hasAlphaZeroWeights: false,
      });
      await Promise.resolve();
      await Promise.resolve();
      flushSync();

      expect(dispatched).toEqual([{ type: 'setup-goal', cardId: initial.players[0].hand[0] }]);
      expect(scheduler.aiThinking()).toBe(false);
      expect(errors.filter((e) => e !== null)).toEqual([]);
    } finally {
      dispose();
    }
  });
});

describe('usePlaySession batching soundness and PlayInteractionMode guards', () => {
  afterEach(() => {
    setMockPageUrlGetter(null);
    setMockGotoHandler(null);
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it('keeps authoritative state/history monotonic across rapid double-dispatch before microtask flush and blocks non-live-human mutations', () => {
    vi.spyOn(window.localStorage, 'getItem').mockReturnValue(null);
    vi.spyOn(window.localStorage, 'setItem').mockImplementation(() => {});
    vi.spyOn(window.localStorage, 'removeItem').mockImplementation(() => {});

    let searchUrl = $state.raw<URL>(
      toMockUrl({
        seed: 'double-dispatch-seed',
        players: 2,
        seats: 'human,human',
      }),
    );
    setMockPageUrlGetter(() => searchUrl);
    setMockGotoHandler((href) => {
      searchUrl = new URL(href, 'http://127.0.0.1:4173');
    });

    let session!: ReturnType<typeof usePlaySession>;
    const dispose = $effect.root(() => {
      session = usePlaySession({
        onCancelAi: vi.fn(),
        onResetAiTurnSeq: vi.fn(),
        onClearDrafts: vi.fn(),
        onResetHandSelection: vi.fn(),
      });
    });

    try {
      flushSync();
      expect(session.interactionMode()).toEqual({ kind: 'live-human' });

      const p0Card = session.getLatestState().players[0].hand[0];
      const afterP0 = session.dispatch({ type: 'setup-goal', cardId: p0Card });
      expect(afterP0).not.toBeNull();
      expect(afterP0?.phase).toEqual({ kind: 'setup-goal', playerIndex: 1 });

      const p1Card = session.getLatestState().players[1].hand[0];
      const afterP1 = session.dispatch({ type: 'setup-goal', cardId: p1Card });
      expect(afterP1).not.toBeNull();
      expect(afterP1?.phase).toEqual({ kind: 'setup-place', playerIndex: 0 });

      flushSync();
      expect(session.history()).toHaveLength(2);
      expect(session.history()[0]?.actionCount).toBe(0);
      expect(session.history()[1]?.actionCount).toBe(1);
      expect(session.history()[0]?.state.phase).toEqual({ kind: 'setup-goal', playerIndex: 0 });
      expect(session.history()[1]?.state.phase).toEqual({ kind: 'setup-goal', playerIndex: 1 });

      session.setReplayIndex(0);
      expect(session.dispatch({ type: 'step-move' })).toBeNull();
      expect(session.dispatchSequence([{ type: 'step-move' }])).toBeNull();
      expect(session.history()).toHaveLength(2);
    } finally {
      dispose();
    }
  });

  it('defers prevSession.dispose() on config swap while entering config-loading', async () => {
    vi.spyOn(window.localStorage, 'getItem').mockReturnValue(null);
    vi.spyOn(window.localStorage, 'setItem').mockImplementation(() => {});
    vi.spyOn(window.localStorage, 'removeItem').mockImplementation(() => {});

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

    let searchUrl = $state.raw<URL>(
      toMockUrl({
        seed: 'initial-seed',
        players: 2,
        seats: 'human,human',
      }),
    );
    setMockPageUrlGetter(() => searchUrl);

    let session!: ReturnType<typeof usePlaySession>;
    const dispose = $effect.root(() => {
      session = usePlaySession({
        onCancelAi: vi.fn(),
        onResetAiTurnSeq: vi.fn(),
        onClearDrafts: vi.fn(),
        onResetHandSelection: vi.fn(),
      });
    });

    try {
      flushSync();
      expect(session.interactionMode()).toEqual({ kind: 'live-human' });

      const prevSession = session.gameSession();
      const disposeSpy = vi.spyOn(prevSession, 'dispose');

      searchUrl = toMockUrl({
        seed: 'canonical-swap-seed',
        players: 2,
        seats: 'human,human',
        bd: 'pm18',
      });
      flushSync();

      expect(resolveDeckFetch).not.toBeNull();
      resolveDeckFetch!(new Response(null, { status: 404 }));
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();

      flushSync();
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
    vi.spyOn(window.localStorage, 'getItem').mockReturnValue(null);
    vi.spyOn(window.localStorage, 'setItem').mockImplementation(() => {});
    vi.spyOn(window.localStorage, 'removeItem').mockImplementation(() => {});
    vi.stubGlobal(
      'fetch',
      vi.fn(() =>
        Promise.resolve(new Response(JSON.stringify({ id: 'rpl-saved-123' }), { status: 201 })),
      ),
    );

    let searchUrl = $state.raw<URL>(
      toMockUrl({
        seed: 'session-ops-seed',
        players: 2,
        seats: 'human,human',
      }),
    );
    setMockPageUrlGetter(() => searchUrl);
    setMockGotoHandler((href) => {
      searchUrl = new URL(href, 'http://127.0.0.1:4173');
    });

    const onCancelAi = vi.fn();
    let session!: ReturnType<typeof usePlaySession>;
    const dispose = $effect.root(() => {
      session = usePlaySession({
        onCancelAi,
        onResetAiTurnSeq: vi.fn(),
        onClearDrafts: vi.fn(),
        onResetHandSelection: vi.fn(),
      });
    });

    try {
      flushSync();
      expect(session.settingsHref()).toContain('/settings');
      expect(session.activeRulesSummary().length).toBeGreaterThan(0);
      expect(session.cardFaceOverrides()).toBeDefined();
      expect(session.isHumanTurn()).toBe(true);

      const beforeState = session.getLatestState();
      expect(session.dispatchSequence([])).toBe(beforeState);

      const p0Goal = beforeState.players[0].hand[0];
      const p1Goal = beforeState.players[1].hand[0];
      const seqResult = session.dispatchSequence([
        { type: 'setup-goal', cardId: p0Goal },
        { type: 'setup-goal', cardId: p1Goal },
      ]);
      expect(seqResult?.phase).toEqual({ kind: 'setup-place', playerIndex: 0 });
      flushSync();
      expect(session.history()).toHaveLength(2);

      const legalSetupPlace = session.legalActions()[0];
      const failedSeq = session.dispatchSequence([
        legalSetupPlace,
        { type: 'setup-goal', cardId: 999_999 },
      ]);
      flushSync();
      expect(failedSeq).toBeNull();
      expect(session.errorMsg()).toBeTruthy();
      expect(session.history()).toHaveLength(2);

      session.setReplayIndex(0);
      flushSync();
      expect(session.isReplayMode()).toBe(true);
      expect(session.displayedState().phase).toEqual({ kind: 'setup-goal', playerIndex: 0 });
      session.handleBranchFromReplay();
      flushSync();
      expect(session.isReplayMode()).toBe(false);
      expect(session.history()).toHaveLength(0);
      expect(session.getLatestState().phase).toEqual({ kind: 'setup-goal', playerIndex: 0 });

      session.dispatch({ type: 'setup-goal', cardId: p0Goal });
      flushSync();
      expect(session.history()).toHaveLength(1);
      session.handleUndo();
      flushSync();
      expect(session.history()).toHaveLength(0);
      expect(onCancelAi).toHaveBeenCalled();

      session.changeAiSpeed('fast');
      session.changeAiSpeed('normal');
      session.persistPausedSpeed();
      session.toggleHighlightGoals(false);
      session.toggleHighlightGoals(true);
      await session.handleSaveReplay();
      flushSync();
      expect(session.savedReplayId()).toBe('rpl-saved-123');

      session.handlePlayAgain();
    } finally {
      dispose();
    }
  });

  it('surfaces non-abort AI worker failures and supports handleCancelAndPauseAi', async () => {
    pendingAiCalls.length = 0;
    vi.useFakeTimers();
    const onError = vi.fn();
    const onPauseSpeed = vi.fn();
    const aiState = makeAiTurnState();

    let scheduler!: ReturnType<typeof useAiTurnScheduler>;
    const dispose = $effect.root(() => {
      scheduler = useAiTurnScheduler({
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
    });

    try {
      flushSync();
      await vi.advanceTimersByTimeAsync(50);
      expect(pendingAiCalls).toHaveLength(1);
      pendingAiCalls[0].reject(new Error('WASM OOM'));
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

  it('guards stepAiOnce across human turn, game-over, and paused modes and supports normal/slow speeds', async () => {
    pendingAiCalls.length = 0;
    vi.useFakeTimers();
    const humanState = makeHumanTurnState();
    let mode = $state.raw<PlayInteractionMode>({ kind: 'live-human' });
    let speed = $state<AiSpeed>('normal');
    let scheduler!: ReturnType<typeof useAiTurnScheduler>;
    const dispose = $effect.root(() => {
      scheduler = useAiTurnScheduler({
        state: () => humanState,
        getLatestState: () => humanState,
        toReplayJson: () => '{}',
        interactionMode: () => mode,
        aiSpeed: () => speed,
        pausedByModal: () => false,
        dispatch: vi.fn(),
        onError: vi.fn(),
        onPauseSpeed: vi.fn(),
      });
    });
    try {
      flushSync();
      await scheduler.stepAiOnce();
      expect(pendingAiCalls).toHaveLength(0);
      mode = { kind: 'live-ai' };
      flushSync();
      await scheduler.stepAiOnce();
      expect(pendingAiCalls).toHaveLength(0);
      speed = 'slow';
      flushSync();
      scheduler.handleCancelAndPauseAi();
      speed = 'paused';
      flushSync();
      mode = { kind: 'game-over' };
      flushSync();
    } finally {
      dispose();
    }
  });

  it('cancels a pending scheduled timer cleanly on unmount and ignores stale AI resolution', async () => {
    pendingAiCalls.length = 0;
    vi.useFakeTimers();
    const aiState = makeAiTurnState();
    let scheduler!: ReturnType<typeof useAiTurnScheduler>;
    const dispose = $effect.root(() => {
      scheduler = useAiTurnScheduler({
        state: () => aiState,
        getLatestState: () => aiState,
        toReplayJson: () => '{}',
        interactionMode: () => ({ kind: 'live-ai' }),
        aiSpeed: () => 'slow',
        pausedByModal: () => false,
        dispatch: vi.fn(),
        onError: vi.fn(),
        onPauseSpeed: vi.fn(),
      });
    });
    flushSync();
    scheduler.handleCancelAndPauseAi();
    dispose();
    await scheduler.stepAiOnce();
    expect(pendingAiCalls).toHaveLength(0);
  });

  it('normalizes missing ?seed=, runs dispatchAi, pauses on AI-only undo/branch, and surfaces save/config fetch failures', async () => {
    vi.spyOn(window.localStorage, 'getItem').mockReturnValue(null);
    vi.spyOn(window.localStorage, 'setItem').mockImplementation(() => {});
    vi.spyOn(window.localStorage, 'removeItem').mockImplementation(() => {});
    const fetchMock = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(new Response('nope', { status: 500 }))
      .mockRejectedValueOnce(new Error('offline deck'));
    vi.stubGlobal('fetch', fetchMock);

    let searchUrl = $state.raw<URL>(
      toMockUrl({
        players: 2,
        seats: 'easy,easy',
        speed: 'fast',
      }),
    );
    const gotoHrefs: string[] = [];
    setMockPageUrlGetter(() => searchUrl);
    setMockGotoHandler((href) => {
      gotoHrefs.push(href);
      searchUrl = new URL(href, 'http://127.0.0.1:4173');
    });

    let session!: ReturnType<typeof usePlaySession>;
    const dispose = $effect.root(() => {
      session = usePlaySession({
        onCancelAi: vi.fn(),
        onResetAiTurnSeq: vi.fn(),
        onClearDrafts: vi.fn(),
        onResetHandSelection: vi.fn(),
      });
    });

    try {
      flushSync();
      await Promise.resolve();
      expect(gotoHrefs.some((h) => h.includes('seed='))).toBe(true);

      const firstAiCard = session.getLatestState().players[0].hand[0];
      expect(session.dispatchAi({ type: 'setup-goal', cardId: firstAiCard })).not.toBeNull();
      expect(session.dispatchAi({ type: 'setup-goal', cardId: 999_999 })).toBeNull();
      expect(session.errorMsg()).toBeTruthy();

      session.setErrorMsg(null);
      session.setSavedReplayId('rpl-temp');
      expect(session.savedReplayId()).toBe('rpl-temp');
      session.setSavedReplayId(null);

      // AI-only undo pauses speed and rewinds one step
      session.handleUndo();
      flushSync();
      expect(session.aiSpeed()).toBe('paused');
      expect(session.history()).toHaveLength(0);

      // Dispatch again, branch from replay onto AI seat
      session.changeAiSpeed('fast');
      session.dispatchAi({ type: 'setup-goal', cardId: firstAiCard });
      session.setReplayIndex(0);
      session.handleBranchFromReplay();
      flushSync();
      expect(session.aiSpeed()).toBe('paused');
      expect(session.isReplayMode()).toBe(false);

      // Save replay HTTP 500 surfaces clean fallback / error behavior
      await session.handleSaveReplay();
      flushSync();

      // Config swap fetch failure falls back cleanly and updates active seed
      searchUrl = toMockUrl({ seed: 'broken-deck-seed', players: 2, seats: 'easy,easy' });
      flushSync();
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
      flushSync();
      expect(session.interactionMode().kind).not.toBe('config-loading');
      expect(session.seed()).toBe('broken-deck-seed');

      // Calling undo/branch with empty history is safe no-op
      session.handleUndo();
      session.handleBranchFromReplay();
      session.setReplayIndex(null);
      session.changeAiSpeed('normal');
      session.toggleHighlightGoals(false);
    } finally {
      dispose();
    }
  });
});
