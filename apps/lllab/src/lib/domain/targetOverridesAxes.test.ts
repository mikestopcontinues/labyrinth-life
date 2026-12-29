import { describe, expect, it } from 'vitest';
import type { ConfigAxes } from './schemas';
import {
  canonicalizeAxesForPriorityQueue,
  effectiveChaptersMode,
  effectiveCreativityMode,
  effectiveDeckExhaustion,
  effectiveFaithMode,
  effectiveFreshHex,
  effectiveGoalSwap,
  effectiveGreedReinvention,
  effectiveKnowHow,
  effectiveLastLapFinale,
  effectiveMarketMode,
  effectiveMidStridePlay,
  effectiveMoveSteps,
  effectivePowerUse,
  effectiveSideHustleMode,
  effectiveTwoPlayerMode,
  semanticPriorityCellKey,
} from './targetOverridesAxes';

const BASE_AXES: ConfigAxes = {
  board: 'open',
  turn_order: 'choice',
  hazards: 'physical-only',
  void_rule: 'optional-swap',
  hazard_move: 'stop',
  luck: 'draw3-keep3',
  sanctuary_slot: 'deviance',
  sanctuary_mode: 'perim-inhab',
  command: 'canon5',
  rules_weight: 5,
};

describe('targetOverridesAxes normalization & priority queue canonicalization', () => {
  it('resolves know-how override defaults cleanly across all sanctuary slots', () => {
    expect(effectiveKnowHow('know-how', 'remove-only')).toBe('');
    expect(effectiveKnowHow('know-how', 'remove-and-draw')).toBe('');
    expect(effectiveKnowHow('deviance', 'remove-only')).toBe('remove-only');
    expect(effectiveKnowHow('deviance', 'remove-and-draw')).toBe('remove-and-draw');
    expect(effectiveKnowHow('deviance', undefined)).toBe('remove-and-draw');
    expect(effectiveKnowHow('none', 'remove-and-draw')).toBe('remove-and-draw');
    expect(effectiveKnowHow('none', 'remove-only')).toBe('remove-only');
    expect(effectiveKnowHow('none', undefined)).toBe('remove-only');
    expect(effectiveKnowHow('luck', 'remove-and-draw')).toBe('remove-and-draw');
    expect(effectiveKnowHow('luck', undefined)).toBe('remove-only');
  });

  it('normalizes deck exhaustion, move steps, and standalone sweep axes with safe fallbacks', () => {
    expect(effectiveDeckExhaustion('no-reshuffle-sd')).toBe('no-reshuffle-sd');
    expect(effectiveDeckExhaustion('reshuffle')).toBe('reshuffle');
    expect(effectiveDeckExhaustion(undefined)).toBe('reshuffle');
    expect(effectiveDeckExhaustion('unknown')).toBe('reshuffle');

    expect(effectiveMoveSteps()).toBe('5');
    expect(effectiveMoveSteps('7')).toBe('5');

    expect(effectivePowerUse('optional')).toBe('optional');
    expect(effectivePowerUse(undefined)).toBe('mandatory');
    expect(effectivePowerUse('invalid-power-use')).toBe('mandatory');

    expect(effectiveFreshHex('once-per-turn')).toBe('once-per-turn');
    expect(effectiveFreshHex('exclude-turn-start')).toBe('exclude-turn-start');
    expect(effectiveFreshHex(undefined)).toBe('off');
    expect(effectiveFreshHex('bogus')).toBe('off');

    expect(effectiveMarketMode('open-2')).toBe('open-2');
    expect(effectiveMarketMode('open-3')).toBe('open-3');
    expect(effectiveMarketMode(undefined)).toBe('blind-deck');
    expect(effectiveMarketMode('invalid')).toBe('blind-deck');

    expect(effectiveChaptersMode('midlife-50')).toBe('midlife-50');
    expect(effectiveChaptersMode('three-act-33-66')).toBe('three-act-33-66');
    expect(effectiveChaptersMode(undefined)).toBe('off');
    expect(effectiveChaptersMode('nope')).toBe('off');

    expect(effectiveSideHustleMode('luck-only')).toBe('luck-only');
    expect(effectiveSideHustleMode('greed-only')).toBe('greed-only');
    expect(effectiveSideHustleMode(undefined)).toBe('off');
    expect(effectiveSideHustleMode('nope')).toBe('off');

    expect(effectiveGreedReinvention('on')).toBe('on');
    expect(effectiveGreedReinvention(undefined)).toBe('off');
    expect(effectiveGreedReinvention('nope')).toBe('off');

    expect(effectiveLastLapFinale('on')).toBe('on');
    expect(effectiveLastLapFinale(undefined)).toBe('off');
    expect(effectiveLastLapFinale('nope')).toBe('off');

    expect(effectiveMidStridePlay('on')).toBe('on');
    expect(effectiveMidStridePlay(undefined)).toBe('off');
    expect(effectiveMidStridePlay('nope')).toBe('off');

    expect(effectiveFaithMode('table-goal-fallback')).toBe('table-goal-fallback');
    expect(effectiveFaithMode(undefined)).toBe('own-goal-only');
    expect(effectiveFaithMode('nope')).toBe('own-goal-only');

    expect(effectiveTwoPlayerMode('twin-explorers-min')).toBe('twin-explorers-min');
    expect(effectiveTwoPlayerMode('twin-explorers-sum')).toBe('twin-explorers-sum');
    expect(effectiveTwoPlayerMode(undefined)).toBe('standard');
    expect(effectiveTwoPlayerMode('nope')).toBe('standard');
  });

  it('enforces coupled goal_swap and creativity_mode guards', () => {
    // Non-optional-swap void_rule forces blind-top regardless of requested goal_swap
    expect(effectiveGoalSwap('auto-replace', 'crossroads3')).toBe('blind-top');
    expect(effectiveGoalSwap('auto-replace', 'draw2-pick1')).toBe('blind-top');
    expect(effectiveGoalSwap('optional-swap', 'crossroads3')).toBe('crossroads3');
    expect(effectiveGoalSwap('optional-swap', 'draw2-pick1')).toBe('draw2-pick1');
    expect(effectiveGoalSwap('optional-swap', undefined)).toBe('blind-top');
    expect(effectiveGoalSwap('optional-swap', 'not-a-mode')).toBe('blind-top');

    // Creativity board-or-market is only active under an Open Market
    expect(effectiveCreativityMode('blind-deck', 'board-or-market')).toBe('board-only');
    expect(effectiveCreativityMode('open-2', 'board-or-market')).toBe('board-or-market');
    expect(effectiveCreativityMode('open-3', 'board-or-market')).toBe('board-or-market');
    expect(effectiveCreativityMode('open-3', 'board-only')).toBe('board-only');
    expect(effectiveCreativityMode('open-3', undefined)).toBe('board-only');
  });

  it('canonicalizes coupled axes (OpenMarket x Crossroads3, Luck=Sanctuary, SanctuarySlot=none) cleanly', () => {
    // Open market + crossroads3 coerces goal_swap -> draw2-pick1
    const marketCrossroads = canonicalizeAxesForPriorityQueue({
      ...BASE_AXES,
      market_mode: 'open-3',
      goal_swap: 'crossroads3',
      creativity_mode: 'board-or-market',
    });
    expect(marketCrossroads.market_mode).toBe('open-3');
    expect(marketCrossroads.goal_swap).toBe('draw2-pick1');
    expect(marketCrossroads.creativity_mode).toBe('board-or-market');

    // Blind deck preserves crossroads3 and forces creativity_mode -> board-only
    const blindCrossroads = canonicalizeAxesForPriorityQueue({
      ...BASE_AXES,
      market_mode: 'blind-deck',
      goal_swap: 'crossroads3',
      creativity_mode: 'board-or-market',
    });
    expect(blindCrossroads.goal_swap).toBe('crossroads3');
    expect(blindCrossroads.creativity_mode).toBe('board-only');

    // sanctuary_slot = 'luck' forces luck = 'sanctuary'
    const luckSlot = canonicalizeAxesForPriorityQueue({
      ...BASE_AXES,
      sanctuary_slot: 'luck',
      sanctuary_mode: 'self-and-perim',
      luck: 'draw3-keep3',
    });
    expect(luckSlot.luck).toBe('sanctuary');
    expect(luckSlot.sanctuary_mode).toBe('self-and-perim');
    expect(luckSlot.know_how_override).toBe('remove-only');

    // Non-luck sanctuary_slot with stale luck='sanctuary' coerces luck -> 'draw3-keep3' (Rust apply.rs canonical fallback)
    const nonLuckStaleSanctuary = canonicalizeAxesForPriorityQueue({
      ...BASE_AXES,
      sanctuary_slot: 'none',
      sanctuary_mode: 'perim-inhab',
      luck: 'sanctuary',
    });
    expect(nonLuckStaleSanctuary.luck).toBe('draw3-keep3');
    expect(nonLuckStaleSanctuary.sanctuary_mode).toBe('none');

    // Active sanctuary_slot with stale sanctuary_mode='none' coerces sanctuary_mode -> 'perim-only'
    const activeSlotNoneMode = canonicalizeAxesForPriorityQueue({
      ...BASE_AXES,
      sanctuary_slot: 'deviance',
      sanctuary_mode: 'none',
      luck: 'sanctuary',
    });
    expect(activeSlotNoneMode.luck).toBe('draw3-keep3');
    expect(activeSlotNoneMode.sanctuary_mode).toBe('perim-only');

    // Semantic cell key always has 26 pipe-separated segments
    const key = semanticPriorityCellKey(marketCrossroads, 4, 18);
    expect(key.split('|')).toHaveLength(26);
    expect(key.endsWith('|4|18')).toBe(true);
  });
});
