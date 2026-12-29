import { describe, expect, test } from 'vitest';
import {
  AXIS_BY_ID,
  AXIS_BY_SWEEP_KEY,
  AXIS_CATALOG,
  AXIS_OPTION_VALUES,
  AXIS_OPTION_WIRE_PATCHES,
  CANONICAL_CORRIDOR_COLOR,
  CANONICAL_POWER_META,
  CANONICAL_RULESET_DEFAULTS,
  CANONICAL_SEAT_COLORS,
  CARD_DEFAULT_INNER_RADIUS,
  CARD_DEFAULT_OUTER_RADIUS,
  CARD_INNER_R,
  CARD_OUTER_R,
  COMPACT_AXIS_SHORT_KEYS,
  corridorsForKey,
  decodeCompactRulesetParams,
  decodeRulesetUrlDiff,
  EIGHT_SHOWCASE_PAIRS,
  encodeCompactRulesetParams,
  encodeRulesetUrlDiff,
  extractRulesetAxisValues,
  getAxisOption,
  getPowerThemeMeta,
  getStaticCardCorridorPaths,
  HUE_PAIRED_ORDER,
  normalizeAxisOption,
  OPTIONAL_SWEEP_AXIS_KEYS,
  PRINT_CARD_LAYOUT,
  resolveAxisOptionOrDefault,
  resolveAxisSpec,
  RULESET_ENUM_VALUES,
  RULESET_FIELD_CATALOG,
  RULESET_NUMERIC_BOUNDS,
  RULESET_SCHEMA_VERSION,
  STANDARD_CARD_LAYOUT,
  SWEEP_AXIS_OPTION_VALUES,
  type RulesetTunableDefaults,
} from './index';

