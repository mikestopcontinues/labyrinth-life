import { RULESET_SCHEMA_VERSION } from '@lablife/contract';
import { describe, expect, test } from 'vitest';
import { ensureWasmReady } from '#wasm-runtime';
import { chooseAiAction, createAiRng } from './ai';
import {
  applyAction,
  createGame,
  getLegalActions,
  serializeCanonicalReplay,
  tryCanonicalizeReplayJson,
  validateStateInvariants,
} from './engine';
import { createRuleset, getDefaultTargetPoints } from './ruleset';
import type { GameAction, GameState, PowerName } from './types';

const runSetupWithAi = (state: GameState): GameState => {
  let curr = state;
  const rng = createAiRng(`setup:${state.seed}`);
  while (
    curr.phase.kind === 'setup-goal' ||
    curr.phase.kind === 'setup-place' ||
    curr.phase.kind === 'setup-explorer'
  ) {
    const action = chooseAiAction(curr, 'medium', rng);
    const next = applyAction(curr, action);
    if (!next.ok) throw new Error(next.error.message);
    curr = next.value;
    expect(validateStateInvariants(curr)).toEqual([]);
  }
  return curr;
};

describe('engine lifecycle and setup', () => {
  test('validates player counts and default v13 target points', () => {
    expect(getDefaultTargetPoints(2)).toBe(24);
    expect(getDefaultTargetPoints(3)).toBe(20);
    expect(getDefaultTargetPoints(4)).toBe(18);
    expect(getDefaultTargetPoints(5)).toBe(16);
    expect(getDefaultTargetPoints(6)).toBe(15);
    expect(() => createGame({ playerCount: 1 })).toThrow();
    expect(() => createGame({ playerCount: 7 })).toThrow();
  });

  test('completes full setup phase cleanly with exact card conservation', () => {
    const initial = createGame({ seed: 'setup-1', playerCount: 3 });
    expect(initial.phase).toEqual({ kind: 'setup-goal', playerIndex: 0 });
    expect(validateStateInvariants(initial)).toEqual([]);

    const ready = runSetupWithAi(initial);
    expect(ready.phase.kind).toBe('choose-turn-order');
    expect(ready.turn).toBe(1);
    expect(Object.keys(ready.board)).toHaveLength(3);
    for (const p of ready.players) {
      expect(p.hand).toHaveLength(3);
      expect(p.goalCardId).not.toBeNull();
      expect(p.explorer).not.toBeNull();
    }
    expect(validateStateInvariants(ready)).toEqual([]);
  });

  test('rejects illegal actions cleanly with Result errors', () => {
    const s = createGame({ seed: 'err-1', playerCount: 2 });
    const badPhase = applyAction(s, { type: 'step-move' });
    expect(badPhase.ok).toBe(false);
    const badCard = applyAction(s, { type: 'setup-goal', cardId: 999 });
    expect(badCard.ok).toBe(false);
  });
});

