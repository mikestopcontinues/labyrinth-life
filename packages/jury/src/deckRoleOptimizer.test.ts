import { describe, expect, it } from 'vitest';
import {
  CANONICAL_DECK_PRIOR_BANDS,
  CANONICAL_DECK_PRIORS,
  classifyRoleSyntacticFrame,
  computeContextualCardUtility,
  computeInducedKeeperShifts,
  computeSlotGradientBrief,
  credibleBandKlDivergence,
  evaluateFullDeckObjective,
  extractContentStems,
  extractRoleLinguisticFeatures,
  isAcademicSatJargon,
  isBareProperNamePun,
  isFakeFirstNameVignette,
  isFormulaicPunPlaceCliche,
  optimizeDeckCoordinateAscent,
  resolveSelectiveGated7030ThematicAxis,
  ROLE_HUMAN_DOMAINS,
  ROLE_ONTOLOGIES,
  type DeckSlotPool,
  type RoleCandidateDescriptor,
} from './deckRoleOptimizer';

function makeCandidate(
  overrides: Partial<RoleCandidateDescriptor> & {
    candidateId: string;
    cardId: string;
    flatName: string;
  },
): RoleCandidateDescriptor {
  return {
    isOriginal: false,
    authorModel: 'test',
    printName: overrides.flatName,
    minClearanceMm: 5.0,
    ontology: 'human_vocational_aspirational',
    worldLayer: 'universal_human_mosaic',
    register: 'highbrow_intellectual_wit',
    humanDomain: 'academia_letters',
    comedicDevice: 'self_detonating_oxymoron',
    labyrinthVoice100: 84,
    inhabitableAgency10: 9.0,
    contentStems: extractContentStems(overrides.flatName),
    ...overrides,
  };
}

