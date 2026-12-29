import {
  COMPACT_AXIS_SHORT_KEYS,
  decodeCompactRulesetParams,
  decodeRulesetUrlDiff,
} from '@lablife/contract';
import { describe, expect, it } from 'vitest';
import {
  CANONICAL_ONLINE_RULESET,
  createRuleset,
} from '../../../../../packages/engine/src/ruleset';
import { buildPlaytestHref } from './playtestLink';
import type { ConfigAxes } from './schemas';
import { canonicalizeAxesForPriorityQueue } from './targetOverridesAxes';

const BASE_AXES: ConfigAxes = {
  board: 'open',
  turn_order: 'choice',
  hazards: 'physical-only',
  void_rule: 'optional-swap',
  hazard_move: 'stop',
  luck: 'draw2-keep3',
  sanctuary_slot: 'know-how',
  sanctuary_mode: 'self-or-perim',
  command: 'hijack3',
  rules_weight: 5,
  know_how_override: 'remove-only',
  deck_exhaustion: 'reshuffle',
  move_steps: '5',
  power_use: 'optional',
  fresh_hex: 'once-per-turn',
  goal_swap: 'draw2-pick1',
  market_mode: 'blind-deck',
  chapters_mode: 'off',
  side_hustle_mode: 'off',
  greed_reinvention: 'off',
  last_lap_finale: 'off',
  mid_stride_play: 'off',
  creativity_mode: 'board-only',
  faith_mode: 'own-goal-only',
  two_player_mode: 'standard',
};

function decodeHref(href: string) {
  const url = new URL(href);
  const axisParams: Record<string, string | undefined> = {};
  for (const shortKey of COMPACT_AXIS_SHORT_KEYS) {
    const val = url.searchParams.get(shortKey);
    if (val !== null) axisParams[shortKey] = val;
  }
  const compact = decodeCompactRulesetParams(url.searchParams, 'kit1');
  const diff = decodeRulesetUrlDiff(
    { axisParams, extraParam: url.searchParams.get('rx') ?? undefined },
    CANONICAL_ONLINE_RULESET,
  );
  const ruleset = createRuleset({
    ...CANONICAL_ONLINE_RULESET,
    ...diff.patch,
  });
  return {
    url,
    compact,
    ruleset,
    invalidTokens: diff.invalidTokens,
  };
}

