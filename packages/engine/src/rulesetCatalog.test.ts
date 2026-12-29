import { describe, expect, it } from 'vitest';
import { createDeckGenerator, type DeckStore, type GeneratedDeck } from './deck';
import { INFINITE_PLAYMAT_RADIUS } from './hex';
import { err, ok } from './result';
import {
  CANONICAL_ONLINE_RULESET,
  CANONICAL_RULESET,
  createRuleset,
  getDefaultTargetPoints,
  getEffectiveBoardRadius,
  getEffectivePlaymatRadius,
  getEffectivePlaymatRimMode,
  rulesetSchema,
  validateRulesetCoherence,
} from './ruleset';
import {
  ALL_TUNABLE_RULESET_KEYS,
  diffRulesetFromBase,
  getEffectiveRulesetValue,
  getOptionDisabledReason,
  getVariationDisabledReason,
  isVariationEnabledOnline,
  ONLINE_RULESET_POLICY,
  RULESET_VARIATION_CATALOG,
  validateOnlineRuleset,
  type NonTunableRulesetKey,
} from './rulesetCatalog';
import { createDefaultPlayers, runSimulation, runSingleGame } from './simulate';

const NON_TUNABLE_KEYS: ReadonlySet<string> = new Set<NonTunableRulesetKey>([
  'id',
  'name',
  'description',
  'targetPointsByPlayerCount',
]);