describe('@lablife/contract generated single-source-of-truth', () => {
  test('exposes exact canonical Card_N print and interactive geometry without runtime math', () => {
    expect(RULESET_SCHEMA_VERSION).toBe(3);
    expect(CARD_OUTER_R).toBe(100);
    expect(CARD_INNER_R / CARD_OUTER_R).toBeCloseTo(
      CARD_DEFAULT_INNER_RADIUS / CARD_DEFAULT_OUTER_RADIUS,
      10,
    );
    expect(STANDARD_CARD_LAYOUT.cornerVertices).toHaveLength(6);
    expect(STANDARD_CARD_LAYOUT.powerShoulderGussetPaths).toHaveLength(4);
    expect(STANDARD_CARD_LAYOUT.powerShoulderInsideGussetPaths).toHaveLength(2);
    expect(PRINT_CARD_LAYOUT.outerRadius).toBe(CARD_DEFAULT_OUTER_RADIUS);
    expect(PRINT_CARD_LAYOUT.innerRadius).toBe(CARD_DEFAULT_INNER_RADIUS);

    const paths = getStaticCardCorridorPaths(['wall', 'fork', 'loop', 'west', 'east', 'fork']);
    expect(paths).toHaveLength(12); // 0 + 3 + 2 + 2 + 2 + 3
  });

  test('exposes all 16 canonical powers with corrected OKLCH hues, icons, and unified corridor gray', () => {
    expect(HUE_PAIRED_ORDER).toHaveLength(16);
    expect(EIGHT_SHOWCASE_PAIRS).toHaveLength(8);
    expect(CANONICAL_SEAT_COLORS).toHaveLength(6);
    expect(CANONICAL_CORRIDOR_COLOR).toBe('oklch(66% 0.005 180)');

    expect(CANONICAL_POWER_META['wit']?.hueDeg).toBe(97.2);
    expect(CANONICAL_POWER_META['gusto']?.hueDeg).toBe(203.1);
    expect(CANONICAL_POWER_META['know-how']?.hueDeg).toBe(203.1);

    for (const id of HUE_PAIRED_ORDER) {
      const meta = getPowerThemeMeta(id);
      expect(meta).toBeDefined();
      expect(meta).toBe(CANONICAL_POWER_META[id]);
      expect(meta?.hex).toMatch(/^#[0-9a-f]{6}$/i);
      expect(meta?.iconPath.length).toBeGreaterThan(20);
    }

    // Case-insensitive and prototype-safe lookups
    expect(getPowerThemeMeta('WIT')?.hueDeg).toBe(97.2);
    expect(getPowerThemeMeta('toString')).toBeUndefined();
    expect(getPowerThemeMeta('constructor')).toBeUndefined();
    expect(getPowerThemeMeta('__proto__')).toBeUndefined();
    expect(CANONICAL_POWER_META['toString']).toBeUndefined();
    expect(CANONICAL_POWER_META['constructor']).toBeUndefined();

    expect(corridorsForKey('sample-card')).toHaveLength(6);
  });

  test('encodes and decodes compact preset+diff ruleset URL params safely', () => {
    expect(AXIS_CATALOG.groups).toHaveLength(5);
    expect(AXIS_CATALOG.axes.length).toBeGreaterThanOrEqual(19);
    expect(AXIS_BY_ID['chapters']?.shortKey).toBe('ch');

    // Default kit ('kit1') elides overrides that match global catalog defaults
    const defaultKitEncoded = encodeCompactRulesetParams({
      kit: 'kit1',
      overrides: {
        board: 'open', // matches kit1 / global default -> omitted
        chapters: 'midlife-50',
        'side-hustle': 'luck-only',
      },
    });
    expect(defaultKitEncoded.get('kit')).toBe('kit1');
    expect(defaultKitEncoded.get('bd')).toBeNull();
    expect(defaultKitEncoded.get('ch')).toBe('midlife-50');
    expect(defaultKitEncoded.get('sh')).toBe('luck-only');

    expect(decodeCompactRulesetParams(defaultKitEncoded)).toEqual({
      kit: 'kit1',
      overrides: {
        chapters: 'midlife-50',
        'side-hustle': 'luck-only',
      },
    });

    // Non-default kit ('pm9') preserves overrides that happen to equal a global catalog default
    const pm9Encoded = encodeCompactRulesetParams({
      kit: 'pm9',
      overrides: {
        board: 'open', // must NOT be dropped even though 'open' is global default!
        chapters: 'midlife-50',
        'side-hustle': 'luck-only',
      },
    });
    expect(pm9Encoded.get('kit')).toBe('pm9');
    expect(pm9Encoded.get('bd')).toBe('open');
    expect(pm9Encoded.get('ch')).toBe('midlife-50');
    expect(pm9Encoded.get('sh')).toBe('luck-only');

    expect(decodeCompactRulesetParams(pm9Encoded)).toEqual({
      kit: 'pm9',
      overrides: {
        board: 'open',
        chapters: 'midlife-50',
        'side-hustle': 'luck-only',
      },
    });

    // Explicit baselineDefaults elides only overrides matching the kit's own baseline
    const withBaseline = encodeCompactRulesetParams(
      {
        kit: 'pm9',
        overrides: {
          board: 'pm9',
          chapters: 'off',
          'side-hustle': 'luck-only',
        },
      },
      {
        baselineDefaults: {
          board: 'pm9',
          chapters: 'midlife-50',
        },
      },
    );
    expect(withBaseline.get('bd')).toBeNull();
    expect(withBaseline.get('ch')).toBe('off');
    expect(withBaseline.get('sh')).toBe('luck-only');

    // Invalid override values are skipped during encode and rejected cleanly during decode
    const withInvalid = encodeCompactRulesetParams({
      kit: 'pm9',
      overrides: {
        board: 'not-a-valid-board',
      },
    });
    expect(withInvalid.get('bd')).toBeNull();

    const dirty = new URLSearchParams(
      'kit=bad%20kit!&ch=bogus&unknown=1&last-lap=earliest-tie&hz=phys0&mk=open2&cm=hijack-3&to=play-first',
    );
    const clean = decodeCompactRulesetParams(dirty, 'kit1');
    expect(clean).toEqual({
      kit: 'kit1',
      overrides: {
        'last-lap': 'on',
        hazards: 'physical-only',
        market: 'open-2',
        command: 'hijack3',
        'turn-order': 'play-then-move',
      },
    });
  });

  test('exposes canonical alias normalization, 50-field ruleset catalog, and accurate PositionalOnly copy', () => {
    expect(AXIS_CATALOG.axes).toHaveLength(23);
    expect(OPTIONAL_SWEEP_AXIS_KEYS).toHaveLength(12);
    expect(resolveAxisSpec('market_mode')?.id).toBe('market');
    expect(resolveAxisSpec('mk')?.sweepKey).toBe('market_mode');
    expect(resolveAxisSpec('nonexistent')).toBeUndefined();

    expect(normalizeAxisOption('hazards', 'phys0')).toBe('physical-only');
    expect(normalizeAxisOption('market_mode', 'open2')).toBe('open-2');
    expect(normalizeAxisOption('last_lap_finale', 'earliest-tie')).toBe('on');
    expect(normalizeAxisOption('unknown-axis', 'x')).toBeUndefined();
    expect(normalizeAxisOption('board', 'bogus')).toBeUndefined();

    const pos3 = getAxisOption('command', 'positional-3');
    expect(pos3?.value).toBe('pos3');
    expect(pos3?.description.toLowerCase()).not.toContain('zero score');
    expect(pos3?.description.toLowerCase()).toContain('scores');
    expect(getAxisOption('unknown-axis', 'pos3')).toBeUndefined();
    expect(getAxisOption('command', 'bogus')).toBeUndefined();

    expect(resolveAxisOptionOrDefault('market_mode', undefined)).toBe('blind-deck');
    expect(resolveAxisOptionOrDefault('market_mode', 'open3')).toBe('open-3');
    expect(resolveAxisOptionOrDefault('market_mode', 'bogus')).toBe('blind-deck');

    expect(AXIS_OPTION_VALUES.command).toEqual(['canon5', 'pos5', 'canon3', 'pos3', 'hijack3']);
    expect(SWEEP_AXIS_OPTION_VALUES.sanctuary_mode).not.toContain('none');
    expect(AXIS_OPTION_VALUES.sanctuary_mode).toContain('none');
    expect(AXIS_BY_SWEEP_KEY.hazards.sweepKey).toBe('hazards');
    expect(AXIS_OPTION_WIRE_PATCHES.command['hijack3']).toEqual({
      commandMode: 'hijack-score',
      commandSteps: 3,
    });

    expect(RULESET_FIELD_CATALOG.fields).toHaveLength(50);
    expect(Object.keys(CANONICAL_RULESET_DEFAULTS)).toHaveLength(50);
    expect(RULESET_ENUM_VALUES.commandMode).toEqual([
      'canonical',
      'positional-only',
      'hijack-score',
    ]);
    expect(RULESET_NUMERIC_BOUNDS.commandSteps).toEqual({ min: 1, max: 12 });
    expect(CANONICAL_RULESET_DEFAULTS.commandSteps).toBe(5);

    // Prototype-key safety: never leak Object.prototype properties as axis specs or option values
    expect(resolveAxisSpec('toString')).toBeUndefined();
    expect(resolveAxisSpec('constructor')).toBeUndefined();
    expect(normalizeAxisOption('board', 'constructor')).toBeUndefined();
    expect(getAxisOption('board', 'valueOf')).toBeUndefined();
    expect(resolveAxisOptionOrDefault('board', 'toString')).toBe('open');
    expect(decodeCompactRulesetParams(new URLSearchParams('bd=constructor&toString=open'))).toEqual(
      {
        kit: 'kit1',
        overrides: {},
      },
    );
  });

  test('round-trips EVERY one of the 23 active axes plus target and residual wire overrides losslessly', () => {
    expect(COMPACT_AXIS_SHORT_KEYS).toHaveLength(AXIS_CATALOG.axes.length);
    expect(new Set(COMPACT_AXIS_SHORT_KEYS)).toEqual(
      new Set(AXIS_CATALOG.axes.map((axis) => axis.shortKey)),
    );

    // 1. Every single axis option + target round-trips through encodeCompactRulesetParams / decodeCompactRulesetParams
    for (const axis of AXIS_CATALOG.axes) {
      for (const opt of axis.options) {
        const params = encodeCompactRulesetParams(
          {
            kit: 'pm9',
            overrides: { [axis.id]: opt.value },
            target: 24,
          },
          { defaultKit: 'kit1' },
        );
        expect(params.get(axis.shortKey)).toBe(opt.value);
        expect(params.get('target')).toBe('24');

        const decoded = decodeCompactRulesetParams(params, 'kit1');
        expect(decoded.kit).toBe('pm9');
        expect(decoded.overrides[axis.id]).toBe(opt.value);
        expect(decoded.target).toBe(24);
      }
    }

    // omitDefaultKit omits `kit` when matching defaultKit, and target rejects invalid numbers
    const omitted = encodeCompactRulesetParams(
      { kit: 'kit1', overrides: { chapters: 'midlife-50' }, target: 19 },
      { omitDefaultKit: true },
    );
    expect(omitted.get('kit')).toBeNull();
    expect(omitted.get('ch')).toBe('midlife-50');
    expect(omitted.get('target')).toBe('19');
    expect(decodeCompactRulesetParams(new URLSearchParams('ch=midlife-50&target=999'))).toEqual({
      kit: 'kit1',
      overrides: { chapters: 'midlife-50' },
    });

    // 2. Full 23-axis + residual wire-field round-trip via encodeRulesetUrlDiff / decodeRulesetUrlDiff
    const kit1Base: RulesetTunableDefaults = {
      ...CANONICAL_RULESET_DEFAULTS,
      matchPoints: 3,
      mismatchPoints: 0,
      deadEndPenalty: -1,
      voidPoints: -1,
      commandSteps: 5,
      turnOrderMode: 'choice-per-turn',
      voidBehavior: 'optional-swap',
      hazardMoveMode: 'stop-on-hazard',
      commandMode: 'canonical',
      devianceMode: 'sanctuary',
      knowHowMode: 'remove-only',
      sanctuaryMode: 'perimeter-and-inhabitants',
      luckMode: 'draw3-keep3',
    };

    const customized: RulesetTunableDefaults = {
      ...kit1Base,
      infinitePlaymat: true,
      boardRadiusLimit: 3,
      playmatRimMode: 'half9-loops',
      turnOrderMode: 'play-then-move',
      optionalPower: true,
      freshHexMode: 'once-per-turn',
      mismatchPoints: -1,
      deadEndPenalty: -1,
      voidPoints: -1,
      hazardMoveMode: 'ricochet',
      voidBehavior: 'optional-swap',
      goalSwapMode: 'draw2-pick1',
      deckExhaustionMode: 'no-reshuffle-draw',
      devianceMode: 'swap-cards',
      knowHowMode: 'remove-and-draw',
      luckMode: 'sanctuary',
      sanctuaryMode: 'self-and-perimeter',
      commandMode: 'hijack-score',
      commandSteps: 3,
      midStridePlay: true,
      twoPlayerMode: 'twin-explorers-sum',
      marketMode: 'open3',
      sideHustleMode: 'greed-only',
      greedReinvention: true,
      creativityMode: 'board-or-market',
      faithMode: 'table-goal-fallback',
      chaptersMode: 'three-act-33-66',
      lastLapFinale: true,
    };

    const encoded23 = encodeRulesetUrlDiff(customized, kit1Base);
    // Pure 23-axis customization needs ZERO `rx` residual param!
    expect(encoded23.extraParam).toBeUndefined();
    expect(encoded23.axisParams).toEqual({
      bd: 'pm9',
      to: 'play-then-move',
      pu: 'optional',
      fh: 'once-per-turn',
      hz: 'all-three',
      hm: 'ricochet',
      gs: 'draw2-pick1',
      de: 'no-reshuffle-draw',
      cm: 'hijack3',
      ss: 'luck',
      sm: 'self-and-perim',
      kh: 'remove-and-draw',
      ms: 'on',
      tp: 'twin-explorers-sum',
      mk: 'open-3',
      sh: 'greed-only',
      gr: 'on',
      cr: 'board-or-market',
      fa: 'table-goal-fallback',
      ch: 'three-act-33-66',
      ll: 'on',
    });

    const decoded23 = decodeRulesetUrlDiff(encoded23, kit1Base);
    expect(decoded23.invalidTokens).toEqual([]);
    expect({ ...kit1Base, ...decoded23.patch }).toEqual(customized);
    expect(extractRulesetAxisValues(customized)['sanctuary-slot']).toBe('luck');

    // Explicit `?ss=deviance&kh=default` matches Rust's `apply_axis_value` Deviance default (`remove-and-draw`)
    const fromKhSanctuary: RulesetTunableDefaults = {
      ...kit1Base,
      devianceMode: 'swap-cards',
      knowHowMode: 'sanctuary',
    };
    const decodedDevianceDefault = decodeRulesetUrlDiff(
      { axisParams: { ss: 'deviance', kh: 'default' } },
      fromKhSanctuary,
    );
    expect(decodedDevianceDefault.invalidTokens).toEqual([]);
    expect(decodedDevianceDefault.patch.devianceMode).toBe('sanctuary');
    expect(decodedDevianceDefault.patch.knowHowMode).toBe('remove-and-draw');

    // `?kh=default` (or explicit remove-* overrides) without `ss` must NOT clobber `knowHowMode: 'sanctuary'`
    for (const khVal of ['default', 'remove-only', 'remove-and-draw'] as const) {
      const preserved = decodeRulesetUrlDiff({ axisParams: { kh: khVal } }, fromKhSanctuary);
      expect(preserved.invalidTokens).toEqual([]);
      expect(preserved.patch.knowHowMode).toBeUndefined();
      expect({ ...fromKhSanctuary, ...preserved.patch }.knowHowMode).toBe('sanctuary');
    }

    // Residual low-level overrides outside the 23 axes round-trip losslessly via `extraParam`
    const withResiduals: RulesetTunableDefaults = {
      ...kit1Base,
      optionalPower: true,
      overdriveMode: 'bonus-match-point',
      disabledPowers: ['charm', 'greed'],
      boardRadiusLimit: 2,
    };
    const encodedRes = encodeRulesetUrlDiff(withResiduals, kit1Base);
    expect(encodedRes.axisParams).toEqual({ pu: 'optional' });
    expect(encodedRes.extraParam).toBe(
      'overdriveMode:bonus-match-point,disabledPowers:charm+greed,boardRadiusLimit:2',
    );
    const decodedRes = decodeRulesetUrlDiff(encodedRes, kit1Base);
    expect(decodedRes.invalidTokens).toEqual([]);
    expect({ ...kit1Base, ...decodedRes.patch }).toEqual(withResiduals);

    // Invalid compact & residual tokens are reported cleanly without throwing
    const bad = decodeRulesetUrlDiff(
      {
        axisParams: { bd: 'bogus', pu: 'optional', ch: '' },
        extraParam:
          'badToken,unknownKey:1,commandSteps:99,commandSteps:0x3,boardRadiusLimit:1e1,disabledPowers:notapower,optionalPower:maybe',
      },
      kit1Base,
    );
    expect(bad.patch.optionalPower).toBe(true);
    expect(bad.invalidTokens).toEqual([
      'bd=bogus',
      'ch=',
      'badToken',
      'unknownKey:1',
      'commandSteps:99',
      'commandSteps:0x3',
      'boardRadiusLimit:1e1',
      'disabledPowers:notapower',
      'optionalPower:maybe',
    ]);
  });
});