describe('power resolution, loop guards, and v13 ruleset variants', () => {
  test('exercises all 16 powers cleanly without invariant violations', () => {
    const base = runSetupWithAi(createGame({ seed: 'powers-all', playerCount: 3 }));
    let s = base;
    const rng = createAiRng('powers-setup');
    for (let i = 0; i < 80 && s.phase.kind !== 'game-over'; i++) {
      if (i >= 35 && (s.phase.kind === 'choose-power' || s.phase.kind === 'resolve-power')) {
        break;
      }
      const a = chooseAiAction(s, 'medium', rng);
      const r = applyAction(s, a);
      expect(r.ok).toBe(true);
      if (r.ok) s = r.value;
    }

    const allPowers: PowerName[] = [
      'curiosity',
      'charm',
      'gusto',
      'command',
      'stealth',
      'logic',
      'brawn',
      'deviance',
      'creativity',
      'know-how',
      'luck',
      'philosophy',
      'faith',
      'wit',
      'greed',
      'lust',
    ];

    for (const power of allPowers) {
      const testState: GameState = {
        ...s,
        phase: {
          kind: 'resolve-power',
          pending: {
            power,
            sourceKey: 'played:1',
            chainSources: ['played:1'],
            chainPowers: [power],
            greedDepth: 0,
          },
          isGreedBonus: false,
        },
      };

      const actions = getLegalActions(testState, 50);
      expect(actions.length).toBeGreaterThan(0);

      if (actions[0]!.type !== 'power-fizzle') {
        const fizzleTry = applyAction(testState, { type: 'power-fizzle' });
        expect(fizzleTry.ok).toBe(false);
      }

      const applied = applyAction(testState, actions[0]!);
      expect(applied.ok).toBe(true);
      if (applied.ok) {
        expect(validateStateInvariants(applied.value)).toEqual([]);
      }
    }
  });

  test('enforces canonical repeats-vanish power-chain rule', () => {
    const s = runSetupWithAi(createGame({ seed: 'faith-loop', playerCount: 2 }));
    const active = s.players[s.activePlayerIndex]!;
    const goalId = active.goalCardId!;
    const goalPowers = s.cardsById[goalId]!.powers;

    const repeatedAll: GameState = {
      ...s,
      phase: {
        kind: 'resolve-power',
        pending: {
          power: 'faith',
          sourceKey: `faith:${goalId}`,
          chainSources: ['played:1'],
          chainPowers: ['faith', goalPowers[0], goalPowers[1]],
          greedDepth: 0,
        },
        isGreedBonus: false,
      },
    };
    expect(getLegalActions(repeatedAll)).toEqual([{ type: 'power-fizzle' }]);

    const repeatedOne: GameState = {
      ...s,
      phase: {
        kind: 'resolve-power',
        pending: {
          power: 'faith',
          sourceKey: 'played:1',
          chainSources: ['played:1'],
          chainPowers: ['faith', goalPowers[0]],
          greedDepth: 0,
        },
        isGreedBonus: false,
      },
    };
    expect(getLegalActions(repeatedOne)).toEqual([{ type: 'power-faith', power: goalPowers[1] }]);
  });

  test('reshuffles discard pile cleanly on empty draw pile (zero Sudden Death)', () => {
    const s = runSetupWithAi(createGame({ seed: 'reshuffle-1', playerCount: 2 }));
    const withDiscardOnly: GameState = {
      ...s,
      drawPile: [],
      discardPile: [...s.discardPile, ...s.drawPile],
      phase: {
        kind: 'resolve-power',
        pending: {
          power: 'curiosity',
          sourceKey: 'played:1',
          chainSources: ['played:1'],
          chainPowers: ['curiosity'],
          greedDepth: 0,
        },
        isGreedBonus: false,
      },
    };
    const legal = getLegalActions(withDiscardOnly);
    const res = applyAction(withDiscardOnly, legal[0]!);
    expect(res.ok).toBe(true);
    if (res.ok) {
      expect(res.value.drawPile.length).toBeGreaterThan(0);
      expect(res.value.discardPile).toHaveLength(0);
      expect(res.value.events.some((e) => e.kind === 'reshuffle')).toBe(true);
      expect(validateStateInvariants(res.value)).toEqual([]);
    }
  });

  test('pm18 playmat runs cleanly with replacement-to-discard and zero invariant violations', () => {
    const ruleset = createRuleset({ board: 'pm18' });
    const s = runSetupWithAi(createGame({ seed: 'playmat-test-1', playerCount: 3, ruleset }));
    let curr = s;
    const rng = createAiRng('playmat-run');
    for (let i = 0; i < 300 && curr.phase.kind !== 'game-over'; i++) {
      const action = chooseAiAction(curr, 'medium', rng);
      const next = applyAction(curr, action);
      expect(next.ok).toBe(true);
      if (next.ok) curr = next.value;
      expect(validateStateInvariants(curr)).toEqual([]);
    }
    expect(Object.keys(curr.board).length).toBeLessThanOrEqual(37);
    for (const placed of Object.values(curr.board)) {
      expect(placed.underStack).toHaveLength(0);
    }
  });

  test('supports Single-Card Sanctuary, Charm Peek & Swap, and Keep-Goal Philosophy end-to-end', () => {
    const ruleset = createRuleset({
      charm: 'peek-and-swap',
      goalSwap: 'draw1-pick-hand',
      stealth: 'local-teleport',
      defense: {
        slot: 'know-how',
        sanctuary: 'self-or-card',
        luck: 'draw3-keep3',
        philosophy: 'keep-goal-hand',
      },
    });
    const s = runSetupWithAi(
      createGame({ seed: 'v13-mechanics-1', playerCount: 2, targetPoints: 18, ruleset }),
    );
    const boardKeys = Object.keys(s.board);
    expect(boardKeys.length).toBeGreaterThanOrEqual(2);
    const firstCardId = s.board[boardKeys[0] as keyof typeof s.board]!.cardId;

    // 1. Single-Card Sanctuary shields a placed board card.
    const sancState: GameState = {
      ...s,
      phase: {
        kind: 'resolve-power',
        pending: {
          power: 'know-how',
          sourceKey: 'played:1',
          chainSources: ['played:1'],
          chainPowers: ['know-how'],
          greedDepth: 0,
        },
        isGreedBonus: false,
      },
    };
    const sancActions = getLegalActions(sancState);
    expect(
      sancActions.some(
        (a) =>
          a.type === 'power-sanctuary' &&
          a.target.kind === 'card' &&
          a.target.cardId === firstCardId,
      ),
    ).toBe(true);
    const shieldAct = sancActions.find(
      (a) =>
        a.type === 'power-sanctuary' && a.target.kind === 'card' && a.target.cardId === firstCardId,
    )!;
    const afterShield = applyAction(sancState, shieldAct);
    expect(afterShield.ok).toBe(true);
    if (afterShield.ok) {
      expect(afterShield.value.players[s.activePlayerIndex]?.shieldedCardId).toBe(firstCardId);
      expect(validateStateInvariants(afterShield.value)).toEqual([]);
    }

    // 2. Charm Peek & Swap enters `charm-swap` and marks opponent hand known.
    const charmState: GameState = {
      ...s,
      phase: {
        kind: 'resolve-power',
        pending: {
          power: 'charm',
          sourceKey: 'played:1',
          chainSources: ['played:1'],
          chainPowers: ['charm'],
          greedDepth: 0,
        },
        isGreedBonus: false,
      },
    };
    const charmAct = getLegalActions(charmState).find((a) => a.type === 'power-charm')!;
    const afterCharm = applyAction(charmState, charmAct);
    expect(afterCharm.ok).toBe(true);
    if (afterCharm.ok) {
      expect(afterCharm.value.phase.kind).toBe('charm-swap');
      const oppIdx = 1 - s.activePlayerIndex;
      const oppKnown = afterCharm.value.players[oppIdx]?.handKnownBy ?? [];
      expect(oppKnown.some((mask) => (mask & (1 << s.activePlayerIndex)) !== 0)).toBe(true);
      const swapActs = getLegalActions(afterCharm.value);
      expect(swapActs.some((a) => a.type === 'charm-swap-cards')).toBe(true);
    }

    // 3. Keep-Goal Philosophy moves old Goal to hand and enters `pick-goal-from-hand` with disallowCardId.
    const philState: GameState = {
      ...s,
      phase: {
        kind: 'resolve-power',
        pending: {
          power: 'philosophy',
          sourceKey: 'played:1',
          chainSources: ['played:1'],
          chainPowers: ['philosophy'],
          greedDepth: 0,
        },
        isGreedBonus: false,
      },
    };
    const oldGoalId = s.players[s.activePlayerIndex]!.goalCardId!;
    const afterPhil = applyAction(philState, { type: 'power-philosophy' });
    expect(afterPhil.ok).toBe(true);
    if (afterPhil.ok) {
      expect(afterPhil.value.phase.kind).toBe('pick-goal-from-hand');
      if (afterPhil.value.phase.kind === 'pick-goal-from-hand') {
        expect(afterPhil.value.phase.disallowCardId).toBe(oldGoalId);
      }
      const pickActs = getLegalActions(afterPhil.value);
      expect(
        pickActs.every((a) => a.type === 'pick-goal-from-hand' && a.cardId !== oldGoalId),
      ).toBe(true);
    }
  });

  test('serializeCanonicalReplay converts wire actions into canonical v4 GameReplay JSON and rejects legacy payloads', () => {
    const ruleset = createRuleset({ board: 'pm18', command: 'canon5', charm: 'flip-and-peek' });
    let s = createGame({ seed: 'canonical-replay-1', playerCount: 2, ruleset });
    const actions: GameAction[] = [];
    const rng = createAiRng('canonical-replay-1');
    for (let i = 0; i < 6 && s.phase.kind !== 'game-over'; i += 1) {
      const act = chooseAiAction(s, 'medium', rng);
      const next = applyAction(s, act);
      expect(next.ok).toBe(true);
      if (!next.ok) return;
      actions.push(act);
      s = next.value;
    }

    const canonicalRaw = serializeCanonicalReplay({
      rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
      seed: s.seed,
      playerCount: 2,
      targetPoints: s.targetPoints,
      ruleset: s.ruleset,
      actions,
    });
    const parsed = JSON.parse(canonicalRaw) as {
      rulesetSchemaVersion: number;
      seed: string;
      playerCount: number;
      ruleset: { board: string; command: string; charm: string };
      actions: Record<string, unknown>[];
    };
    expect(parsed.rulesetSchemaVersion).toBe(RULESET_SCHEMA_VERSION);
    expect(parsed.seed).toBe('canonical-replay-1');
    expect(parsed.playerCount).toBe(2);
    expect(parsed.ruleset.board).toBe('pm18');
    expect(parsed.ruleset.command).toBe('canon5');
    expect(parsed.ruleset.charm).toBe('flip-and-peek');
    expect(parsed.actions).toHaveLength(actions.length);
    expect(parsed.actions[0]).toHaveProperty('SetupGoal');

    const fromNestedRes = tryCanonicalizeReplayJson(canonicalRaw);
    expect(fromNestedRes.ok).toBe(true);
    if (!fromNestedRes.ok) return;
    expect(fromNestedRes.value.id).toMatch(/^rpl-[0-9a-f]{16}$/);
    expect(fromNestedRes.value.seed).toBe('canonical-replay-1');
    expect(fromNestedRes.value.actionCount).toBe(actions.length);

    // Reject legacy v3 flat payload cleanly.
    const invalidReplay = tryCanonicalizeReplayJson(
      JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'stub-seed',
        playerCount: 2,
        targetPoints: 10,
        ruleset: { id: 'stub-only', marketMode: 'open2' },
        actions: [],
      }),
    );
    expect(invalidReplay.ok).toBe(false);
    if (!invalidReplay.ok) {
      expect(invalidReplay.status).toBe(400);
    }
  });
});

