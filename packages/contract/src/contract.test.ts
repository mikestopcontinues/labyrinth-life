import { describe, expect, test } from 'vitest';
import {
  AXIS_BY_ID,
  AXIS_CATALOG,
  CANONICAL_CORRIDOR_COLOR,
  CANONICAL_POWER_META,
  CANONICAL_SEAT_COLORS,
  CARD_DEFAULT_INNER_RADIUS,
  CARD_DEFAULT_OUTER_RADIUS,
  CARD_INNER_R,
  CARD_OUTER_R,
  corridorsForKey,
  decodeCompactRulesetParams,
  EIGHT_SHOWCASE_PAIRS,
  encodeCompactRulesetParams,
  getStaticCardCorridorPaths,
  HUE_PAIRED_ORDER,
  PRINT_CARD_LAYOUT,
  RULESET_SCHEMA_VERSION,
  STANDARD_CARD_LAYOUT,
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
      const meta = CANONICAL_POWER_META[id];
      expect(meta).toBeDefined();
      expect(meta?.hex).toMatch(/^#[0-9a-f]{6}$/i);
      expect(meta?.iconPath.length).toBeGreaterThan(20);
    }

    expect(corridorsForKey('sample-card')).toHaveLength(6);
  });

  test('encodes and decodes compact preset+diff ruleset URL params safely', () => {
    expect(AXIS_CATALOG.groups).toHaveLength(5);
    expect(AXIS_CATALOG.axes.length).toBeGreaterThanOrEqual(19);
    expect(AXIS_BY_ID['chapters']?.shortKey).toBe('ch');

    const encoded = encodeCompactRulesetParams({
      kit: 'pm9',
      overrides: {
        board: 'open', // matches default -> omitted
        chapters: 'midlife-50',
        'side-hustle': 'luck-only',
      },
    });
    expect(encoded.get('kit')).toBe('pm9');
    expect(encoded.get('bd')).toBeNull();
    expect(encoded.get('ch')).toBe('midlife-50');
    expect(encoded.get('sh')).toBe('luck-only');

    const decoded = decodeCompactRulesetParams(encoded);
    expect(decoded).toEqual({
      kit: 'pm9',
      overrides: {
        chapters: 'midlife-50',
        'side-hustle': 'luck-only',
      },
    });

    // Rejects invalid kit & unknown/invalid override values cleanly without throwing
    const dirty = new URLSearchParams('kit=bad%20kit!&ch=bogus&unknown=1&last-lap=earliest-tie');
    const clean = decodeCompactRulesetParams(dirty, 'kit1');
    expect(clean).toEqual({
      kit: 'kit1',
      overrides: {
        'last-lap': 'earliest-tie',
      },
    });
  });
});
