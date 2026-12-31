import { createRuleset, RULESET_PRESETS } from '@lablife/engine';
import { describe, expect, it } from 'vitest';
import {
  applyLockedRulesetAxes,
  applySanctuarySlot,
  EXPOSED_TUNABLE_RULESET_KEYS,
  isLockedRulesetKey,
  PLAYTEST_CANONICAL_RULESET,
  resolveSanctuarySlot,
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

  it('switches sanctuary slot between deviance, know-how, luck, and none while keeping non-Sanctuary Know-How remove-only', () => {
    expect(resolveSanctuarySlot(PLAYTEST_CANONICAL_RULESET)).toBe('deviance');

    const withKnowHow = applySanctuarySlot(PLAYTEST_CANONICAL_RULESET, 'know-how');
    expect(resolveSanctuarySlot(withKnowHow)).toBe('know-how');
    expect(withKnowHow.devianceMode).toBe('swap-cards');
    expect(withKnowHow.knowHowMode).toBe('sanctuary');
    expect(withKnowHow.luckMode).toBe('draw3-keep3');

    const withLuck = applySanctuarySlot(withKnowHow, 'luck');
    expect(resolveSanctuarySlot(withLuck)).toBe('luck');
    expect(withLuck.devianceMode).toBe('swap-cards');
    expect(withLuck.knowHowMode).toBe('remove-only');
    expect(withLuck.luckMode).toBe('sanctuary');

    const withNone = applySanctuarySlot(withLuck, 'none');
    expect(resolveSanctuarySlot(withNone)).toBe('none');
    expect(withNone.devianceMode).toBe('swap-cards');
    expect(withNone.knowHowMode).toBe('remove-only');
    expect(withNone.luckMode).toBe('draw3-keep3');

    const backToDeviance = applySanctuarySlot(withKnowHow, 'deviance');
    expect(resolveSanctuarySlot(backToDeviance)).toBe('deviance');
    expect(backToDeviance.devianceMode).toBe('sanctuary');
    expect(backToDeviance.knowHowMode).toBe('remove-only');
  });
});
