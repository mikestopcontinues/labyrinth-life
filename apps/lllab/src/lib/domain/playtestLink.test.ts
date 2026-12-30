import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  COMPACT_AXIS_SHORT_KEYS,
  decodeCompactRulesetParams,
  decodeRulesetUrlDiff,
  resolveCoupledRulesetAxes,
} from '@lablife/contract';
import { describe, expect, it } from 'vitest';
import {
  CANONICAL_ONLINE_RULESET,
  createRuleset,
} from '../../../../../packages/engine/src/ruleset';
import {
  buildPlaytestHref,
  buildSoloPlaytestHref,
  resolveSoloPlaytestTarget,
  SOLO_PRESETS_BY_CONFIG_ID,
} from './playtestLink';
import type { ConfigAxes } from './schemas';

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

  it('agrees 100% with @lablife/contract coupled axis resolution when sanctuary_slot !== luck and luck === sanctuary', () => {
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
      const coupled = resolveCoupledRulesetAxes(stale);
      const href = buildPlaytestHref(stale, [24, 20, 18, 16], 'http://localhost:4173');
      const decoded = decodeHref(href);

      expect(decoded.invalidTokens).toEqual([]);
      expect(coupled.luck).toBe('draw3-keep3');
      expect(decoded.ruleset.luckMode).toBe('draw3-keep3');
      expect(coupled.goal_swap).toBe('draw2-pick1');
      expect(decoded.ruleset.goalSwapMode).toBe('draw2-pick1');
      expect(coupled.creativity_mode).toBe('board-or-market');
      expect(decoded.ruleset.creativityMode).toBe('board-or-market');
      if (slot === 'none') {
        expect(coupled.sanctuary_mode).toBe('none');
      } else {
        expect(coupled.sanctuary_mode).toBe('perim-only');
        expect(decoded.ruleset.sanctuaryMode).toBe('perimeter-only');
      }
    }
  });
});