describe('buildPlaytestHref round-trip with @lablife/contract compact codec', () => {
  it('emits compact 2-char query params with zero legacy rules param and zero invalidTokens across all axes', () => {
    const cases: readonly { readonly name: string; readonly patch: Partial<ConfigAxes> }[] = [
      { name: 'base Open + Know-How Sanctuary', patch: {} },
      {
        name: 'PM9 + Luck=Sanctuary + OpenMarket-3 + Wave-B',
        patch: {
          board: 'pm9',
          turn_order: 'move-first',
          hazards: 'all-three',
          void_rule: 'auto-replace',
          hazard_move: 'ricochet',
          luck: 'sanctuary',
          sanctuary_slot: 'luck',
          sanctuary_mode: 'self-and-perim',
          know_how_override: 'remove-only',
          command: 'canon3',
          deck_exhaustion: 'no-reshuffle-sd',
          power_use: 'mandatory',
          fresh_hex: 'exclude-turn-start',
          goal_swap: 'blind-top',
          market_mode: 'open-3',
          chapters_mode: 'three-act-33-66',
          side_hustle_mode: 'luck-only',
          greed_reinvention: 'on',
          last_lap_finale: 'on',
          mid_stride_play: 'on',
          creativity_mode: 'board-or-market',
          faith_mode: 'table-goal-fallback',
          two_player_mode: 'twin-explorers-sum',
        },
      },
      {
        name: 'PM18 + Deviance Sanctuary + Replace Hand + Positional Command',
        patch: {
          board: 'pm18',
          turn_order: 'play-then-move',
          hazards: 'canonical',
          hazard_move: 'ricochet-walls-stop-void',
          luck: 'replace-hand',
          sanctuary_slot: 'deviance',
          sanctuary_mode: 'perim-inhab',
          know_how_override: 'remove-and-draw',
          command: 'pos5',
          market_mode: 'open-2',
          chapters_mode: 'midlife-50',
          side_hustle_mode: 'greed-only',
        },
      },
      {
        name: 'No Sanctuary + Mismatch-Only + Top-Deck Power',
        patch: {
          hazards: 'mismatch-only',
          luck: 'top-deck-power',
          sanctuary_slot: 'none',
          sanctuary_mode: 'none',
          command: 'pos3',
          goal_swap: 'crossroads3',
          side_hustle_mode: 'know-how-only',
        },
      },
    ];

    for (const c of cases) {
      const axes: ConfigAxes = { ...BASE_AXES, ...c.patch };
      const href = buildPlaytestHref(axes, [28, 22, 19, 17, 17], 'http://localhost:4173');
      const { url, ruleset, invalidTokens } = decodeHref(href);
      expect(invalidTokens, `case "${c.name}" emitted invalid tokens`).toEqual([]);
      expect(url.searchParams.get('rules')).toBeNull();
      expect(url.searchParams.get('rx')).toBeNull();

      // Verify zero duplicate keys in query params
      const keys = Array.from(url.searchParams.keys());
      expect(new Set(keys).size, `case "${c.name}" emitted duplicate keys`).toBe(keys.length);

      // Verify single-Sanctuary invariant (never accidental double-Sanctuary)
      const sanctuaryCount =
        Number(ruleset.devianceMode === 'sanctuary') +
        Number(ruleset.knowHowMode === 'sanctuary') +
        Number(ruleset.luckMode === 'sanctuary');
      expect(sanctuaryCount).toBe(axes.sanctuary_slot === 'none' ? 0 : 1);
    }
  });

  it('sets players=2 and uses 2P target for Twin Explorers, and 3P target otherwise', () => {
    const stdHref = buildPlaytestHref(BASE_AXES, [28, 22, 19, 17, 17], 'http://localhost:4173');
    const std = decodeHref(stdHref);
    expect(std.url.searchParams.get('players')).toBeNull();
    expect(std.url.searchParams.get('target')).toBe('22');
    expect(std.compact.target).toBe(22);
    expect(std.ruleset.boardRadiusLimit).toBeNull();
    expect(std.ruleset.devianceMode).toBe('swap-cards');
    expect(std.ruleset.knowHowMode).toBe('sanctuary');

    const twinHref = buildPlaytestHref(
      { ...BASE_AXES, two_player_mode: 'twin-explorers-sum', market_mode: 'open-2' },
      [28, 22, 19, 17, 17],
      'http://localhost:4173',
    );
    const twin = decodeHref(twinHref);
    expect(twin.invalidTokens).toEqual([]);
    expect(twin.url.searchParams.get('players')).toBe('2');
    expect(twin.url.searchParams.get('target')).toBe('28');
    expect(twin.url.searchParams.get('mk')).toBe('open-2');
    expect(twin.url.searchParams.get('tp')).toBe('twin-explorers-sum');
    expect(twin.ruleset.twoPlayerMode).toBe('twin-explorers-sum');
    expect(twin.ruleset.marketMode).toBe('open2');
  });

  it('preserves deck exhaustion modes and guards goal_swap under auto-replace and OpenMarket', () => {
    const sdHref = buildPlaytestHref(
      { ...BASE_AXES, deck_exhaustion: 'sudden-death-only' },
      null,
      'http://localhost:4173',
    );
    expect(decodeHref(sdHref).ruleset.deckExhaustionMode).toBe('sudden-death-only');

    const noReshuffleDrawHref = buildPlaytestHref(
      { ...BASE_AXES, deck_exhaustion: 'no-reshuffle-draw' },
      null,
      'http://localhost:4173',
    );
    expect(decodeHref(noReshuffleDrawHref).ruleset.deckExhaustionMode).toBe('no-reshuffle-draw');

    const autoVoidHref = buildPlaytestHref(
      { ...BASE_AXES, void_rule: 'auto-replace', goal_swap: 'crossroads3' },
      null,
      'http://localhost:4173',
    );
    expect(decodeHref(autoVoidHref).ruleset.goalSwapMode).toBe('blind-top');

    const marketCrossroadsHref = buildPlaytestHref(
      { ...BASE_AXES, market_mode: 'open-2', goal_swap: 'crossroads3' },
      null,
      'http://localhost:4173',
    );
    const decoded = decodeHref(marketCrossroadsHref);
    expect(decoded.invalidTokens).toEqual([]);
    expect(decoded.ruleset.marketMode).toBe('open2');
    expect(decoded.ruleset.goalSwapMode).toBe('draw2-pick1');

    // Never emit dual Sanctuary when sanctuary_slot != 'luck' while axes.luck === 'sanctuary'
    const coercedHref = buildPlaytestHref(
      { ...BASE_AXES, sanctuary_slot: 'deviance', luck: 'sanctuary' },
      null,
      'http://localhost:4173',
    );
    const coerced = decodeHref(coercedHref);
    expect(coerced.ruleset.devianceMode).toBe('sanctuary');
    expect(coerced.ruleset.luckMode).toBe('draw3-keep3');
  });

  it('agrees 100% with targetOverridesAxes when sanctuary_slot !== luck and luck === sanctuary', () => {
    for (const slot of ['none', 'deviance', 'know-how'] as const) {
      const stale: ConfigAxes = {
        ...BASE_AXES,
        sanctuary_slot: slot,
        sanctuary_mode: 'none',
        luck: 'sanctuary',
        market_mode: 'open-3',
        goal_swap: 'crossroads3',
        creativity_mode: 'board-or-market',
      };
      const canon = canonicalizeAxesForPriorityQueue(stale);
      const href = buildPlaytestHref(stale, null, 'http://localhost:4173');
      const decoded = decodeHref(href);

      expect(decoded.invalidTokens).toEqual([]);
      expect(canon.luck).toBe('draw3-keep3');
      expect(decoded.ruleset.luckMode).toBe('draw3-keep3');
      expect(canon.goal_swap).toBe('draw2-pick1');
      expect(decoded.ruleset.goalSwapMode).toBe('draw2-pick1');
      expect(canon.creativity_mode).toBe('board-or-market');
      expect(decoded.ruleset.creativityMode).toBe('board-or-market');
      if (slot === 'none') {
        expect(canon.sanctuary_mode).toBe('none');
      } else {
        expect(canon.sanctuary_mode).toBe('perim-only');
        expect(decoded.ruleset.sanctuaryMode).toBe('perimeter-only');
      }
    }
  });
});
