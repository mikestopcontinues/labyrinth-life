import { describe, expect, it } from 'vitest';
import {
  CANONICAL_ONLINE_RULESET,
  CANONICAL_RULESET,
  createRuleset,
  rulesetSchema,
} from './ruleset';
import {
  ALL_TUNABLE_RULESET_KEYS,
  decodeRulesetOverridesParam,
  diffRulesetFromBase,
  encodeRulesetOverridesParam,
  getEffectiveRulesetValue,
  getOptionDisabledReason,
  getVariationDisabledReason,
  isVariationEnabledOnline,
  ONLINE_RULESET_POLICY,
  RULESET_VARIATION_CATALOG,
  validateOnlineRuleset,
  type NonTunableRulesetKey,
} from './rulesetCatalog';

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
    expect(encodeRulesetOverridesParam(CANONICAL_ONLINE_RULESET)).toBeUndefined();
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

  it('round-trips arbitrary ruleset overrides cleanly through compact URL encoding', () => {
    const customized = createRuleset({
      ...CANONICAL_ONLINE_RULESET,
      infinitePlaymat: true,
      playmatRimMode: 'half9-loops',
      optionalPower: true,
      freshHexMode: 'once-per-turn',
      goalSwapMode: 'crossroads3',
      commandSteps: 3,
      disabledPowers: ['charm', 'greed'],
    });

    const encoded = encodeRulesetOverridesParam(customized, CANONICAL_ONLINE_RULESET);
    expect(encoded).toBeDefined();
    expect(encoded).toContain('optionalPower:true');
    expect(encoded).toContain('freshHexMode:once-per-turn');
    expect(encoded).toContain('disabledPowers:charm+greed');

    const decoded = decodeRulesetOverridesParam(encoded, CANONICAL_ONLINE_RULESET);
    expect(decoded.invalidTokens).toEqual([]);
    expect(getEffectiveRulesetValue(decoded.ruleset, 'optionalPower')).toBe(true);
    expect(getEffectiveRulesetValue(decoded.ruleset, 'freshHexMode')).toBe('once-per-turn');
    expect(getEffectiveRulesetValue(decoded.ruleset, 'goalSwapMode')).toBe('crossroads3');
    expect(getEffectiveRulesetValue(decoded.ruleset, 'commandSteps')).toBe(3);
    expect(getEffectiveRulesetValue(decoded.ruleset, 'disabledPowers')).toEqual(['charm', 'greed']);
    expect(getEffectiveRulesetValue(decoded.ruleset, 'infinitePlaymat')).toBe(true);
    expect(getEffectiveRulesetValue(decoded.ruleset, 'playmatRimMode')).toBe('half9-loops');
  });

  it('reports invalid override tokens without throwing and diffs cleanly against legacy canonical', () => {
    const decoded = decodeRulesetOverridesParam(
      'unknownKey:1,commandSteps:999,optionalPower:true',
      CANONICAL_ONLINE_RULESET,
    );
    expect(decoded.invalidTokens).toEqual(['unknownKey:1', 'commandSteps:999']);
    expect(getEffectiveRulesetValue(decoded.ruleset, 'optionalPower')).toBe(true);

    const legacyDiff = diffRulesetFromBase(CANONICAL_RULESET, CANONICAL_ONLINE_RULESET);
    expect(legacyDiff.length).toBeGreaterThan(0);
  });

  it('covers default value resolution and every override token parser branch', () => {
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

    const parsed = decodeRulesetOverridesParam(
      'optionalPower:1,infinitePlaymat:0,boardRadiusLimit:null,boardRadiusLimit:3,commandSteps:3,disabledPowers:none,badToken,unknownKey:1,commandSteps:99,boardRadiusLimit:99,voidBehavior:bogus,disabledPowers:notapower,optionalPower:maybe',
      CANONICAL_ONLINE_RULESET,
    );
    expect(parsed.ruleset.optionalPower).toBe(true);
    expect(parsed.ruleset.infinitePlaymat).toBe(false);
    expect(parsed.ruleset.boardRadiusLimit).toBe(3);
    expect(parsed.ruleset.commandSteps).toBe(3);
    expect(parsed.ruleset.disabledPowers).toEqual([]);
    expect(parsed.invalidTokens).toEqual([
      'badToken',
      'unknownKey:1',
      'commandSteps:99',
      'boardRadiusLimit:99',
      'voidBehavior:bogus',
      'disabledPowers:notapower',
      'optionalPower:maybe',
    ]);

    const empty = decodeRulesetOverridesParam('   ', CANONICAL_ONLINE_RULESET);
    expect(empty.ruleset).toBe(CANONICAL_ONLINE_RULESET);
    expect(empty.invalidTokens).toEqual([]);
  });
});
