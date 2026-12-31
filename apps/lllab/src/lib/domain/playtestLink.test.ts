import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  CANONICAL_RULESET_SPEC,
  COMPACT_AXIS_SHORT_KEYS,
  decodeCompactRulesetParams,
  decodeRulesetUrlDiff,
  resolveCoupledDefenseAxes,
} from '@lablife/contract';
import { describe, expect, it } from 'vitest';
import {
  buildPlaytestHref,
  buildSoloPlaytestHref,
  resolveSoloPlaytestTarget,
  SOLO_PRESETS_BY_CONFIG_ID,
} from './playtestLink';
import type { ConfigAxes } from './schemas';

const BASE_AXES: ConfigAxes = {
  board: 'open',
  hazard_move: 'stop',
  fresh_hex: 'once-per-turn',
  goal_swap: 'draw2-pick1',
  sanctuary_slot: 'know-how',
  sanctuary_mode: 'self-or-perim',
  luck: 'draw2-keep3',
  philosophy_mode: 'discard-blind-top',
  command: 'hijack3',
  stealth_mode: 'white-only',
  charm_mode: 'flip-only',
  chapters_mode: 'off',
  side_hustle_mode: 'off',
  greed_reinvention: 'off',
  rules_weight: 5,
};

function decodeHref(href: string) {
  const url = new URL(href);
  const axisParams: Record<string, string | undefined> = {};
  for (const shortKey of COMPACT_AXIS_SHORT_KEYS) {
    const val = url.searchParams.get(shortKey);
    if (val !== null) axisParams[shortKey] = val;
  }
  const compact = decodeCompactRulesetParams(url.searchParams, 'kit1');
  const diff = decodeRulesetUrlDiff({ axisParams }, CANONICAL_RULESET_SPEC);
  return {
    url,
    compact,
    spec: diff.spec,
    invalidTokens: diff.invalidTokens,
  };
}