describe('WasmGameSession lifecycle, error isolation, replay round-trip, and AI selection', () => {
  test('isolates malformed JSON and illegal actions without mutating session state, events, or replay log', () => {
    const { WasmGameSession } = ensureWasmReady();
    const ruleset = createRuleset({
      board: 'pm18',
      stealth: 'white-or-same-card',
      charm: 'peek-and-swap',
    });
    const reqJson = JSON.stringify({
      seed: 'wasm-session-isolation',
      players: [
        { name: 'Alice', control: 'human', color: '#e05347' },
        { name: 'Bob', control: 'medium', color: '#0f9aa8' },
      ],
      targetPoints: 12,
      ruleset,
      deck: null,
      deckConfig: null,
    });

    expect(() => new WasmGameSession('{bad-json')).toThrow();

    const session = new WasmGameSession(reqJson);
    try {
      expect(session.is_game_over()).toBe(false);
      for (let i = 0; i < 8 && !session.is_game_over(); i += 1) {
        const legal = JSON.parse(session.legal_actions_json(64)) as GameAction[];
        expect(legal.length).toBeGreaterThan(0);
        const deltaRaw = session.apply_action_json(JSON.stringify(legal[0]!));
        const delta = JSON.parse(deltaRaw) as { events: unknown[]; isGameOver: boolean };
        expect(typeof delta.isGameOver).toBe('boolean');
      }

      const eventsBefore = session.events_json();
      const legalBefore = session.legal_actions_json(64);
      const replayBefore = session.to_replay_json();

      expect(() => session.apply_action_json('{not valid json')).toThrow();
      expect(() =>
        session.apply_action_json(JSON.stringify({ type: 'setup-goal', cardId: 999 })),
      ).toThrow();
      expect(() =>
        session.apply_action_json(
          JSON.stringify({ type: 'power-logic', cardKey: '0,0', rotation: 6 }),
        ),
      ).toThrow();
      expect(() =>
        session.apply_action_json(
          JSON.stringify({ type: 'play-card', cardId: 999, coord: { q: 0, r: 0 }, rotation: 0 }),
        ),
      ).toThrow();

      expect(session.events_json()).toBe(eventsBefore);
      expect(session.legal_actions_json(64)).toBe(legalBefore);
      expect(session.to_replay_json()).toBe(replayBefore);
    } finally {
      session.free();
    }
  });

  test('round-trips to_replay_json -> from_replay_json and executes choose_ai_action_json', () => {
    const { WasmGameSession } = ensureWasmReady();
    const ruleset = createRuleset({ chapters: 'midlife-50' });
    const reqJson = JSON.stringify({
      seed: 'wasm-session-roundtrip',
      players: [
        { name: 'Player 1', control: 'medium', color: '#e05347' },
        { name: 'Player 2', control: 'hard', color: '#0f9aa8' },
      ],
      targetPoints: 14,
      ruleset,
      deck: null,
      deckConfig: null,
    });

    const session = new WasmGameSession(reqJson);
    let restored: InstanceType<typeof WasmGameSession> | null = null;
    try {
      for (let i = 0; i < 14 && !session.is_game_over(); i += 1) {
        const diff = i % 2 === 0 ? 'medium' : 'hard';
        const chosenRaw = session.choose_ai_action_json(diff, `ai-step-${String(i)}`, 0, 'default');
        const chosen = JSON.parse(chosenRaw) as GameAction;
        const legal = JSON.parse(session.legal_actions_json(4096)) as GameAction[];
        expect(legal).toContainEqual(chosen);
        session.apply_action_json(chosenRaw);
      }

      const replayJson = session.to_replay_json();
      expect(() => WasmGameSession.from_replay_json('{corrupt')).toThrow();

      restored = WasmGameSession.from_replay_json(replayJson);
      expect(restored.is_game_over()).toBe(session.is_game_over());
      expect(restored.to_replay_json()).toBe(replayJson);
      expect(restored.legal_actions_json(64)).toBe(session.legal_actions_json(64));
      expect(restored.events_json()).toBe(session.events_json());

      if (!session.is_game_over()) {
        const nextAct = session.choose_ai_action_json('medium', 'post-restore-step', 0);
        const restoredAct = restored.choose_ai_action_json('medium', 'post-restore-step', 0);
        expect(restoredAct).toBe(nextAct);
        session.apply_action_json(nextAct);
        restored.apply_action_json(restoredAct);
        expect(restored.events_json()).toBe(session.events_json());
        expect(restored.to_replay_json()).toBe(session.to_replay_json());
      }
    } finally {
      restored?.free();
      session.free();
    }
  });
});
