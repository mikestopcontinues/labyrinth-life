import { describe, expect, it } from 'vitest';
import {
  DIMENSION_META,
  computeLiveDeckHealthObjective,
  computeLiveDimensionDistributions,
  computeLiveRepeatedStems,
  credibleBandKlDivergence,
  deriveLiveRoleTier,
  extractRoleContentStems,
  formatCardCount,
  generalizedKlTerm,
  humanCategory,
  matchesRoleSearch,
  normalizeCredibleBandMap,
  selectVisibleRoleOptions,
} from './roleHealth';

function makeOntologyShares(voc: number, rel: number, odd: number) {
  return {
    human_vocational_aspirational: voc,
    human_relational_persona: rel,
    mythic_creature_or_oddity: odd,
  };
}

describe('roleHealth', () => {
  it('extracts whole-word content stems without false substring or contraction collisions', () => {
    expect(extractRoleContentStems('jeff, the hedonist')).not.toContain('don');
    expect(extractRoleContentStems("don't blink, the watchful")).not.toContain('don');
    expect(extractRoleContentStems('don wannabe, the not-so-chaste')).toContain('don');

    expect(extractRoleContentStems('a frustratingly convincing friend')).not.toContain('rat');
    expect(extractRoleContentStems('the dowager duchess of scratch-offs')).not.toContain('rat');
    expect(extractRoleContentStems('a soulmate with an hourly rate')).not.toContain('rat');
    expect(extractRoleContentStems('one lonely lab rat')).toEqual(
      expect.arrayContaining(['lab', 'rat']),
    );

    expect(extractRoleContentStems('the pasty webmaster of nodebone.org')).not.toContain('master');
    expect(extractRoleContentStems('an old-school puppet master')).toContain('master');

    expect(extractRoleContentStems('the creator of labyrinth life')).not.toContain('lab');
    expect(extractRoleContentStems('robin hood, plus parts and labor')).not.toContain('lab');
  });

  it('tracks exact card IDs for repeated stems and drops repeats once edited away', () => {
    const cards = [
      { id: 'base-012', activeText: 'the original screenwriter of "three men and a lab rat"' },
      { id: 'base-023', activeText: 'one lonely lab rat' },
      { id: 'base-086', activeText: 'a frustratingly convincing friend' },
      { id: 'base-018', activeText: 'jeff, the hedonist' },
      { id: 'base-087', activeText: 'don wannabe, the not-so-chaste' },
      { id: 'base-101', activeText: 'the "numbers game" casanova' },
      { id: 'base-097', activeText: 'rocko, bouncer with a dream' },
      { id: 'base-032', activeText: 'the dreaming child' },
    ];

    const res = computeLiveRepeatedStems(cards);
    const stems = res.duplicateStems.map((d) => d.stem);
    expect(stems).toContain('lab');
    expect(stems).toContain('rat');
    expect(stems).toContain('dream');
    expect(stems).not.toContain('don');

    // Exact card IDs for "rat" include ONLY the 2 true "rat" cards, never "frustratingly"
    expect(res.cardIdsByStem.get('rat')).toEqual(['base-012', 'base-023']);
    expect(res.cardIdsByStem.get('dream')).toEqual(['base-097', 'base-032']);
  });

  it('computes exact live counts and shares across all 5 variety dimensions', () => {
    const res = computeLiveDimensionDistributions([
      {
        ontology: 'human_vocational_aspirational',
        worldLayer: 'universal_human_mosaic',
        register: 'wry_institutional_civic_satire',
        comedicDevice: 'deflating_qualifier',
        humanDomain: 'arts_media_performance',
      },
      {
        ontology: 'sentient_mythic_or_anthropomorphic_agent',
        worldLayer: 'diegetic_labyrinth_lore',
        register: 'wry_institutional_civic_satire',
        comedicDevice: 'lexical_blend_idiom_twist',
        humanDomain: 'surreal_mythic_exception',
      },
    ]);

    expect(res.counts.register.wry_institutional_civic_satire).toBe(2);
    expect(res.shares.register.wry_institutional_civic_satire).toBe(1);
    expect(res.counts.ontology.mythic_creature_or_oddity).toBe(1);
    expect(res.shares.ontology.mythic_creature_or_oddity).toBe(0.5);
  });

  it('tallies Selective Gated 70/30 softShares, normalizes ontology slugs inside softShares, and falls back to hard tags when omitted', () => {
    const res = computeLiveDimensionDistributions([
      {
        ontology: 'human_vocational_aspirational',
        worldLayer: 'universal_human_mosaic',
        humanDomain: 'commerce_hustle',
        register: 'wry_institutional_civic_satire',
        softShares: {
          // 70/30 gated thematic split with legacy non-human ontology key
          ontology: {
            human_vocational_aspirational: 0.7,
            sentient_mythic_or_anthropomorphic_agent: 0.3,
          },
          // Unnormalized positive weights should normalize to sum to 1.0
          humanDomain: {
            commerce_hustle: 7,
            romance_subculture: 3,
          },
          // 4-critic single-vote softShares on craft axis
          register: {
            wry_institutional_civic_satire: 0.75,
            sly_and_mischievous: 0.25,
          },
          // Empty / zero softShares entry should fall back cleanly to hard tag
          worldLayer: {},
        },
      },
      {
        // Card without softShares falls back completely to hard single-tag tallies
        ontology: 'inanimate_object_or_abstract',
        worldLayer: 'diegetic_labyrinth_lore',
        humanDomain: 'romance_subculture',
        register: 'sly_and_mischievous',
      },
    ]);

    expect(res.counts.ontology.human_vocational_aspirational).toBeCloseTo(0.7, 6);
    expect(res.counts.ontology.mythic_creature_or_oddity).toBeCloseTo(1.3, 6);
    expect(res.shares.ontology.mythic_creature_or_oddity).toBeCloseTo(0.65, 6);

    expect(res.counts.humanDomain.commerce_hustle).toBeCloseTo(0.7, 6);
    expect(res.counts.humanDomain.romance_subculture).toBeCloseTo(1.3, 6);
    expect(res.shares.humanDomain.romance_subculture).toBeCloseTo(0.65, 6);

    expect(res.counts.register.wry_institutional_civic_satire).toBeCloseTo(0.75, 6);
    expect(res.counts.register.sly_and_mischievous).toBeCloseTo(1.25, 6);

    // Fallback on empty softShares.worldLayer + omitted softShares on card 2
    expect(res.counts.worldLayer.universal_human_mosaic).toBe(1);
    expect(res.counts.worldLayer.diegetic_labyrinth_lore).toBe(1);

    // Clean fractional card count formatting without floating-point tails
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

    // Also preserves an out-of-top-11 currently selected option alongside Original
    const withSel = selectVisibleRoleOptions(opts, 12, 16);
    expect(withSel).toHaveLength(12);
    expect(withSel.map((o) => o.displayRank)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 15, 16]);
  });

  it('normalizes legacy non-human ontology credible bands under mythic_creature_or_oddity', () => {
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

    // Non-ontology dimensions pass through unchanged
    const worldBands = normalizeCredibleBandMap('worldLayer', {
      universal_human_mosaic: { target: 0.55, low95: 0.48, high95: 0.62 },
    });
    expect(worldBands.universal_human_mosaic).toEqual({
      target: 0.55,
      low95: 0.48,
      high95: 0.62,
    });
  });

  it('supports the 7-tone Comedy Tone schema including Sly & mischievous', () => {
    expect(DIMENSION_META.register.maxShown).toBe(7);
    expect(humanCategory('sly_and_mischievous')).toBe('Sly & mischievous');

    const dist = computeLiveDimensionDistributions([
      { register: 'sly_and_mischievous' },
      { register: 'highbrow_intellectual_wit' },
      { register: 'wry_institutional_civic_satire' },
      { register: 'transgressive_adult_boundary' },
      { register: 'deadpan_meta_restraint' },
      { register: 'aspirational_human_warmth' },
      { register: 'absurdist_mythic_play' },
    ]);
    expect(Object.keys(dist.counts.register)).toHaveLength(7);
    expect(dist.counts.register.sly_and_mischievous).toBe(1);
  });

  it('matches both original role names and active selected copy in search', () => {
    const role = {
      id: 'base-042',
      flatName: 'the over-caffeinated cartographer',
      printName: 'the over-\ncaffeinated cartographer',
      powers: ['swap', 'peek'],
    };
    const activeCopy = 'the midnight maze\narchivist';

    expect(matchesRoleSearch(role, activeCopy, 'cartographer')).toBe(true);
    expect(matchesRoleSearch(role, activeCopy, 'over-caffeinated')).toBe(true);
    expect(matchesRoleSearch(role, activeCopy, 'archivist')).toBe(true);
    expect(matchesRoleSearch(role, activeCopy, 'base-042')).toBe(true);
    expect(matchesRoleSearch(role, activeCopy, 'peek')).toBe(true);
    expect(matchesRoleSearch(role, activeCopy, 'minotaur')).toBe(false);
  });

  it('derives live role tiers and computes live deck health objective with banded KL and stem penalties', () => {
    expect(deriveLiveRoleTier(84)).toBe('top_classic');
    expect(deriveLiveRoleTier(70)).toBe('solid_keeper');
    expect(deriveLiveRoleTier(55)).toBe('borderline_polish');
    expect(deriveLiveRoleTier(32)).toBe('consensus_iterate');

    const dist = computeLiveDimensionDistributions([
      { ontology: 'human_vocational_aspirational', register: 'highbrow_intellectual_wit' },
      { ontology: 'mythic_creature_or_oddity', register: 'sly_and_mischievous' },
    ]);
    const obj = computeLiveDeckHealthObjective({
      meanQuality100: 70,
      distributions: dist,
      priorBands: {
        ontology: {
          human_vocational_aspirational: { target: 0.5, low95: 0.4, high95: 0.6 },
          mythic_creature_or_oddity: { target: 0.5, low95: 0.4, high95: 0.6 },
        },
      },
      repeatedStems: [{ stem: 'rat', count: 3, cardIds: ['a', 'b', 'c'] }],
    });

    expect(obj.klByAxis.ontology).toBe(0);
    expect(obj.collisionPenaltyTotal).toBeCloseTo(0.22, 4);
    expect(obj.totalObjective100).toBeCloseTo(70 - obj.klPenaltyTotal - 0.22, 4);
  });

  it('prevents Object.prototype NaN poisoning on role names like Crossword Constructor and keys constructor/toString', () => {
    const repeated = computeLiveRepeatedStems([
      { id: 'base-001', activeText: 'Crossword Constructor' },
      { id: 'base-002', activeText: 'Labyrinth Constructor' },
    ]);
    expect(repeated.duplicateStems).toEqual([
      { stem: 'constructor', count: 2, cardIds: ['base-001', 'base-002'] },
    ]);

    expect(humanCategory('constructor')).toBe('constructor');
    expect(humanCategory('toString')).toBe('toString');

    const dist = computeLiveDimensionDistributions([
      {
        ontology: 'constructor',
        register: 'toString',
        softShares: { humanDomain: { constructor: 0.5, toString: 0.5 } },
      },
      {
        ontology: 'constructor',
        register: 'toString',
      },
    ]);
    expect(dist.counts.ontology['constructor']).toBe(2);
    expect(dist.counts.register['toString']).toBe(2);
    expect(dist.counts.humanDomain['constructor']).toBeCloseTo(0.5, 6);
    expect(dist.counts.humanDomain['toString']).toBeCloseTo(0.5, 6);
    expect(dist.shares.ontology['constructor']).toBe(1);
    expect(Number.isFinite(dist.shares.register['toString'])).toBe(true);

    const obj = computeLiveDeckHealthObjective({
      meanQuality100: 75,
      distributions: dist,
      priors: { ontology: { constructor: 0.5 }, register: { toString: 0.5 } },
      repeatedStems: repeated.duplicateStems,
    });
    expect(Number.isFinite(obj.totalObjective100)).toBe(true);
    expect(Number.isFinite(obj.klPenaltyTotal)).toBe(true);
    expect(obj.collisionPenaltyTotal).toBeCloseTo(0.11, 4);
  });

  it('computes generalized KL (Bregman I-divergence) with non-negativity, monotonicity, and <1e-9 Rust parity on working-baseline-v1 bands', () => {
    // Identical working-baseline-v1 ontology bands as crates/lablife-jury/tests/jury_tests.rs
    const ontologyBands = {
      human_vocational_aspirational: { target: 0.65, low95: 0.594, high95: 0.706 },
      human_relational_persona: { target: 0.279, low95: 0.226, high95: 0.332 },
      mythic_creature_or_oddity: { target: 0.071, low95: 0.041, high95: 0.101 },
    };

    // 1. In-band and exact lower bound both yield 0
    const inBand = credibleBandKlDivergence(makeOntologyShares(0.65, 0.28, 0.07), ontologyBands);
    const atLo = credibleBandKlDivergence(makeOntologyShares(0.659, 0.3, 0.041), ontologyBands);
    expect(inBand).toBe(0);
    expect(atLo).toBe(0);

    // 2. Under-represented oddities (1/120 card, 0 < p < lo): strictly positive, matches Rust within 1e-12 (< 1e-9)
    const oneOddity = credibleBandKlDivergence(
      makeOntologyShares(80 / 120, 39 / 120, 1 / 120),
      ontologyBands,
    );
    expect(oneOddity).toBeGreaterThan(0);
    expect(Math.abs(oneOddity - 0.01938909557913153)).toBeLessThan(1e-12);

    // 3. Zero oddities (p = 0): continuous limit D_I(0 || lo) = lo = 0.041
    const zeroOddity = credibleBandKlDivergence(
      makeOntologyShares(81 / 120, 39 / 120, 0),
      ontologyBands,
    );
    expect(Math.abs(zeroOddity - 0.041)).toBeLessThan(1e-12);

    // Strict monotonicity as oddities drop: lo -> 1/120 -> 0
    expect(atLo).toBeLessThan(oneOddity);
    expect(oneOddity).toBeLessThan(zeroOddity);

    // 4. Over-represented oddities (p > hi)
    const overOddity = credibleBandKlDivergence(
      makeOntologyShares(72 / 120, 28 / 120, 20 / 120),
      ontologyBands,
    );
    expect(overOddity).toBeGreaterThan(0);
    expect(Math.abs(overOddity - 0.01781254881880374)).toBeLessThan(1e-12);

    // 5. Simultaneous over-rep (voc > hi) and under-rep (odd < lo): strictly additive, no negative cancellation
    const bothOut = credibleBandKlDivergence(
      makeOntologyShares(0.75, 1 - 0.75 - 1 / 120, 1 / 120),
      ontologyBands,
    );
    expect(bothOut).toBeGreaterThan(oneOddity);
    expect(Math.abs(bothOut - 0.02073257235696706)).toBeLessThan(1e-12);

    // 6. Zero-band edge cases & non-finite clamping
    expect(credibleBandKlDivergence({}, { forbidden: { target: 0, low95: 0, high95: 0 } })).toBe(0);
    expect(
      credibleBandKlDivergence(
        { forbidden: 0.05 },
        { forbidden: { target: 0, low95: 0, high95: 0 } },
      ),
    ).toBeGreaterThan(0);
    expect(generalizedKlTerm(Number.NaN, 0.041)).toBeCloseTo(0.041, 12);

    // 7. End-to-end computeLiveDeckHealthObjective reflects monotonic KL penalty as oddities drop
    const evalObjective = (voc: number, rel: number, odd: number) =>
      computeLiveDeckHealthObjective({
        meanQuality100: 75,
        distributions: {
          shares: {
            ontology: makeOntologyShares(voc, rel, odd),
            worldLayer: {},
            register: {},
            comedicDevice: {},
            humanDomain: {},
          },
          counts: {
            ontology: {},
            worldLayer: {},
            register: {},
            comedicDevice: {},
            humanDomain: {},
          },
        },
        priorBands: { ontology: ontologyBands },
        repeatedStems: [],
      });

    const objAtLo = evalObjective(0.659, 0.3, 0.041);
    const objOneOddity = evalObjective(80 / 120, 39 / 120, 1 / 120);
    const objZeroOddity = evalObjective(81 / 120, 39 / 120, 0);

    expect(objAtLo.klByAxis.ontology).toBe(0);
    expect(objOneOddity.klByAxis.ontology).toBeGreaterThan(0);
    expect(objZeroOddity.klByAxis.ontology).toBeGreaterThan(objOneOddity.klByAxis.ontology!);
    expect(objAtLo.totalObjective100).toBeGreaterThan(objOneOddity.totalObjective100);
    expect(objOneOddity.totalObjective100).toBeGreaterThan(objZeroOddity.totalObjective100);
  });
});