describe('deckRoleOptimizer (Full-120 Set-Gradient & Coordinate Ascent)', () => {
  it('enforces 3-tier sentient agency direction (sentient humans & mythic agents > low-agency animals > inanimate props) without per-card moralistic register cliffs', () => {
    const subcultureOnCleanPair = makeCandidate({
      candidateId: 'banker',
      cardId: 'base-057',
      isOriginal: true,
      flatName: 'a cross-dressing banker',
      register: 'transgressive_adult_boundary',
      inhabitableAgency10: 9.0,
      labyrinthVoice100: 84,
    });
    const highbrowHuman = makeCandidate({
      candidateId: 'highbrow',
      cardId: 'base-028',
      flatName: 'an unlicensed shortcut architect',
      worldLayer: 'diegetic_labyrinth_lore',
      register: 'highbrow_intellectual_wit',
      inhabitableAgency10: 9.0,
      labyrinthVoice100: 84,
    });

    const uBanker = computeContextualCardUtility(subcultureOnCleanPair, ['curiosity', 'greed']);
    const uHighbrow = computeContextualCardUtility(highbrowHuman, ['creativity', 'know-how']);
    expect(uBanker).toBeCloseTo(uHighbrow, 2);

    const archAdultOnDevianceLust = makeCandidate({
      candidateId: 'arch-adult',
      cardId: 'base-035',
      flatName: "the orgy's notary public",
      register: 'transgressive_adult_boundary',
      inhabitableAgency10: 8.6,
      labyrinthVoice100: 86,
    });
    const rawPropOnDevianceLust = makeCandidate({
      candidateId: 'prop-cah',
      cardId: 'base-096',
      flatName: 'a dildo in a tiny ski mask',
      ontology: 'mythic_creature_or_oddity',
      register: 'transgressive_adult_boundary',
      inhabitableAgency10: 1.5,
      labyrinthVoice100: 85,
    });

    const uArch = computeContextualCardUtility(archAdultOnDevianceLust, ['deviance', 'lust']);
    const uProp = computeContextualCardUtility(rawPropOnDevianceLust, ['lust', 'stealth']);
    expect(uArch).toBeGreaterThan(uProp + 20);

    const minotaurMythic = makeCandidate({
      candidateId: 'mythic-mj',
      cardId: 'base-115',
      isOriginal: true,
      flatName: 'minotaur jackson',
      ontology: 'mythic_creature_or_oddity',
      worldLayer: 'diegetic_labyrinth_lore',
      register: 'absurdist_mythic_play',
      inhabitableAgency10: 9.0,
      labyrinthVoice100: 88,
    });
    const lowAgAnimal = makeCandidate({
      candidateId: 'animal-raccoon',
      cardId: 'base-115',
      flatName: 'a raccoon on espresso',
      ontology: 'mythic_creature_or_oddity',
      register: 'absurdist_mythic_play',
      inhabitableAgency10: 4.4,
      labyrinthVoice100: 88,
    });
    const inanimateObj = makeCandidate({
      candidateId: 'obj-kettlebell',
      cardId: 'base-115',
      flatName: 'a caffeinated kettlebell',
      ontology: 'mythic_creature_or_oddity',
      register: 'absurdist_mythic_play',
      inhabitableAgency10: 1.8,
      labyrinthVoice100: 88,
    });
    const uMinotaur = computeContextualCardUtility(minotaurMythic, ['brawn', 'gusto']);
    const uAnimal = computeContextualCardUtility(lowAgAnimal, ['brawn', 'gusto']);
    const uInanimate = computeContextualCardUtility(inanimateObj, ['brawn', 'gusto']);
    expect(uMinotaur).toBeGreaterThan(88);
    expect(uMinotaur).toBeGreaterThan(uAnimal + 6);
    expect(uAnimal).toBeGreaterThan(uInanimate + 12);
  });

  it('resolves cross-card noun/prop collisions via joint coordinate ascent that per-card greedy selection misses', () => {
    const keeper = makeCandidate({
      candidateId: 'k1',
      cardId: 'base-112',
      isOriginal: true,
      flatName: 'a sentient can of whipped cream',
      ontology: 'mythic_creature_or_oddity',
      labyrinthVoice100: 89,
      inhabitableAgency10: 7.8,
    });

    const pools: DeckSlotPool[] = [
      {
        cardId: 'base-112',
        powers: ['curiosity', 'lust'],
        lockedKeeper: true,
        candidates: [keeper],
      },
      {
        cardId: 'base-010',
        powers: ['greed', 'know-how'],
        lockedKeeper: false,
        candidates: [
          makeCandidate({
            candidateId: '010-orig',
            cardId: 'base-010',
            isOriginal: true,
            flatName: 'a miserly entrepreneur',
            labyrinthVoice100: 46,
          }),
          makeCandidate({
            candidateId: '010-pall',
            cardId: 'base-010',
            flatName: 'a pallbearer pricing the handles',
            humanDomain: 'commerce_hustle',
            labyrinthVoice100: 87,
          }),
          makeCandidate({
            candidateId: '010-alt',
            cardId: 'base-010',
            flatName: 'a loophole locksmith',
            worldLayer: 'life_navigation_metaphor',
            humanDomain: 'skilled_trades_labor',
            labyrinthVoice100: 85,
          }),
        ],
      },
      {
        cardId: 'base-057',
        powers: ['curiosity', 'greed'],
        lockedKeeper: false,
        candidates: [
          makeCandidate({
            candidateId: '057-orig',
            cardId: 'base-057',
            isOriginal: true,
            flatName: 'a cross-dressing banker',
            labyrinthVoice100: 53,
          }),
          makeCandidate({
            candidateId: '057-pall',
            cardId: 'base-057',
            flatName: 'a pallbearer checking for gold teeth',
            humanDomain: 'espionage_margins',
            labyrinthVoice100: 86,
          }),
          makeCandidate({
            candidateId: '057-alt',
            cardId: 'base-057',
            flatName: 'a forensic will-reader',
            humanDomain: 'civic_politics_law',
            labyrinthVoice100: 76,
          }),
        ],
      },
    ];

    const sol = optimizeDeckCoordinateAscent(pools);
    expect(sol.optimizedBreakdown.totalObjective100).toBeGreaterThan(
      sol.initialBreakdown.totalObjective100,
    );
    // Coordinate ascent must NOT pick both "pallbearer" candidates simultaneously!
    const picked010 = sol.slotResults['base-010']!.selectedCandidateId;
    const picked057 = sol.slotResults['base-057']!.selectedCandidateId;
    expect(picked010 === '010-pall' && picked057 === '057-pall').toBe(false);
    expect(sol.optimizedBreakdown.duplicateStems.some((d) => d.stem === 'pallbearer')).toBe(false);
  });

  it('computes slot gradient deficit briefs and post-update induced keeper shifts', () => {
    const deckBefore = [
      {
        powers: ['command', 'faith'] as const,
        role: makeCandidate({
          candidateId: 'k1',
          cardId: 'base-109',
          isOriginal: true,
          flatName: 'the maze pope',
          worldLayer: 'diegetic_labyrinth_lore',
          humanDomain: 'faith_seekers',
        }),
      },
      {
        powers: ['faith', 'philosophy'] as const,
        role: makeCandidate({
          candidateId: '021-orig',
          cardId: 'base-021',
          isOriginal: true,
          flatName: 'the hermit',
          humanDomain: 'faith_seekers',
          labyrinthVoice100: 51,
        }),
      },
    ];

    const brief = computeSlotGradientBrief(deckBefore, 1);
    expect(brief.boundaryAdultAllowed).toBe(false);
    expect(brief.topDeficitRegisters).not.toContain('transgressive_adult_boundary');

    const deckAfter = [
      deckBefore[0]!,
      {
        powers: ['faith', 'philosophy'] as const,
        role: makeCandidate({
          candidateId: '021-new',
          cardId: 'base-021',
          flatName: 'a door-to-door agnostic',
          worldLayer: 'life_navigation_metaphor',
          humanDomain: 'faith_seekers',
          labyrinthVoice100: 87,
        }),
      },
    ];
    const shifts = computeInducedKeeperShifts(deckBefore, deckAfter, new Set(['base-109']));
    expect(shifts).toHaveLength(1);
    expect(shifts[0]!.cardId).toBe('base-109');
  });

  it('enforces hapax worldbuilding by penalizing reuse of existing canonical Maze-World proper nouns in favor of new places', () => {
    const mazoniaKeeper = makeCandidate({
      candidateId: 'k-090',
      cardId: 'base-090',
      isOriginal: true,
      flatName: 'secretly, the richest woman in old mazonia',
      worldLayer: 'diegetic_labyrinth_lore',
      humanDomain: 'commerce_hustle',
      labyrinthVoice100: 88,
    });
    const lluKeeper = makeCandidate({
      candidateId: 'k-048',
      cardId: 'base-048',
      isOriginal: true,
      flatName: 'the epistemology professor at l.l.u.',
      worldLayer: 'diegetic_labyrinth_lore',
      humanDomain: 'academia_letters',
      labyrinthVoice100: 82,
    });

    expect(extractContentStems(mazoniaKeeper.flatName)).toContain('lore_mazonia');
    expect(extractContentStems(lluKeeper.flatName)).toContain('lore_llu');

    const pools: DeckSlotPool[] = [
      {
        cardId: 'base-090',
        powers: ['greed', 'stealth'],
        lockedKeeper: true,
        candidates: [mazoniaKeeper],
      },
      {
        cardId: 'base-048',
        powers: ['logic', 'philosophy'],
        lockedKeeper: true,
        candidates: [lluKeeper],
      },
      {
        cardId: 'base-032',
        powers: ['creativity', 'curiosity'],
        lockedKeeper: false,
        candidates: [
          makeCandidate({
            candidateId: '032-orig',
            cardId: 'base-032',
            isOriginal: true,
            flatName: 'an adventurous artist',
            labyrinthVoice100: 45,
          }),
          makeCandidate({
            candidateId: '032-reused-llu',
            cardId: 'base-032',
            flatName: 'the l.l.u. professor of wrong turns',
            worldLayer: 'diegetic_labyrinth_lore',
            humanDomain: 'academia_letters',
            labyrinthVoice100: 90,
          }),
          makeCandidate({
            candidateId: '032-reused-mazonia',
            cardId: 'base-032',
            flatName: "old mazonia's muralist of blind alleys",
            worldLayer: 'diegetic_labyrinth_lore',
            humanDomain: 'arts_media_performance',
            labyrinthVoice100: 89,
          }),
          makeCandidate({
            candidateId: '032-new-world-place',
            cardId: 'base-032',
            flatName: 'the muralist laureate of cul-de-sac county',
            worldLayer: 'diegetic_labyrinth_lore',
            humanDomain: 'arts_media_performance',
            labyrinthVoice100: 84,
          }),
        ],
      },
    ];

    const sol = optimizeDeckCoordinateAscent(pools);
    expect(sol.slotResults['base-032']!.selectedCandidateId).toBe('032-new-world-place');
    expect(sol.optimizedBreakdown.duplicateStems.some((d) => d.stem.startsWith('lore_'))).toBe(
      false,
    );
  });

  it('applies zero penalty inside 95% credible bands and aggregates 4-rater fractional softShares', () => {
    const insideBandDiv = credibleBandKlDivergence(
      ROLE_ONTOLOGIES,
      {
        human_vocational_aspirational: 80, // 66.7% inside [61.5%, 72.5%]
        human_relational_persona: 29, // 24.2% inside [19.7%, 29.7%]
        mythic_creature_or_oddity: 11, // 9.2% inside [5.1%, 11.5%]
      },
      120,
      CANONICAL_DECK_PRIORS.ontology,
      CANONICAL_DECK_PRIOR_BANDS.ontology,
    );
    expect(insideBandDiv).toBeCloseTo(0, 8);
    expect(CANONICAL_DECK_PRIOR_BANDS.register.sly_and_mischievous.target).toBeCloseTo(0.136, 3);

    const outsideBandDiv = credibleBandKlDivergence(
      ROLE_ONTOLOGIES,
      {
        human_vocational_aspirational: 55, // 45.8% < 62.3%
        human_relational_persona: 25,
        mythic_creature_or_oddity: 40, // 33.3% > 12.6%
      },
      120,
      CANONICAL_DECK_PRIORS.ontology,
      CANONICAL_DECK_PRIOR_BANDS.ontology,
    );
    expect(outsideBandDiv).toBeGreaterThan(0.08);

    const evenFurtherOutsideDiv = credibleBandKlDivergence(
      ROLE_ONTOLOGIES,
      {
        human_vocational_aspirational: 40,
        human_relational_persona: 20,
        mythic_creature_or_oddity: 60, // 50.0% >> 12.6%
      },
      120,
      CANONICAL_DECK_PRIORS.ontology,
      CANONICAL_DECK_PRIOR_BANDS.ontology,
    );
    expect(evenFurtherOutsideDiv).toBeGreaterThan(outsideBandDiv);

    const deckWithSoftVotes = [
      {
        powers: ['curiosity', 'philosophy'] as const,
        role: makeCandidate({
          candidateId: 'soft-1',
          cardId: 'base-001',
          flatName: 'the quiet life of the party',
          register: 'deadpan_meta_restraint',
          softShares: {
            register: {
              deadpan_meta_restraint: 0.5,
              aspirational_human_warmth: 0.25,
              highbrow_intellectual_wit: 0.25,
            },
          },
        }),
      },
      {
        powers: ['charm', 'wit'] as const,
        role: makeCandidate({
          candidateId: 'soft-2',
          cardId: 'base-002',
          flatName: 'an open-book librarian',
          register: 'aspirational_human_warmth',
          softShares: {
            register: {
              aspirational_human_warmth: 0.75,
              highbrow_intellectual_wit: 0.25,
            },
          },
        }),
      },
    ];

    const breakdown = evaluateFullDeckObjective(deckWithSoftVotes);
    expect(breakdown.empiricalDistributions.register.deadpan_meta_restraint).toBeCloseTo(0.25, 4);
    expect(breakdown.empiricalDistributions.register.aspirational_human_warmth).toBeCloseTo(0.5, 4);
    expect(breakdown.empiricalDistributions.register.highbrow_intellectual_wit).toBeCloseTo(
      0.25,
      4,
    );
  });

  it('classifies 7 grammatical constructions deterministically and penalizes formulaic pun-place saturation', () => {
    expect(classifyRoleSyntacticFrame('a first-class stowaway')).toBe('compact_archetype_np');
    expect(classifyRoleSyntacticFrame('the keyhole correspondent')).toBe('compact_archetype_np');
    expect(classifyRoleSyntacticFrame('holder of the missionary position')).toBe(
      'genitive_of_title',
    );
    expect(classifyRoleSyntacticFrame("the orgy's notary public")).toBe(
      'possessive_genitive_title',
    );
    expect(classifyRoleSyntacticFrame('a soulmate with an hourly rate')).toBe(
      'prepositional_trait_portrait',
    );
    expect(classifyRoleSyntacticFrame('the goalpost mover, night shift')).toBe(
      'parenthetical_or_appositive_twist',
    );
    expect(classifyRoleSyntacticFrame('manny, the sweet-talking barfly')).toBe(
      'named_character_vignette',
    );
    expect(classifyRoleSyntacticFrame('a monk smuggling doubts into sermons')).toBe(
      'participial_or_relative_clause',
    );
    expect(classifyRoleSyntacticFrame('a fugitive saved by a misspelling')).toBe(
      'participial_or_relative_clause',
    );
    expect(classifyRoleSyntacticFrame('kept revising what a good life is')).toBe(
      'participial_or_relative_clause',
    );

    expect(isFormulaicPunPlaceCliche('unlisted bailiff of fluke parish')).toBe(true);
    expect(isFormulaicPunPlaceCliche('beaming magistrate of spoonwick')).toBe(true);
    expect(isFormulaicPunPlaceCliche('the night registrar of fluke ward')).toBe(true);
    expect(isFormulaicPunPlaceCliche("swoon street's one-man love parade")).toBe(true);
    expect(isFormulaicPunPlaceCliche("the cul-de-sac gazette's unnamed source")).toBe(true);
    expect(isFormulaicPunPlaceCliche("the orgy's notary public")).toBe(false);
    expect(isFormulaicPunPlaceCliche('holder of the missionary position')).toBe(false);

    const feat = extractRoleLinguisticFeatures('a soulmate with an hourly rate');
    expect(feat.hasAlliterationOrAssonance).toBe(true);
    expect(feat.wordCount).toBe(6);
    expect(feat.isFakeFirstNameVignette).toBe(false);

    const fakeVig = extractRoleLinguisticFeatures('lola, invoicing the moonlight', false);
    expect(fakeVig.isFakeFirstNameVignette).toBe(true);
    expect(isFakeFirstNameVignette('lola, invoicing the moonlight', true)).toBe(false);
    const householdMythVig = extractRoleLinguisticFeatures('sisyphus, on a winning streak', false);
    expect(householdMythVig.isFakeFirstNameVignette).toBe(false);
    const satJargon = extractRoleLinguisticFeatures('an armchair peripatetic', false);
    expect(satJargon.isAcademicSatJargon).toBe(true);
    expect(isAcademicSatJargon('an armchair peripatetic', true)).toBe(false);

    expect(isBareProperNamePun('oscar wildcatter', false)).toBe(true);
    expect(isBareProperNamePun('oscar wildcatter', true)).toBe(false);
    expect(isBareProperNamePun('genghis kant', false)).toBe(false);
    expect(isBareProperNamePun('holder of the missionary position', false)).toBe(false);
    expect(isBareProperNamePun("the orgy's notary public", false)).toBe(false);
    expect(isBareProperNamePun('sisyphus, on a winning streak', false)).toBe(false);
    expect(isFormulaicPunPlaceCliche('rafflewick’s perennial winner')).toBe(true);
    expect(isFormulaicPunPlaceCliche('warden of windfallbrook')).toBe(true);

    // Selective Gated 70/30 Thematic Dual-Tagging (>= 3/4 critic gate vs pure 100/0 preservation)
    const hybridBanker = resolveSelectiveGated7030ThematicAxis(
      [
        { primary: 'commerce_hustle', secondary: 'romance_subculture' },
        { primary: 'commerce_hustle', secondary: 'romance_subculture' },
        { primary: 'commerce_hustle', secondary: 'romance_subculture' },
        { primary: 'commerce_hustle', secondary: 'none' },
      ],
      ROLE_HUMAN_DOMAINS,
    );
    expect(hybridBanker.primary).toBe('commerce_hustle');
    expect(hybridBanker.secondary).toBe('romance_subculture');
    expect(hybridBanker.shares).toEqual({
      commerce_hustle: 0.7,
      romance_subculture: 0.3,
    });

    const pureMailman = resolveSelectiveGated7030ThematicAxis(
      [
        { primary: 'skilled_trades_labor', secondary: 'none' },
        { primary: 'skilled_trades_labor', secondary: 'none' },
        { primary: 'skilled_trades_labor', secondary: 'athletics_exploration' },
        { primary: 'skilled_trades_labor', secondary: null },
      ],
      ROLE_HUMAN_DOMAINS,
    );
    expect(pureMailman.primary).toBe('skilled_trades_labor');
    expect(pureMailman.secondary).toBeNull();
    expect(pureMailman.shares).toEqual({ skilled_trades_labor: 1 });
  });
});