describe('resolveSoloPlaytestTarget and buildSoloPlaytestHref', () => {
  it('pins all 8 (presetId, variant, configId) pairs against Rust and engine sources', () => {
    const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../../../..');
    const rustPresetsSrc = readFileSync(
      path.join(repoRoot, 'crates/lablife-wasm/src/solo/presets.rs'),
      'utf8',
    );
    const rustPresetIds = new Set(
      [...rustPresetsSrc.matchAll(/pub const SOLO_PRESET_[A-Z0-9_]+: &str = "([^"]+)";/g)].map(
        (m) => m[1]!,
      ),
    );
    expect(rustPresetIds.size).toBe(8);

    const rustWireTestsSrc = readFileSync(
      path.join(repoRoot, 'crates/lablife-wasm/tests/wire_tests.rs'),
      'utf8',
    );
    const wave1Pairs = [
      ...rustWireTestsSrc.matchAll(
        /\("(shadow-hunt-clean|patron-tour-dual-lens|usurpers-wake-clean|the-other-you-cross-twin)",\s*"([^"]+)"\)/g,
      ),
    ];
    expect(wave1Pairs).toHaveLength(4);
    for (const [, presetId, configId] of wave1Pairs) {
      expect(SOLO_PRESETS_BY_CONFIG_ID[configId!]).toEqual({ presetId, variant: 'wave1' });
    }

    const engineSoloSrc = readFileSync(path.join(repoRoot, 'packages/engine/src/solo.ts'), 'utf8');
    const engineEntries = [
      ...engineSoloSrc.matchAll(
        /id:\s*'([^']+)',\s*archetype:\s*'[^']+',\s*variant:\s*'(v7|wave1)',\s*configId:\s*'([^']+)'/g,
      ),
    ];
    expect(engineEntries).toHaveLength(8);
    const expectedFromEngine = Object.fromEntries(
      engineEntries.map(([, presetId, variant, configId]) => [configId!, { presetId, variant }]),
    );
    expect(SOLO_PRESETS_BY_CONFIG_ID).toEqual(expectedFromEngine);
    for (const ref of Object.values(SOLO_PRESETS_BY_CONFIG_ID)) {
      expect(rustPresetIds.has(ref.presetId)).toBe(true);
    }
  });

  it('resolves all 8 exact configIds before any dataset fallback (including v7 anchors inside bayes)', () => {
    expect(
      resolveSoloPlaytestTarget('shadow-hunt', {
        configId: 'shadow-hunt-f5af78d6e2ae5c7b',
        dataset: 'bayes',
        origin: 'http://localhost:4173',
      }),
    ).toEqual({
      href: 'http://localhost:4173/play?mode=solo&solo=shadow-hunt',
      presetId: 'shadow-hunt',
      variant: 'v7',
      exactMatch: true,
    });
    expect(
      resolveSoloPlaytestTarget('usurpers-wake', {
        configId: 'usurpers-wake-c776b361aa183094',
        dataset: 'bayes',
        origin: 'http://localhost:4173',
      }),
    ).toEqual({
      href: 'http://localhost:4173/play?mode=solo&solo=usurpers-wake',
      presetId: 'usurpers-wake',
      variant: 'v7',
      exactMatch: true,
    });
    expect(
      resolveSoloPlaytestTarget('the-other-you', {
        configId: 'the-other-you-c288091ce52b1ad0',
        dataset: 'bayes',
        origin: 'http://localhost:4173',
      }),
    ).toEqual({
      href: 'http://localhost:4173/play?mode=solo&solo=the-other-you',
      presetId: 'the-other-you',
      variant: 'v7',
      exactMatch: true,
    });
    expect(
      resolveSoloPlaytestTarget('patron-tour', {
        configId: 'patron-tour-7d01d4510851ac77',
        dataset: 'bayes',
        origin: 'http://localhost:4173',
      }),
    ).toEqual({
      href: 'http://localhost:4173/play?mode=solo&solo=patron-tour',
      presetId: 'patron-tour',
      variant: 'v7',
      exactMatch: true,
    });

    expect(
      resolveSoloPlaytestTarget('shadow-hunt', {
        configId: 'shadow-hunt-f8cd55a158d18e8e',
        dataset: 'v7',
        origin: 'http://localhost:4173',
      }),
    ).toEqual({
      href: 'http://localhost:4173/play?mode=solo&solo=shadow-hunt-clean',
      presetId: 'shadow-hunt-clean',
      variant: 'wave1',
      exactMatch: true,
    });
    expect(
      buildSoloPlaytestHref('usurpers-wake', {
        configId: 'usurpers-wake-5f592673edd14b9a',
        origin: 'http://localhost:4173/',
      }),
    ).toBe('http://localhost:4173/play?mode=solo&solo=usurpers-wake-clean');
    expect(
      buildSoloPlaytestHref('TheOtherYou', {
        configId: 'the-other-you-e0eb804cc036cdf1',
        dataset: 'v7b-cosmo',
        origin: 'https://playtest.example',
      }),
    ).toBe('https://playtest.example/play?mode=solo&solo=the-other-you-cross-twin');
    expect(
      buildSoloPlaytestHref('patron-tour', {
        configId: 'patron-tour-9ac81a18ce80104a',
        origin: 'https://playtest.example/',
      }),
    ).toBe('https://playtest.example/play?mode=solo&solo=patron-tour-dual-lens');
  });

  it('marks non-preset cells as exactMatch=false fallbacks (wave1 on bayes, v7 otherwise)', () => {
    expect(
      resolveSoloPlaytestTarget('shadow-hunt', {
        configId: 'shadow-hunt-other',
        dataset: 'bayes-wave6',
        origin: 'http://localhost:4173',
      }),
    ).toEqual({
      href: 'http://localhost:4173/play?mode=solo&solo=shadow-hunt-clean',
      presetId: 'shadow-hunt-clean',
      variant: 'wave1',
      exactMatch: false,
    });
    expect(
      resolveSoloPlaytestTarget('usurpers-wake', {
        configId: 'usurpers-wake-c776b361aa183094',
        dataset: 'bayes-wave6',
        origin: 'http://localhost:4173',
      }),
    ).toEqual({
      href: 'http://localhost:4173/play?mode=solo&solo=usurpers-wake',
      presetId: 'usurpers-wake',
      variant: 'v7',
      exactMatch: true,
    });
    expect(
      resolveSoloPlaytestTarget('shadow-hunt', {
        configId: 'shadow-hunt-other',
        dataset: 'bayes',
        origin: 'http://localhost:4173',
      }),
    ).toEqual({
      href: 'http://localhost:4173/play?mode=solo&solo=shadow-hunt-clean',
      presetId: 'shadow-hunt-clean',
      variant: 'wave1',
      exactMatch: false,
    });
    expect(
      buildSoloPlaytestHref('UsurpersWake', {
        dataset: 'bayes',
        origin: 'http://localhost:4173',
      }),
    ).toBe('http://localhost:4173/play?mode=solo&solo=usurpers-wake-clean');
    expect(
      buildSoloPlaytestHref('the-other-you', {
        dataset: 'bayes',
        origin: 'http://localhost:4173',
      }),
    ).toBe('http://localhost:4173/play?mode=solo&solo=the-other-you-cross-twin');
    expect(
      buildSoloPlaytestHref('PatronTour', {
        dataset: 'bayes',
        origin: 'http://localhost:4173',
      }),
    ).toBe('http://localhost:4173/play?mode=solo&solo=patron-tour-dual-lens');

    expect(
      resolveSoloPlaytestTarget('shadow-hunt', {
        configId: 'shadow-hunt-other',
        dataset: 'v7',
        origin: 'http://localhost:4173',
      }),
    ).toEqual({
      href: 'http://localhost:4173/play?mode=solo&solo=shadow-hunt',
      presetId: 'shadow-hunt',
      variant: 'v7',
      exactMatch: false,
    });
    expect(buildSoloPlaytestHref('ShadowHunt', { origin: 'http://localhost:4173/' })).toBe(
      'http://localhost:4173/play?mode=solo&solo=shadow-hunt',
    );
    expect(buildSoloPlaytestHref('usurpers-wake', { origin: 'https://playtest.example' })).toBe(
      'https://playtest.example/play?mode=solo&solo=usurpers-wake',
    );
    expect(buildSoloPlaytestHref('TheOtherYou', { origin: 'http://localhost:4173' })).toBe(
      'http://localhost:4173/play?mode=solo&solo=the-other-you',
    );
    expect(buildSoloPlaytestHref('PatronTour', { origin: 'http://localhost:4173' })).toBe(
      'http://localhost:4173/play?mode=solo&solo=patron-tour',
    );
  });

  it('returns null for legacy/non-playable archetypes and prototype keys', () => {
    expect(
      buildSoloPlaytestHref('devils-arithmetic', { origin: 'http://localhost:4173' }),
    ).toBeNull();
    expect(
      buildSoloPlaytestHref('no-honor-among-thieves', { origin: 'http://localhost:4173' }),
    ).toBeNull();
    expect(buildSoloPlaytestHref('the-ferryman', { origin: 'http://localhost:4173' })).toBeNull();
    expect(buildSoloPlaytestHref('ouroboros-hex', { origin: 'http://localhost:4173' })).toBeNull();
    expect(
      buildSoloPlaytestHref('toString', { dataset: 'bayes', origin: 'http://localhost:4173' }),
    ).toBeNull();
    expect(
      resolveSoloPlaytestTarget('shadow-hunt', {
        configId: 'constructor',
        origin: 'http://localhost:4173',
      }),
    ).toEqual({
      href: 'http://localhost:4173/play?mode=solo&solo=shadow-hunt',
      presetId: 'shadow-hunt',
      variant: 'v7',
      exactMatch: false,
    });
    expect(buildSoloPlaytestHref('', { origin: 'http://localhost:4173' })).toBeNull();
  });
});
