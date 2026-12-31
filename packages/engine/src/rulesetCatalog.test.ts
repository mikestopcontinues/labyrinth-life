import { CANONICAL_RULESET_SPEC } from '@lablife/contract';
import { describe, expect, it } from 'vitest';
import { createDeckGenerator, type DeckStore, type GeneratedDeck } from './deck';
import { INFINITE_PLAYMAT_RADIUS } from './hex';
import { err, ok } from './result';
import {
  CANONICAL_RULESET,
  createRuleset,
  getDefaultTargetPoints,
  getEffectiveBoardRadius,
  getEffectivePlaymatRadius,
  getEffectivePlaymatRimMode,
  rulesetSpecSchema,
  validateDefenseCoherence,
} from './ruleset';
import {
  ALL_RULESET_FIELD_KEYS,
  diffRulesetFromBase,
  RULESET_VARIATION_CATALOG,
} from './rulesetCatalog';
import { createDefaultPlayers, runSimulation, runSingleGame } from './simulate';

describe('rulesetCatalog & algebraic RulesetSpec v4', () => {
  it('stays 1:1 synced with every key in Valibot rulesetSpecSchema', () => {
    const schemaKeys = Object.keys(rulesetSpecSchema.entries);
    const catalogKeys = [...ALL_RULESET_FIELD_KEYS];
    expect(catalogKeys.toSorted()).toEqual(schemaKeys.toSorted());
    for (const key of catalogKeys) {
      expect(RULESET_VARIATION_CATALOG[key].key).toBe(key);
    }
  });

  it('diffs RulesetSpec cleanly against CANONICAL_RULESET_SPEC across 14 axes', () => {
    expect(diffRulesetFromBase(CANONICAL_RULESET, CANONICAL_RULESET_SPEC)).toEqual([]);
    const modified = createRuleset({
      board: 'pm18',
      stealth: 'local-teleport',
      charm: 'peek-and-swap',
      defense: {
        slot: 'luck',
        sanctuary: 'self-or-card',
        philosophy: 'keep-goal-hand',
      },
    });
    const diffs = diffRulesetFromBase(modified, CANONICAL_RULESET_SPEC);
    const ids = diffs.map((d) => d.axisId).toSorted();
    expect(ids).toEqual([
      'board',
      'charm',
      'luck',
      'philosophy',
      'sanctuary-mode',
      'sanctuary-slot',
      'stealth',
    ]);
  });

  it('covers ruleset radius/rim helpers, Result constructors, cached DeckGenerator, and simulation', () => {
    expect(ok(42)).toEqual({ ok: true, value: 42 });
    expect(err('boom')).toEqual({ ok: false, error: 'boom' });

    const open = createRuleset({ board: 'open' });
    expect(getEffectiveBoardRadius(open)).toBeNull();
    expect(getEffectivePlaymatRadius(open)).toBeNull();
    expect(getEffectivePlaymatRimMode(open)).toBe('full18-loops');
    expect(getDefaultTargetPoints(2)).toBe(24);
    expect(getDefaultTargetPoints(7)).toBe(12);

    const pm = createRuleset({ board: 'pm18' });
    expect(getEffectiveBoardRadius(pm)).toBe(INFINITE_PLAYMAT_RADIUS);
    expect(getEffectivePlaymatRadius(pm)).toBe(INFINITE_PLAYMAT_RADIUS);
    expect(getEffectivePlaymatRimMode(pm)).toBe('full18-loops');

    const stored = new Map<string, GeneratedDeck>();
    const store: DeckStore = {
      findBySeed: (seed, _cfg, hash) => stored.get(`${seed}:${hash}`) ?? null,
      save: (deck) => {
        stored.set(`${deck.seed}:${deck.specHash}`, deck);
      },
    };
    const gen = createDeckGenerator(store);
    const first = gen.getOrCreateDeck('cache-unit-seed');
    expect(first.source).toBe('generated');
    const second = gen.getOrCreateDeck('cache-unit-seed');
    expect(second.source).toBe('store');
    expect(second.specHash).toBe(first.specHash);

    const single = runSingleGame(
      'sim-single-unit',
      createDefaultPlayers(2, ['easy', 'easy']),
      CANONICAL_RULESET,
      10,
      400,
      true,
      undefined,
      gen,
    );
    expect(single.invariantErrors).toEqual([]);
    expect(single.steps).toBeGreaterThan(0);

    const batch = runSimulation({
      games: 1,
      playerCount: 2,
      difficulties: ['easy', 'easy'],
      ruleset: CANONICAL_RULESET,
      targetPoints: 10,
      seedPrefix: 'unit-sim-batch',
      deckGenerator: gen,
    });
    expect(batch.gamesRequested).toBe(1);
  });

  it('enforces DefenseSlot coherence via validateDefenseCoherence', () => {
    expect(
      validateDefenseCoherence({
        sanctuary_slot: 'know-how',
        sanctuary_mode: 'self-or-card',
        luck: 'draw3-keep3',
        philosophy_mode: 'keep-goal-hand',
      }).ok,
    ).toBe(true);

    const conflict = validateDefenseCoherence({
      sanctuary_slot: 'luck',
      sanctuary_mode: 'card-only',
      luck: 'draw3-keep3',
      philosophy_mode: 'discard-blind-top',
    });
    expect(conflict.ok).toBe(false);
    if (!conflict.ok) {
      expect(conflict.violations[0]?.code).toBe('LUCK_SANCTUARY_CONFLICT');
    }

    const unexpectedScope = validateDefenseCoherence({
      sanctuary_slot: 'none',
      sanctuary_mode: 'self-or-perim',
      luck: 'replace-hand',
      philosophy_mode: 'discard-blind-top',
    });
    expect(unexpectedScope.ok).toBe(false);
  });
});
