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
  corridorsForKey,
  decodeCompactRulesetParams,
  EIGHT_SHOWCASE_PAIRS,
  encodeCompactRulesetParams,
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
});
