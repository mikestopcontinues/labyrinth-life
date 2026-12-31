import {
  CANONICAL_ONLINE_RULESET,
  createGame,
  createRuleset,
  PLAYER_COLORS,
  RULESET_PRESETS,
  type GameState,
  type PlayerConfig,
} from '@lablife/engine';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { HistoryEntry } from '../playHelpers';
import { applyLockedRulesetAxes, PLAYTEST_CANONICAL_RULESET } from '../lockedRulesetAxes';
import {
  derivePlayInteractionMode,
  fetchOrStoreDeck,
  findHumanUndoIndex,
  formatActiveRulesSummary,
  hasAlphaZeroSeat,
  resolvePlaySessionConfig,
  rollRandomSeed,
  saveOrDownloadReplay,
} from './playSessionHelpers';

function makeState(controls: readonly PlayerConfig['control'][]): GameState {
  return createGame({
    seed: 'helper-unit-seed',
    players: controls.map((control, idx) => ({
      name: `P${idx + 1}`,
      control,
      color: PLAYER_COLORS[idx % PLAYER_COLORS.length]!,
    })),
    ruleset: CANONICAL_ONLINE_RULESET,
  });
}

function makeHistoryEntry(state: GameState, actionCount: number): HistoryEntry {
  return { state, actionCount };
}

