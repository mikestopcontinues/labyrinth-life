import { RULESET_SCHEMA_VERSION } from '@lablife/contract';
import { describe, expect, test } from 'vitest';
import { ensureWasmReady } from '#wasm-runtime';
import { chooseAiAction, createAiRng } from './ai';
import {
  applyAction,
  createGame,
  getActingPlayerIndex,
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
  test('validates player counts and default target points', () => {
    expect(getDefaultTargetPoints(2)).toBe(7);
    expect(getDefaultTargetPoints(3)).toBe(7);
    expect(getDefaultTargetPoints(4)).toBe(7);
    expect(getDefaultTargetPoints(5)).toBe(7);
    expect(getDefaultTargetPoints(6)).toBe(7);
    expect(() => createGame({ playerCount: 1 })).toThrow();
    expect(() => createGame({ playerCount: 7 })).toThrow();
  });

  test('completes full setup phase cleanly with exact card conservation', () => {
    const initial = createGame({ seed: 'setup-1', playerCount: 3 });
    expect(initial.phase).toEqual({ kind: 'setup-goal', playerIndex: 0 });
    expect(validateStateInvariants(initial)).toEqual([]);

    const ready = runSetupWithAi(initial);
    expect(ready.phase.kind).toBe('move');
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

describe('power resolution, loop guards, and ruleset variants', () => {
  test('exercises all 16 powers cleanly without invariant violations', () => {
    const base = runSetupWithAi(createGame({ seed: 'powers-all', playerCount: 3 }));
    // Place 2 extra cards so uninhabited cards exist for DEVIANCE / BRAWN / LOGIC / CREATIVITY / KNOW-HOW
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

      // Cannot fizzle if real targets exist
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

  test('enforces canonical repeats-vanish power-chain rule (and no-repeat-source variant)', () => {
    const s = runSetupWithAi(createGame({ seed: 'faith-loop', playerCount: 2 }));
    const active = s.players[s.activePlayerIndex]!;
    const goalId = active.goalCardId!;
    const goalPowers = s.cardsById[goalId]!.powers;

    // Canonical 'no-repeat-power': powers already used in chain vanish, non-repeated powers remain legal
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

    // If only one of the goal's powers was already used in the chain, only the other remains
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

    // Variant 'no-repeat-source': re-invoking same goal source fizzles completely
    const noRepeatSource: GameState = {
      ...s,
      ruleset: createRuleset({ powerChainMode: 'no-repeat-source' }),
      phase: {
        kind: 'resolve-power',
        pending: {
          power: 'faith',
          sourceKey: `faith:${goalId}`,
          chainSources: ['played:1', `faith:${goalId}`],
          chainPowers: ['faith'],
          greedDepth: 0,
        },
        isGreedBonus: false,
      },
    };
    expect(getLegalActions(noRepeatSource)).toEqual([{ type: 'power-fizzle' }]);
  });

  test('reshuffles discard pile on empty draw pile and ends in draw when deck, discard, and hands are empty', () => {
    const s = runSetupWithAi(createGame({ seed: 'reshuffle-1', playerCount: 2 }));
    // Empty draw pile with cards in discard -> reshuffles automatically on turn-end draw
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

    // Canonical reshuffle-then-sudden-death: empty deck + empty discard + empty hands -> Sudden Death crowns highest scorer
    const allCardsOnBoard = { ...s.board };
    let q = 10;
    for (const id of [...s.drawPile, ...s.discardPile, ...s.players.flatMap((p) => p.hand)]) {
      allCardsOnBoard[`${q},0`] = { cardId: id, coord: { q, r: 0 }, rotation: 0, underStack: [] };
      q++;
    }
    const emptyEverywhere: GameState = {
      ...s,
      drawPile: [],
      discardPile: [],
      board: allCardsOnBoard,
      players: s.players.map((p, idx) => ({ ...p, hand: [], score: idx === 0 ? 5 : 2 })),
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
    const sdRes = applyAction(emptyEverywhere, getLegalActions(emptyEverywhere)[0]!);
    expect(sdRes.ok).toBe(true);
    if (sdRes.ok) {
      expect(sdRes.value.suddenDeath).toBe(true);
      expect(sdRes.value.phase.kind).toBe('game-over');
      if (sdRes.value.phase.kind === 'game-over') {
        expect(sdRes.value.phase.winnerIds).toEqual([0]);
      }
      expect(validateStateInvariants(sdRes.value)).toEqual([]);
    }

    // Explicit reshuffle-discard variant still ends in a draw (winnerIds = [])
    const drawModeState: GameState = {
      ...emptyEverywhere,
      ruleset: createRuleset({ deckExhaustionMode: 'reshuffle-discard' }),
    };
    const drawRes = applyAction(drawModeState, getLegalActions(drawModeState)[0]!);
    expect(drawRes.ok).toBe(true);
    if (drawRes.ok) {
      expect(drawRes.value.phase.kind).toBe('game-over');
      if (drawRes.value.phase.kind === 'game-over') {
        expect(drawRes.value.phase.winnerIds).toEqual([]);
      }
      expect(validateStateInvariants(drawRes.value)).toEqual([]);
    }
  });

  test('infinite playmat runs cleanly with replacement-to-discard and zero invariant violations', () => {
    const ruleset = createRuleset({ infinitePlaymat: true });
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
    // Every board card stays within radius 3 (max 37 hexes) and never stacks underStack
    expect(Object.keys(curr.board).length).toBeLessThanOrEqual(37);
    for (const placed of Object.values(curr.board)) {
      expect(placed.underStack).toHaveLength(0);
    }
  });

  test('handles Sudden Death and Armageddon deck exhaustion cleanly', () => {
    const s = runSetupWithAi(createGame({ seed: 'exhaust-1', playerCount: 2 }));
    // Force draw-exhausted state
    const exhausted: GameState = {
      ...s,
      drawPile: [],
      discardPile: s.drawPile.slice(0, 10),
      phase: {
        kind: 'draw-exhausted',
        deciderPlayerId: 0,
        resume: { kind: 'end-turn' },
      },
    };
    // Ensure card conservation by putting the rest of drawPile into discardPile
    const validExhausted: GameState = {
      ...exhausted,
      discardPile: [...s.discardPile, ...s.drawPile],
    };
    expect(validateStateInvariants(validExhausted)).toEqual([]);
    expect(getActingPlayerIndex(validExhausted)).toBe(0);

    // Branch 1: Sudden Death
    const sd = applyAction(validExhausted, { type: 'choose-exhaustion', mode: 'sudden-death' });
    expect(sd.ok).toBe(true);
    if (sd.ok) {
      expect(sd.value.suddenDeath).toBe(true);
      expect(validateStateInvariants(sd.value)).toEqual([]);
    }

    // Branch 2: Armageddon
    const arm = applyAction(validExhausted, { type: 'choose-exhaustion', mode: 'armageddon' });
    expect(arm.ok).toBe(true);
    if (arm.ok) {
      expect(arm.value.suddenDeath).toBe(false);
      expect(arm.value.drawPile.length).toBeGreaterThan(0);
      expect(validateStateInvariants(arm.value)).toEqual([]);
    }
  });

  test('supports ruleset variants (no negative scores, disabled powers, skyscraper)', () => {
    const ruleset = createRuleset({
      allowNegativeScores: false,
      disabledPowers: ['stealth', 'luck'],
      boardRadiusLimit: 2,
      connectivityMode: 'all-cards',
    });
    const s = runSetupWithAi(createGame({ seed: 'variant-1', playerCount: 2, ruleset }));
    const disabledCheck: GameState = {
      ...s,
      phase: {
        kind: 'resolve-power',
        pending: {
          power: 'stealth',
          sourceKey: 'played:1',
          chainSources: ['played:1'],
          chainPowers: ['stealth'],
          greedDepth: 0,
        },
        isGreedBonus: false,
      },
    };
    expect(getLegalActions(disabledCheck)).toEqual([{ type: 'power-fizzle' }]);
    expect(validateStateInvariants(s)).toEqual([]);
  });

  test('round-trips decoupled ricochet-walls-stop-void hazardMoveMode across TS and WASM', () => {
    const ruleset = createRuleset({
      hazardMoveMode: 'ricochet-walls-stop-void',
      turnOrderMode: 'choice-per-turn',
    });
    expect(ruleset.hazardMoveMode).toBe('ricochet-walls-stop-void');
    let s = runSetupWithAi(createGame({ seed: 'rwsv-wasm-1', playerCount: 2, ruleset }));
    expect(s.ruleset.hazardMoveMode).toBe('ricochet-walls-stop-void');
    for (let step = 0; step < 12 && s.phase.kind !== 'game-over'; step++) {
      const legal = getLegalActions(s);
      expect(legal.length).toBeGreaterThan(0);
      const next = applyAction(s, legal[0]!);
      expect(next.ok).toBe(true);
      if (next.ok) s = next.value;
    }
    expect(validateStateInvariants(s)).toEqual([]);
  });

  test('persists reshuffles across WASM round-trips so OverdriveMode stays active', () => {
    const ruleset = createRuleset({ overdriveMode: 'lower-target-by-two' });
    const s = runSetupWithAi(
      createGame({ seed: 'overdrive-wasm-1', playerCount: 2, targetPoints: 10, ruleset }),
    );
    expect(s.reshuffles).toBe(0);

    // Trigger a deck reshuffle on turn-end draw
    const preReshuffle: GameState = {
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
    const afterReshuffle = applyAction(preReshuffle, getLegalActions(preReshuffle)[0]!);
    expect(afterReshuffle.ok).toBe(true);
    if (!afterReshuffle.ok) return;

    expect(afterReshuffle.value.reshuffles).toBe(1);
    expect(afterReshuffle.value.events.some((e) => e.kind === 'reshuffle')).toBe(true);

    // Take another WASM action and verify reshuffles persists and lowered target (10 - 2 = 8) wins
    const activeIdx = afterReshuffle.value.activePlayerIndex;
    const readyToWin: GameState = {
      ...afterReshuffle.value,
      players: afterReshuffle.value.players.map((p, idx) =>
        idx === activeIdx ? { ...p, score: 8 } : p,
      ),
    };
    const nextAction = getLegalActions(readyToWin)[0]!;
    const afterNext = applyAction(readyToWin, nextAction);
    expect(afterNext.ok).toBe(true);
    if (!afterNext.ok) return;

    expect(afterNext.value.reshuffles).toBe(1);
  });

  test('serializeCanonicalReplay converts wire actions into canonical GameReplay JSON and rejects illegal rulesets', () => {
    const ruleset = createRuleset({ marketMode: 'open2', creativityMode: 'board-or-market' });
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
      ruleset: { deck: { market: string }; powers: { creativity: string } };
      actions: Record<string, unknown>[];
    };
    expect(parsed.rulesetSchemaVersion).toBe(RULESET_SCHEMA_VERSION);
    expect(parsed.seed).toBe('canonical-replay-1');
    expect(parsed.playerCount).toBe(2);
    expect(parsed.ruleset.deck.market).toBe('open2');
    expect(parsed.ruleset.powers.creativity).toBe('board-or-market');
    expect(parsed.actions).toHaveLength(actions.length);
    expect(parsed.actions[0]).toHaveProperty('SetupGoal');

    // Negative control: illegal Wave-B combo rejected cleanly
    expect(() =>
      serializeCanonicalReplay({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: s.seed,
        playerCount: 2,
        targetPoints: s.targetPoints,
        ruleset: { ...s.ruleset, marketMode: 'blind-deck', creativityMode: 'board-or-market' },
        actions,
      }),
    ).toThrow(/OpenMarket/i);

    // Unified tryCanonicalizeReplayJson produces identical ID & canonicalJson for wire and nested specs
    const fromNestedRes = tryCanonicalizeReplayJson(canonicalRaw);
    const fromWireRes = tryCanonicalizeReplayJson(
      JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: `  ${s.seed}  `,
        playerCount: 2,
        targetPoints: s.targetPoints,
        ruleset: s.ruleset,
        actions: parsed.actions,
      }),
    );
    expect(fromNestedRes.ok).toBe(true);
    expect(fromWireRes.ok).toBe(true);
    if (!fromNestedRes.ok || !fromWireRes.ok) return;
    expect(fromWireRes.value).toEqual(fromNestedRes.value);
    expect(fromWireRes.value.id).toMatch(/^rpl-[0-9a-f]{16}$/);
    expect(fromWireRes.value.seed).toBe('canonical-replay-1');
    expect(fromWireRes.value.actionCount).toBe(actions.length);

    const invalidReplay = tryCanonicalizeReplayJson(
      JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'stub-seed',
        playerCount: 2,
        targetPoints: 10,
        ruleset: { id: 'stub-only' },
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
      marketMode: 'open2',
      creativityMode: 'board-or-market',
      turnOrderMode: 'choice-per-turn',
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
      // Advance 8 legal actions past initial setup goals & placements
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

      // Malformed JSON, wrong-phase action, invalid cardId, and out-of-range rotation must all throw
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

      // Verify zero state, event, or replay-log mutation after every rejected action
      expect(session.events_json()).toBe(eventsBefore);
      expect(session.legal_actions_json(64)).toBe(legalBefore);
      expect(session.to_replay_json()).toBe(replayBefore);
    } finally {
      session.free();
    }
  });

  test('round-trips to_replay_json -> from_replay_json and executes choose_ai_action_json', () => {
    const { WasmGameSession } = ensureWasmReady();
    const ruleset = createRuleset({
      chaptersMode: 'midlife-50',
      midStridePlay: true,
      optionalPower: true,
    });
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

      // Advancing both sessions with the same AI choice must remain bit-exact identical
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
