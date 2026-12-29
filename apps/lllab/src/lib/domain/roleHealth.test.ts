import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import {
  DIMENSION_META,
  formatCardCount,
  humanCategory,
  isNonHumanOntologySlug,
  matchesRoleSearch,
  normalizeCredibleBandMap,
  normalizeOntologySlug,
  RoleDeckHealthSchema,
  selectVisibleRoleOptions,
} from './roleHealth';

describe('roleHealth UI helpers and Valibot contract', () => {
  it('formats fractional card-equivalent counts cleanly without floating-point tails', () => {
    expect(formatCardCount(10.899999999999999)).toBe('10.9');
    expect(formatCardCount(12.000000000000002)).toBe('12');
    expect(formatCardCount(0)).toBe('0');
  });

  it('caps visible role suggestions at 12 while always preserving the original and selected option', () => {
    const opts = Array.from({ length: 16 }, (_, idx) => ({
      opt: { optionNumber: idx + 1, isOriginal: idx === 14 },
      displayRank: idx + 1,
    }));

    const visible = selectVisibleRoleOptions(opts, 12);
    expect(visible).toHaveLength(12);
    expect(visible.some((o) => o.opt.isOriginal)).toBe(true);
    expect(visible.map((o) => o.displayRank)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 15]);

    const withSel = selectVisibleRoleOptions(opts, 12, 16);
    expect(withSel).toHaveLength(12);
    expect(withSel.map((o) => o.displayRank)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 15, 16]);

    // Short lists return unchanged copy
    const shortList = opts.slice(0, 4);
    expect(selectVisibleRoleOptions(shortList, 12)).toHaveLength(4);
  });

  it('normalizes legacy non-human ontology slugs and credible bands under mythic_creature_or_oddity', () => {
    expect(normalizeOntologySlug(undefined)).toBeUndefined();
    expect(normalizeOntologySlug('sentient_mythic_or_anthropomorphic_agent')).toBe(
      'mythic_creature_or_oddity',
    );
    expect(normalizeOntologySlug('human_vocational_aspirational')).toBe(
      'human_vocational_aspirational',
    );
    expect(isNonHumanOntologySlug('inanimate_object_or_abstract')).toBe(true);
    expect(isNonHumanOntologySlug('human_relational_persona')).toBe(false);

    const normalized = normalizeCredibleBandMap('ontology', {
      human_vocational_aspirational: { target: 0.45, low95: 0.38, high95: 0.52 },
      sentient_mythic_or_anthropomorphic_agent: { target: 0.08, low95: 0.04, high95: 0.13 },
      inanimate_object_or_abstract: { target: 0.04, low95: 0.01, high95: 0.08 },
    });

    expect(normalized.human_vocational_aspirational).toEqual({
      target: 0.45,
      low95: 0.38,
      high95: 0.52,
    });
    expect(normalized.mythic_creature_or_oddity?.target).toBeCloseTo(0.12, 6);
    expect(normalized.mythic_creature_or_oddity?.low95).toBeCloseTo(0.05, 6);
    expect(normalized.mythic_creature_or_oddity?.high95).toBeCloseTo(0.21, 6);
    expect(normalized.sentient_mythic_or_anthropomorphic_agent).toBeUndefined();
    expect(normalizeCredibleBandMap('ontology', undefined)).toEqual({});

    const worldBands = normalizeCredibleBandMap('worldLayer', {
      universal_human_mosaic: { target: 0.55, low95: 0.48, high95: 0.62 },
    });
    expect(worldBands.universal_human_mosaic).toEqual({
      target: 0.55,
      low95: 0.48,
      high95: 0.62,
    });
  });

  it('supports the 7-tone Comedy Tone labels and guards Object.prototype keys', () => {
    expect(DIMENSION_META.register.maxShown).toBe(7);
    expect(humanCategory('sly_and_mischievous')).toBe('Sly & mischievous');
    expect(humanCategory('constructor')).toBe('constructor');
    expect(humanCategory('toString')).toBe('toString');
    expect(humanCategory('custom_bucket')).toBe('custom bucket');
  });

  it('matches both original role names and active selected copy in search', () => {
    const role = {
      id: 'base-042',
      flatName: 'the over-caffeinated cartographer',
      printName: 'the over-\ncaffeinated cartographer',
      powers: ['swap', 'peek'],
    };
    const activeCopy = 'the midnight maze\narchivist';

    expect(matchesRoleSearch(role, activeCopy, '')).toBe(true);
    expect(matchesRoleSearch(role, activeCopy, 'cartographer')).toBe(true);
    expect(matchesRoleSearch(role, activeCopy, 'over-caffeinated')).toBe(true);
    expect(matchesRoleSearch(role, activeCopy, 'archivist')).toBe(true);
    expect(matchesRoleSearch(role, activeCopy, 'base-042')).toBe(true);
    expect(matchesRoleSearch(role, activeCopy, 'peek')).toBe(true);
    expect(matchesRoleSearch(role, activeCopy, 'minotaur')).toBe(false);
  });

  it('validates Rust-served RoleDeckHealthSchema payloads', () => {
    const parsed = v.parse(RoleDeckHealthSchema, {
      objective: {
        totalObjective100: 78.4,
        meanContextualUtility100: 80.2,
        klPenaltyTotal: 1.5,
        klByAxis: { ontology: 0.02 },
        collisionPenaltyTotal: 0.3,
      },
      distributions: {
        shares: {
          ontology: { mythic_creature_or_oddity: 0.08 },
          worldLayer: {},
          register: {},
          comedicDevice: {},
          humanDomain: {},
        },
        counts: {
          ontology: { mythic_creature_or_oddity: 9.6 },
          worldLayer: {},
          register: {},
          comedicDevice: {},
          humanDomain: {},
        },
      },
      repeatedStems: [{ stem: 'rat', count: 2, cardIds: ['base-012', 'base-023'] }],
      cardIdsByStem: { rat: ['base-012', 'base-023'] },
      activeTiersByCardId: { 'base-012': 'solid_keeper' },
      modifiedCount: 1,
    });
    expect(parsed.objective.totalObjective100).toBe(78.4);
    expect(parsed.repeatedStems[0]?.stem).toBe('rat');
  });
});