describe('playSessionHelpers', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it('rollRandomSeed returns a well-formed 6-digit game seed', () => {
    for (let i = 0; i < 10; i++) {
      expect(rollRandomSeed()).toMatch(/^game-[1-9]\d{5}$/);
    }
  });

  it('derivePlayInteractionMode falls back to live-ai when actor index is out of range', () => {
    const base = makeState(['human', 'easy']);
    const invalidActorState: GameState = {
      ...base,
      phase: { kind: 'setup-goal', playerIndex: 99 },
    };
    expect(
      derivePlayInteractionMode({
        policyViolations: [],
        configLoading: false,
        replayIndex: null,
        state: invalidActorState,
      }),
    ).toEqual({ kind: 'live-ai' });
  });

  it('fetchOrStoreDeck validates 120-card payloads and degrades gracefully on HTTP, schema, or network errors', async () => {
    const validDeck = Object.values(makeState(['human', 'easy']).cardsById);
    const fetchSpy = vi
      .fn()
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ cards: validDeck }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      )
      .mockResolvedValueOnce(new Response(null, { status: 404 }))
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ cards: validDeck.slice(0, 10) }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      )
      .mockRejectedValueOnce(new Error('network offline'));
    vi.stubGlobal('fetch', fetchSpy);

    const controller = new AbortController();
    const okCards = await fetchOrStoreDeck('seed with/slash', controller.signal);
    expect(okCards).toHaveLength(120);
    expect(fetchSpy).toHaveBeenNthCalledWith(1, '/api/decks/seed%20with%2Fslash', {
      signal: controller.signal,
    });

    expect(await fetchOrStoreDeck('missing')).toBeUndefined();
    expect(await fetchOrStoreDeck('short-deck')).toBeUndefined();
    expect(await fetchOrStoreDeck('offline')).toBeUndefined();
  });

  it('resolvePlaySessionConfig builds canonical, custom, policy-blocked, and incoherent fallback configs', () => {
    const canonical = resolvePlaySessionConfig({}, 'seed-1');
    expect(canonical.seed).toBe('seed-1');
    expect(canonical.policyViolations).toEqual([]);
    expect(canonical.players).toHaveLength(3);
    expect(canonical.speed).toBe('normal');
    expect(canonical.goals).toBe(true);
    expect(canonical.ruleset.id).toBe(CANONICAL_ONLINE_RULESET.id);
    expect(canonical.safeEngineRuleset).toBe(canonical.ruleset);

    // Explicit overrides propagate cleanly
    const custom = resolvePlaySessionConfig(
      {
        players: 4,
        target: 14,
        speed: 'fast',
        goals: false,
        bd: 'pm9',
      },
      'seed-2',
    );
    expect(custom.players).toHaveLength(4);
    expect(custom.targetPoints).toBe(14);
    expect(custom.speed).toBe('fast');
    expect(custom.goals).toBe(false);
    expect(custom.ruleset.infinitePlaymat).toBe(true);
    expect(custom.configKey).not.toBe(canonical.configKey);

    // Incoherent ruleset (board-or-market without Open Market) falls back safeEngineRuleset to canonical
    const incoherent = resolvePlaySessionConfig({ cr: 'board-or-market' }, 'seed-incoh');
    expect(incoherent.policyViolations.length).toBeGreaterThan(0);
    expect(incoherent.ruleset.creativityMode).toBe('board-or-market');
    expect(incoherent.safeEngineRuleset).toBe(PLAYTEST_CANONICAL_RULESET);

    // Policy-blocked but coherent ruleset preserves ruleset as safeEngineRuleset while flagging violation
    const blocked = resolvePlaySessionConfig({ rx: 'sabotageCooldownTurns:2' }, 'seed-blocked');
    expect(blocked.policyViolations.length).toBeGreaterThan(0);
    expect(blocked.safeEngineRuleset).toBe(blocked.ruleset);
  });

  it('formatActiveRulesSummary distinguishes canonical, preset, and custom diffs', () => {
    expect(formatActiveRulesSummary(PLAYTEST_CANONICAL_RULESET, PLAYTEST_CANONICAL_RULESET)).toBe(
      'Canonical rules',
    );

    const kit2 = applyLockedRulesetAxes(
      RULESET_PRESETS.find((r) => r.id === 'v8-kit2-simpler-ring')!,
    );
    expect(formatActiveRulesSummary(kit2, kit2)).toBe(kit2.name);

    // Loading kit1/kit2/kit3 via resolvePlaySessionConfig must never produce phantom custom diffs
    for (const kit of ['kit1', 'kit2', 'kit3'] as const) {
      const resolvedKit = resolvePlaySessionConfig({ kit }, `seed-${kit}`);
      expect(resolvedKit.ruleset).toEqual(resolvedKit.basePreset);
      const summary = formatActiveRulesSummary(resolvedKit.ruleset, resolvedKit.basePreset);
      expect(summary).not.toMatch(/custom$/);
    }

    const customized = createRuleset({
      ...kit2,
      midStridePlay: true,
    });
    const summary = formatActiveRulesSummary(customized, kit2);
    expect(summary).toContain(kit2.name);
    expect(summary).toMatch(/· \d+ custom$/);
  });

  it('hasAlphaZeroSeat detects AlphaZero difficulties while ignoring human and heuristic bots', () => {
    expect(
      hasAlphaZeroSeat([
        { name: 'You', control: 'human', color: '#111' },
        { name: 'Bot', control: 'hard', color: '#222' },
      ]),
    ).toBe(false);
    expect(
      hasAlphaZeroSeat([
        { name: 'You', control: 'human', color: '#111' },
        { name: 'Aria', control: 'az-casual', color: '#222' },
      ]),
    ).toBe(true);
  });

  it('findHumanUndoIndex rewinds past trailing AI snapshots to the latest human turn or index 0', () => {
    const humanTurn = makeState(['human', 'easy']);
    const aiTurn: GameState = {
      ...humanTurn,
      phase: { kind: 'setup-goal', playerIndex: 1 },
    };
    expect(
      findHumanUndoIndex([
        makeHistoryEntry(humanTurn, 0),
        makeHistoryEntry(aiTurn, 1),
        makeHistoryEntry(aiTurn, 2),
      ]),
    ).toBe(0);
    expect(
      findHumanUndoIndex([
        makeHistoryEntry(aiTurn, 0),
        makeHistoryEntry(humanTurn, 1),
        makeHistoryEntry(aiTurn, 2),
      ]),
    ).toBe(1);
    expect(findHumanUndoIndex([makeHistoryEntry(aiTurn, 0), makeHistoryEntry(aiTurn, 1)])).toBe(0);
    expect(findHumanUndoIndex([makeHistoryEntry(humanTurn, 0)])).toBe(0);
  });

  it('saveOrDownloadReplay handles serializer throws, server 201 persistence, and offline download fallback', async () => {
    // 1. Serializer throws Error and non-Error
    await expect(
      saveOrDownloadReplay({
        seed: 'err-seed',
        getReplayJson: () => {
          throw new Error('WASM export failed');
        },
      }),
    ).resolves.toEqual({ ok: false, error: 'WASM export failed' });

    await expect(
      saveOrDownloadReplay({
        seed: 'err-seed-2',
        getReplayJson: () => {
          throw 'string failure';
        },
      }),
    ).resolves.toEqual({ ok: false, error: 'string failure' });

    // 2. Server POST /api/replays returns 201 with canonical ID
    const canonicalJson = JSON.stringify({ seed: 'ok-seed', actions: [] });
    vi.stubGlobal(
      'fetch',
      vi.fn(() =>
        Promise.resolve(
          new Response(JSON.stringify({ id: 'rpl-0123456789abcdef' }), {
            status: 201,
            headers: { 'Content-Type': 'application/json' },
          }),
        ),
      ),
    );
    await expect(
      saveOrDownloadReplay({ seed: 'ok-seed', getReplayJson: () => canonicalJson }),
    ).resolves.toEqual({ ok: true, savedId: 'rpl-0123456789abcdef' });

    // 3. Server error / offline falls back to browser Blob download
    const clickSpy = vi.fn();
    const fakeAnchor = { href: '', download: '', click: clickSpy };
    const createObjectURLSpy = vi.fn(() => 'blob:mock-replay-url');
    const revokeObjectURLSpy = vi.fn();
    vi.stubGlobal(
      'fetch',
      vi.fn(() => Promise.resolve(new Response(null, { status: 503 }))),
    );
    vi.stubGlobal('document', { createElement: vi.fn(() => fakeAnchor) });
    vi.spyOn(URL, 'createObjectURL').mockImplementation(createObjectURLSpy);
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(revokeObjectURLSpy);

    await expect(
      saveOrDownloadReplay({ seed: 'offline-seed', getReplayJson: () => canonicalJson }),
    ).resolves.toEqual({ ok: true, savedId: null });
    expect(fakeAnchor.href).toBe('blob:mock-replay-url');
    expect(fakeAnchor.download).toBe('lablife-replay-offline-seed.json');
    expect(clickSpy).toHaveBeenCalledTimes(1);
    expect(revokeObjectURLSpy).toHaveBeenCalledWith('blob:mock-replay-url');
  });
});