describe('buildPlaytestHref round-trip with @lablife/contract compact codec', () => {
  it('emits compact 2-char query params with zero legacy rules/rx param and zero invalidTokens across all axes', () => {
    const cases: readonly { readonly name: string; readonly patch: Partial<ConfigAxes> }[] = [
      { name: 'base Open + Know-How Sanctuary', patch: {} },
      {
        name: 'PM18 + Luck=Sanctuary + Chapters + Stealth + Charm',
        patch: {
          board: 'pm18',
          hazard_move: 'ricochet',
          fresh_hex: 'off',
          goal_swap: 'draw1-pick-hand',
          sanctuary_slot: 'luck',
          sanctuary_mode: 'self-and-card',
          luck: 'sanctuary',
          philosophy_mode: 'keep-goal-hand',
          command: 'canon3',
          stealth_mode: 'local-teleport',
          charm_mode: 'peek-and-swap',
          chapters_mode: 'three-act-33-66',
          side_hustle_mode: 'luck-only',
          greed_reinvention: 'on',
        },
      },
      {
        name: 'PM18 + Philosophy Sanctuary + Replace Hand',
        patch: {
          board: 'pm18',
          goal_swap: 'blind-top',
          sanctuary_slot: 'philosophy',
          sanctuary_mode: 'card-only',
          luck: 'replace-hand',
          philosophy_mode: 'sanctuary',
          command: 'canon5',
          stealth_mode: 'white-or-same-card',
          charm_mode: 'flip-and-peek',
          chapters_mode: 'midlife-50',
          side_hustle_mode: 'greed-only',
        },
      },
      {
        name: 'No Sanctuary + Draw3Keep3 + Know-How side hustle',
        patch: {
          sanctuary_slot: 'none',
          sanctuary_mode: 'none',
          luck: 'draw3-keep3',
          philosophy_mode: 'discard-draw2-pick1',
          stealth_mode: 'same-card-only',
          chapters_mode: 'late-twist-66',
          side_hustle_mode: 'know-how-only',
        },
      },
    ];

    for (const c of cases) {
      const axes: ConfigAxes = { ...BASE_AXES, ...c.patch };
      const href = buildPlaytestHref(axes, [28, 22, 19, 17, 17], 'http://localhost:4173');
      const { url, spec, invalidTokens } = decodeHref(href);
      expect(invalidTokens, `case "${c.name}" emitted invalid tokens`).toEqual([]);
      expect(url.searchParams.get('rules')).toBeNull();
      expect(url.searchParams.get('rx')).toBeNull();

      // Verify zero duplicate keys in query params
      const keys = Array.from(url.searchParams.keys());
      expect(new Set(keys).size, `case "${c.name}" emitted duplicate keys`).toBe(keys.length);

      // Verify exact algebraic DefenseSlot discriminant matches sanctuary_slot
      expect(spec.defense.slot).toBe(axes.sanctuary_slot);
    }
  });

  it('uses 3P target and omits players override for standard v13 playtest links', () => {
    const stdHref = buildPlaytestHref(BASE_AXES, [28, 22, 19, 17, 17], 'http://localhost:4173');
    const std = decodeHref(stdHref);
    expect(std.url.searchParams.get('players')).toBeNull();
    expect(std.url.searchParams.get('target')).toBe('22');
    expect(std.compact.target).toBe(22);
    expect(std.spec.board).toBe('open');
    expect(std.spec.defense.slot).toBe('know-how');
    if (std.spec.defense.slot === 'know-how') {
      expect(std.spec.defense.sanctuary).toBe('self-or-perim');
      expect(std.spec.defense.luck).toBe('draw2-keep3');
      expect(std.spec.defense.philosophy).toBe('discard-blind-top');
    }
  });

  it('agrees 100% with @lablife/contract coupled defense resolution on conflicting slot inputs', () => {
    const cases: readonly {
      readonly slot: ConfigAxes['sanctuary_slot'];
      readonly expectedLuck?: string;
      readonly expectedPhilosophy?: string;
    }[] = [
      { slot: 'none', expectedLuck: 'draw3-keep3', expectedPhilosophy: 'discard-blind-top' },
      { slot: 'know-how', expectedLuck: 'draw3-keep3', expectedPhilosophy: 'discard-blind-top' },
      { slot: 'luck', expectedPhilosophy: 'discard-blind-top' },
      { slot: 'philosophy', expectedLuck: 'draw3-keep3' },
    ];

    for (const c of cases) {
      const stale: ConfigAxes = {
        ...BASE_AXES,
        sanctuary_slot: c.slot,
        sanctuary_mode: 'none',
        luck: 'sanctuary',
        philosophy_mode: 'sanctuary',
      };
      const coupled = resolveCoupledDefenseAxes(stale);
      const href = buildPlaytestHref(stale, [24, 20, 18, 16], 'http://localhost:4173');
      const decoded = decodeHref(href);

      expect(decoded.invalidTokens).toEqual([]);
      expect(decoded.spec.defense.slot).toBe(c.slot);
      if (c.slot === 'none') {
        expect(coupled.sanctuary_mode).toBe('none');
      } else {
        expect(coupled.sanctuary_mode).toBe('self-or-perim');
        if (decoded.spec.defense.slot !== 'none') {
          expect(decoded.spec.defense.sanctuary).toBe('self-or-perim');
        }
      }
      if (c.expectedLuck !== undefined) {
        expect(coupled.luck).toBe(c.expectedLuck);
        if (decoded.spec.defense.slot !== 'luck') {
          expect(decoded.spec.defense.luck).toBe(c.expectedLuck);
        }
      }
      if (c.expectedPhilosophy !== undefined) {
        expect(coupled.philosophy_mode).toBe(c.expectedPhilosophy);
        if (decoded.spec.defense.slot !== 'philosophy') {
          expect(decoded.spec.defense.philosophy).toBe(c.expectedPhilosophy);
        }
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
