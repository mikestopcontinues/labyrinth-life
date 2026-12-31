import { createRuleset, RULESET_PRESETS } from '@lablife/engine';
import { describe, expect, it } from 'vitest';
import {
  applyLockedRulesetAxes,
  EXPOSED_TUNABLE_RULESET_KEYS,
  isLockedRulesetKey,
  PLAYTEST_CANONICAL_RULESET,
} from './lockedRulesetAxes';

describe('lockedRulesetAxes', () => {
  it('excludes all 7 wire keys belonging to the 5 locked MP axes from exposed Settings keys', () => {
    const lockedKeys = [
      'deckExhaustionMode',
      'knowHowMode',
      'mismatchPoints',
      'deadEndPenalty',
      'voidPoints',
      'optionalPower',
      'turnOrderMode',
    ] as const;

    for (const key of lockedKeys) {
      expect(isLockedRulesetKey(key)).toBe(true);
      expect(EXPOSED_TUNABLE_RULESET_KEYS).not.toContain(key);
    }
    expect(isLockedRulesetKey('midStridePlay')).toBe(false);
    expect(EXPOSED_TUNABLE_RULESET_KEYS).toContain('midStridePlay');
  });

  it('clamps all 5 locked axes to their canonical selections while preserving Know-How Sanctuary slot', () => {
    expect(PLAYTEST_CANONICAL_RULESET).toMatchObject({
      deckExhaustionMode: 'reshuffle-then-sudden-death',
      knowHowMode: 'remove-only',
      mismatchPoints: 0,
      deadEndPenalty: -1,
      voidPoints: -1,
      optionalPower: true,
      turnOrderMode: 'choice-per-turn',
    });

    const overridden = createRuleset({
      ...PLAYTEST_CANONICAL_RULESET,
      deckExhaustionMode: 'sudden-death-only',
      knowHowMode: 'remove-and-draw',
      mismatchPoints: -1,
      deadEndPenalty: 0,
      voidPoints: 0,
      optionalPower: false,
      turnOrderMode: 'move-then-play',
    });
    expect(applyLockedRulesetAxes(overridden)).toMatchObject({
      deckExhaustionMode: 'reshuffle-then-sudden-death',
      knowHowMode: 'remove-only',
      mismatchPoints: 0,
      deadEndPenalty: -1,
      voidPoints: -1,
      optionalPower: true,
      turnOrderMode: 'choice-per-turn',
    });

    const kit3 = RULESET_PRESETS.find((r) => r.id === 'v8-kit3-max-bgg-open')!;
    const lockedKit3 = applyLockedRulesetAxes(kit3);
    expect(lockedKit3.knowHowMode).toBe('sanctuary');
    expect(lockedKit3.optionalPower).toBe(true);
    expect(lockedKit3.turnOrderMode).toBe('choice-per-turn');
    expect(lockedKit3.deckExhaustionMode).toBe('reshuffle-then-sudden-death');
  });
});
