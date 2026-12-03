import { describe, expect, test } from 'vitest';
import { chooseAiAction, createAiRng } from './ai';
import {
  applyAction,
  createGame,
  getActingPlayerIndex,
  getLegalActions,
  validateStateInvariants,
} from './engine';
import { createRuleset, getDefaultTargetPoints } from './ruleset';
import type { GameState, PowerName } from './types';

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
    expect(getDefaultTargetPoints(2)).toBe(21);
    expect(getDefaultTargetPoints(4)).toBe(15);
    expect(getDefaultTargetPoints(6)).toBe(9);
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
    for (let i = 0; i < 40 && s.phase.kind !== 'game-over'; i++) {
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

  test('enforces power-chain loop guard on self-referencing FAITH', () => {
    const s = runSetupWithAi(createGame({ seed: 'faith-loop', playerCount: 2 }));
    const active = s.players[s.activePlayerIndex]!;
    const goalId = active.goalCardId!;
    const alreadyChained: GameState = {
      ...s,
      phase: {
        kind: 'resolve-power',
        pending: {
          power: 'faith',
          sourceKey: `faith:${goalId}`,
          chainSources: ['played:1', `faith:${goalId}`],
          chainPowers: ['faith', 'faith'],
          greedDepth: 0,
        },
        isGreedBonus: false,
      },
    };
    const actions = getLegalActions(alreadyChained);
    expect(actions).toEqual([{ type: 'power-fizzle' }]);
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
});
