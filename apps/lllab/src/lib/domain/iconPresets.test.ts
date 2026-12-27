import { describe, expect, it } from 'vitest';
import {
  formatIconPresetLabel,
  normalizeIconPresetId,
  normalizeOverviewTierCounts,
} from './iconPresets';

describe('iconPresets & overview tier normalization', () => {
  it('normalizes canonical icon preset IDs case- and delimiter-insensitively', () => {
    expect(normalizeIconPresetId(undefined)).toBe('LOCKED_CANONICAL');
    expect(normalizeIconPresetId('')).toBe('LOCKED_CANONICAL');
    expect(normalizeIconPresetId('locked-canonical')).toBe('LOCKED_CANONICAL');
    expect(normalizeIconPresetId('LOCKED_CANONICAL')).toBe('LOCKED_CANONICAL');
    expect(normalizeIconPresetId('mike-working')).toBe('MIKE_WORKING');
    expect(normalizeIconPresetId('MIKE_WORKING')).toBe('MIKE_WORKING');
    expect(normalizeIconPresetId('custom')).toBe('CUSTOM');
    expect(normalizeIconPresetId('CUSTOM')).toBe('CUSTOM');
    expect(normalizeIconPresetId('set_rank_1')).toBe('set_rank_1');
  });

  it('formats preset labels matching IconsPage and ranked sets', () => {
    const ranked = [{ setId: 'pareto_top_1', name: 'Top Pareto Set' }];
    expect(formatIconPresetLabel('LOCKED_CANONICAL', ranked)).toBe('Production Default');
    expect(formatIconPresetLabel('MIKE_WORKING', ranked)).toBe("Mike's Working 16");
    expect(formatIconPresetLabel('mike-working', ranked)).toBe("Mike's Working 16");
    expect(formatIconPresetLabel('CUSTOM', ranked)).toBe('Custom Mix');
    expect(formatIconPresetLabel('custom', ranked)).toBe('Custom Mix');
    expect(formatIconPresetLabel('PARETO_TOP_1', ranked)).toBe('Top Pareto Set');
    expect(formatIconPresetLabel('unknown_set', ranked)).toBe('unknown_set');
  });

  it('normalizes tierCounts matching audience_api.rs keys with fallback for raw tier keys', () => {
    expect(normalizeOverviewTierCounts(null)).toBeNull();
    expect(
      normalizeOverviewTierCounts({
        top_classic: 25,
        solid_keeper: 63,
        borderline: 9,
        iterate: 23,
      }),
    ).toEqual({
      top_classic: 25,
      solid_keeper: 63,
      borderline: 9,
      iterate: 23,
    });
    expect(
      normalizeOverviewTierCounts({
        top_classic: 25,
        solid_keeper: 63,
        borderline_polish: 9,
        consensus_iterate: 23,
      }),
    ).toEqual({
      top_classic: 25,
      solid_keeper: 63,
      borderline: 9,
      iterate: 23,
    });
  });
});