describe('rulesetCatalog & ONLINE_RULESET_POLICY', () => {
  it('stays 1:1 synced with every tunable key in Valibot rulesetSchema', () => {
    const schemaKeys = Object.keys(rulesetSchema.entries).filter((k) => !NON_TUNABLE_KEYS.has(k));
    const catalogKeys = [...ALL_TUNABLE_RULESET_KEYS];
    expect(catalogKeys.toSorted()).toEqual(schemaKeys.toSorted());
    for (const key of catalogKeys) {
      expect(RULESET_VARIATION_CATALOG[key].key).toBe(key);
    }
  });

  it('validates CANONICAL_ONLINE_RULESET cleanly against ONLINE_RULESET_POLICY', () => {
    const res = validateOnlineRuleset(CANONICAL_ONLINE_RULESET);
    expect(res).toEqual({ ok: true });
    expect(diffRulesetFromBase(CANONICAL_ONLINE_RULESET)).toEqual([]);
  });

  it('rejects disabled variations and disabled option values explicitly', () => {
    expect(isVariationEnabledOnline('sabotageCooldownTurns')).toBe(false);
    expect(getVariationDisabledReason('sabotageCooldownTurns')).toBeTruthy();
    expect(getOptionDisabledReason('placementOverflowMode', 'stack')).toBeTruthy();
    expect(getOptionDisabledReason('placementOverflowMode', 'replace-to-discard')).toBeUndefined();

    const gated = createRuleset({
      ...CANONICAL_ONLINE_RULESET,
      sabotageCooldownTurns: 2,
      placementOverflowMode: 'stack',
    });
    const res = validateOnlineRuleset(gated, ONLINE_RULESET_POLICY, CANONICAL_ONLINE_RULESET);
    expect(res.ok).toBe(false);
    if (!res.ok) {
      expect(res.violations.map((v) => v.key).toSorted()).toEqual([
        'placementOverflowMode',
        'sabotageCooldownTurns',
      ]);
    }
  });

  it('covers default value resolution, prototype option safety, and diffs against legacy canonical', () => {
    const legacyDiff = diffRulesetFromBase(CANONICAL_RULESET, CANONICAL_ONLINE_RULESET);
    expect(legacyDiff.length).toBeGreaterThan(0);

    const bare = createRuleset({
      id: 'bare',
      name: 'Bare',
      description: 'Test optional field defaults',
    });
    for (const key of ALL_TUNABLE_RULESET_KEYS) {
      expect(getEffectiveRulesetValue(bare, key)).not.toBeUndefined();
    }

    expect(getVariationDisabledReason('optionalPower')).toBeUndefined();
    expect(getOptionDisabledReason('sabotageCooldownTurns', 'anything')).toBeTruthy();
    expect(getOptionDisabledReason('optionalPower', 'true')).toBeUndefined();

    // Prototype keys on gate.disabledOptions must never masquerade as disabled options
    expect(getOptionDisabledReason('placementOverflowMode', 'toString')).toBeUndefined();
    expect(getOptionDisabledReason('placementOverflowMode', 'constructor')).toBeUndefined();
    expect(getOptionDisabledReason('powerChainMode', 'valueOf')).toBeUndefined();
  });

  it('covers ruleset radius/rim helpers, Result constructors, cached DeckGenerator, and simulation', () => {
    expect(ok(42)).toEqual({ ok: true, value: 42 });
    expect(err('boom')).toEqual({ ok: false, error: 'boom' });

    const open = createRuleset({ infinitePlaymat: false, boardRadiusLimit: null });
    expect(getEffectiveBoardRadius(open)).toBeNull();
    expect(getEffectivePlaymatRadius(open)).toBeNull();
    expect(getEffectivePlaymatRimMode(open)).toBe('full18-loops');
    expect(getDefaultTargetPoints(7, open)).toBe(7);

    const pm = createRuleset({ infinitePlaymat: true, playmatRimMode: 'half9-loops' });
    expect(getEffectiveBoardRadius(pm)).toBe(INFINITE_PLAYMAT_RADIUS);
    expect(getEffectivePlaymatRadius(pm)).toBe(INFINITE_PLAYMAT_RADIUS);
    expect(getEffectivePlaymatRimMode(pm)).toBe('half9-loops');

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
      CANONICAL_ONLINE_RULESET,
      6,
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
      ruleset: CANONICAL_ONLINE_RULESET,
      targetPoints: 6,
      seedPrefix: 'unit-sim-batch',
      deckGenerator: gen,
    });
    expect(batch.gamesRequested).toBe(1);
  });

  it('enforces all RulesetSpec cross-field coherence invariants', () => {
    expect(validateRulesetCoherence(CANONICAL_ONLINE_RULESET)).toEqual({ ok: true });
    expect(validateRulesetCoherence(CANONICAL_RULESET)).toEqual({ ok: true });
    expect(
      validateRulesetCoherence({
        devianceMode: 'swap-cards',
        knowHowMode: 'remove-only',
        luckMode: 'sanctuary',
        marketMode: 'open2',
        goalSwapMode: 'draw2-pick1',
        creativityMode: 'board-or-market',
      }),
    ).toEqual({ ok: true });

    const dualSanc = validateRulesetCoherence({
      devianceMode: 'sanctuary',
      knowHowMode: 'sanctuary',
    });
    expect(dualSanc.ok).toBe(false);
    if (!dualSanc.ok) {
      expect(dualSanc.violations).toHaveLength(1);
      expect(dualSanc.violations[0]?.code).toBe('MULTIPLE_SANCTUARY_SLOTS');
      expect(dualSanc.violations[0]?.fields).toEqual(['devianceMode', 'knowHowMode']);
    }

    const tripleSanc = validateRulesetCoherence({
      devianceMode: 'sanctuary',
      knowHowMode: 'sanctuary',
      luckMode: 'sanctuary',
    });
    expect(tripleSanc.ok).toBe(false);
    if (!tripleSanc.ok) {
      expect(tripleSanc.violations[0]?.fields).toEqual(['devianceMode', 'knowHowMode', 'luckMode']);
    }

    const marketCrossroads = validateRulesetCoherence({
      marketMode: 'open3',
      goalSwapMode: 'crossroads3',
    });
    expect(marketCrossroads.ok).toBe(false);
    if (!marketCrossroads.ok) {
      expect(marketCrossroads.violations.map((v) => v.code)).toEqual([
        'MARKET_AND_CROSSROADS_CONFLICT',
      ]);
    }

    const creativityNoMarket = validateRulesetCoherence({
      marketMode: 'blind-deck',
      creativityMode: 'board-or-market',
    });
    expect(creativityNoMarket.ok).toBe(false);
    if (!creativityNoMarket.ok) {
      expect(creativityNoMarket.violations.map((v) => v.code)).toEqual([
        'CREATIVITY_REQUIRES_OPEN_MARKET',
      ]);
    }

    // Multiple simultaneous violations are all reported
    const combined = validateRulesetCoherence({
      devianceMode: 'sanctuary',
      luckMode: 'sanctuary',
      creativityMode: 'board-or-market',
    });
    expect(combined.ok).toBe(false);
    if (!combined.ok) {
      expect(combined.violations.map((v) => v.code)).toEqual([
        'MULTIPLE_SANCTUARY_SLOTS',
        'CREATIVITY_REQUIRES_OPEN_MARKET',
      ]);
    }
  });
});
