import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import {
  type All120AuditLike,
  buildRoleHexDistanceFieldPx,
  computePeerSetHarmonyPts,
  computeUnifiedSetFitScore100,
  evaluateSingleRoleAcross5ModelsLive,
  type FiveModelPanelResult,
  parseAll120Audit,
  parseWritersRoomPayload,
  resolveCustomRoleFormatting,
  type SingleCriticEvaluation,
  upsertEvaluatedCustomOptionIntoPayload,
  writeJsonAtomically,
  type WritersRoomPayloadLike,
} from './customRoleEvaluator';

const makeCriticEval = (
  overrides: Partial<SingleCriticEvaluation> = {},
): SingleCriticEvaluation => ({
  note: 'Sharp highbrow role with crisp life-as-labyrinth resonance.',
  labyrinthWit10: 8.8,
  deckFitAndAppeal10: 8.6,
  inhabitableAgency10: 9.2,
  ontology: 'human_vocational_aspirational',
  worldLayer: 'life_navigation_metaphor',
  register: 'highbrow_intellectual_wit',
  humanDomain: 'academia_letters',
  comedicDevice: 'diegetic_institution_satire',
  ...overrides,
});

const makePanel = (overrides: Partial<SingleCriticEvaluation> = {}): FiveModelPanelResult => ({
  grok: makeCriticEval(overrides),
  fable: makeCriticEval(overrides),
  astra: makeCriticEval(overrides),
  carbon: makeCriticEval(overrides),
  decision2: {
    voice1To5: 4.2,
    agency1To5: 4.6,
    score10Equiv: 8.47,
  },
});

const SAMPLE_AUDIT: All120AuditLike = {
  ranked120: [
    {
      id: 'base-021',
      deckRank: 120,
      powers: ['stealth', 'philosophy'],
      flatName: 'a stealthy philosopher',
      printName: 'a stealthy\nphilosopher',
      tier: 'consensus_iterate',
      minClearanceMm: 2.84,
      iterateVotesOutOf4: 4,
      deckComposite100: 14.2,
      meanPunch10: 4.1,
      meanAppeal10: 4.4,
      raw10: { grok: 4.2, fable: 4.0, astra: 4.5, carbon: 4.3, decision2: 4.6 },
      notes: {
        grok: 'Literal synonym restatement.',
        fable: 'Flat restatement of the two powers.',
        astra: 'Needs a real ironic twist.',
        carbon: 'Weak placeholder.',
      },
    },
    {
      id: 'base-098',
      deckRank: 12,
      powers: ['faith', 'command'],
      flatName: 'the maze pope',
      printName: 'the maze\npope',
      tier: 'top_classic',
      minClearanceMm: 4.12,
      iterateVotesOutOf4: 0,
      deckComposite100: 88.4,
      meanPunch10: 9.1,
      meanAppeal10: 9.2,
      raw10: { grok: 9.0, fable: 9.1, astra: 9.2, carbon: 9.0, decision2: 8.1 },
      notes: {
        grok: 'Iconic Labyrinth classic.',
        fable: 'Benchmark highbrow lore title.',
        astra: 'Instant table favorite.',
        carbon: 'Sharp canonical anchor.',
      },
    },
  ],
};

describe('customRoleEvaluator', () => {
  let distFieldPx: Float32Array;

  beforeAll(async () => {
    distFieldPx = await buildRoleHexDistanceFieldPx();
  });

  describe('resolveCustomRoleFormatting', () => {
    it('auto-wraps single-line custom role copy for positive Role Hexagon clearance', async () => {
      const formatted = await resolveCustomRoleFormatting(
        '  The Dean of Second Thoughts  ',
        distFieldPx,
      );
      expect(formatted.flatName).toBe('the dean of second thoughts');
      expect(formatted.preservedExplicitLineBreaks).toBe(false);
      expect(formatted.lineCount).toBeGreaterThanOrEqual(2);
      expect(formatted.minClearanceMm).toBeGreaterThanOrEqual(2.2);
    });

    it('preserves explicit multi-line breaks (both newline and literal \\n)', async () => {
      const fromNewlines = await resolveCustomRoleFormatting(
        'the dean\nof second\nthoughts',
        distFieldPx,
      );
      expect(fromNewlines.preservedExplicitLineBreaks).toBe(true);
      expect(fromNewlines.printName).toBe('the dean\nof second\nthoughts');
      expect(fromNewlines.flatName).toBe('the dean of second thoughts');
      expect(fromNewlines.minClearanceMm).toBeGreaterThan(2.0);

      const fromEscaped = await resolveCustomRoleFormatting(
        'the dean\\nof second\\nthoughts',
        distFieldPx,
      );
      expect(fromEscaped.preservedExplicitLineBreaks).toBe(true);
      expect(fromEscaped.printName).toBe('the dean\nof second\nthoughts');
    });

    it('handles single-word and hyphenated titles cleanly and rejects blank input', async () => {
      const singleWord = await resolveCustomRoleFormatting('cartographer', distFieldPx);
      expect(singleWord.lineCount).toBe(1);
      expect(singleWord.printName).toBe('cartographer');

      const hyphenated = await resolveCustomRoleFormatting(
        'a labyrinth-wide dead-end inspector',
        distFieldPx,
      );
      expect(hyphenated.flatName).toBe('a labyrinth-wide dead-end inspector');
      expect(hyphenated.printName.includes('- ')).toBe(false);

      await expect(resolveCustomRoleFormatting('   \n  ', distFieldPx)).rejects.toThrow(
        /cannot be empty/i,
      );
    });
  });

  describe('computeUnifiedSetFitScore100 & computePeerSetHarmonyPts', () => {
    it('ranks highbrow inhabitable roles above stem collisions, reused canon lore, inanimate props, and off-power CAH shock', () => {
      const raw10 = { grok: 8.7, fable: 8.5, astra: 8.8, carbon: 8.6, decision2: 7.6 };
      const cleanHarmony = computePeerSetHarmonyPts({
        candidateFlatName: 'the dean of second thoughts',
        candidateWorldLayer: 'life_navigation_metaphor',
        peerFlatNames: ['the adventure capitalist', 'a pacifist conquistador'],
      });
      const collidingHarmony = computePeerSetHarmonyPts({
        candidateFlatName: 'the pacifist dean of second conquistadors',
        candidateWorldLayer: 'life_navigation_metaphor',
        peerFlatNames: ['the adventure capitalist', 'a pacifist conquistador'],
      });
      expect(cleanHarmony).toBeGreaterThan(collidingHarmony);

      const cleanScore = computeUnifiedSetFitScore100({
        flatName: 'the dean of second thoughts',
        raw10,
        powers: ['stealth', 'philosophy'],
        inhabitableAgency10: 9.3,
        register: 'highbrow_intellectual_wit',
        worldLayer: 'life_navigation_metaphor',
        setHarmonyPts: cleanHarmony,
      });

      const collidingScore = computeUnifiedSetFitScore100({
        flatName: 'the pacifist dean of second conquistadors',
        raw10,
        powers: ['stealth', 'philosophy'],
        inhabitableAgency10: 9.3,
        register: 'highbrow_intellectual_wit',
        worldLayer: 'life_navigation_metaphor',
        setHarmonyPts: collidingHarmony,
      });

      const reusedCanonScore = computeUnifiedSetFitScore100({
        flatName: 'an l.l.u. hallball philosopher',
        raw10,
        powers: ['stealth', 'philosophy'],
        inhabitableAgency10: 9.3,
        register: 'highbrow_intellectual_wit',
        worldLayer: 'diegetic_labyrinth_lore',
        setHarmonyPts: cleanHarmony,
      });

      const inanimateScore = computeUnifiedSetFitScore100({
        flatName: 'an unmarked trapdoor hinge',
        raw10,
        powers: ['stealth', 'philosophy'],
        inhabitableAgency10: 2.0,
        ontology: 'mythic_creature_or_oddity',
        register: 'highbrow_intellectual_wit',
        worldLayer: 'life_navigation_metaphor',
        setHarmonyPts: cleanHarmony,
      });

      const lowAgencyCreatureScore = computeUnifiedSetFitScore100({
        flatName: 'a raccoon with a bookmark',
        raw10,
        powers: ['stealth', 'philosophy'],
        inhabitableAgency10: 4.5,
        ontology: 'mythic_creature_or_oddity',
        register: 'absurdist_mythic_play',
        worldLayer: 'universal_human_mosaic',
        setHarmonyPts: cleanHarmony,
      });

      const sentientMythicScore = computeUnifiedSetFitScore100({
        flatName: 'minotaur jackson',
        raw10,
        powers: ['brawn', 'gusto'],
        inhabitableAgency10: 9.1,
        ontology: 'mythic_creature_or_oddity',
        register: 'absurdist_mythic_play',
        worldLayer: 'diegetic_labyrinth_lore',
        isCanonicalOriginal: true,
        setHarmonyPts: 0,
      });

      const canonicalAnimalKeeperScore = computeUnifiedSetFitScore100({
        flatName: 'one lonely lab rat',
        raw10,
        powers: ['logic', 'stealth'],
        inhabitableAgency10: 4.2,
        ontology: 'mythic_creature_or_oddity',
        register: 'absurdist_mythic_play',
        worldLayer: 'diegetic_labyrinth_lore',
        isCanonicalOriginal: true,
        setHarmonyPts: 0,
      });

      const nonBoundarySubcultureScore = computeUnifiedSetFitScore100({
        flatName: 'a cross-dressing banker',
        raw10,
        powers: ['curiosity', 'greed'],
        inhabitableAgency10: 9.0,
        ontology: 'human_vocational_aspirational',
        register: 'transgressive_adult_boundary',
        worldLayer: 'universal_human_mosaic',
        isCanonicalOriginal: true,
        setHarmonyPts: 0,
      });

      expect(cleanScore).toBeGreaterThan(75);
      expect(cleanScore).toBeLessThan(100);
      expect(cleanScore).toBeGreaterThan(collidingScore);
      expect(cleanScore).toBeGreaterThan(reusedCanonScore);
      expect(cleanScore).toBeGreaterThan(lowAgencyCreatureScore);
      expect(lowAgencyCreatureScore).toBeGreaterThan(inanimateScore + 15);
      expect(sentientMythicScore).toBeGreaterThan(80);
      expect(canonicalAnimalKeeperScore).toBeGreaterThan(75);
      expect(nonBoundarySubcultureScore).toBeGreaterThan(80);

      const compactBadgeScore = computeUnifiedSetFitScore100({
        flatName: 'a first-class stowaway',
        raw10,
        powers: ['luck', 'stealth'],
        inhabitableAgency10: 9.0,
        plackettLuceLogWorth: 1.6,
      });
      const participialStoryScore = computeUnifiedSetFitScore100({
        flatName: 'a fugitive saved by a misspelling',
        raw10,
        powers: ['luck', 'stealth'],
        inhabitableAgency10: 9.0,
        plackettLuceLogWorth: -0.9,
      });
      const punParishClicheScore = computeUnifiedSetFitScore100({
        flatName: 'unlisted bailiff of fluke parish',
        raw10,
        powers: ['luck', 'stealth'],
        inhabitableAgency10: 9.0,
        plackettLuceLogWorth: -0.4,
      });
      expect(compactBadgeScore).toBeGreaterThan(participialStoryScore + 10);
      expect(compactBadgeScore).toBeGreaterThan(punParishClicheScore + 10);

      // 2-Human 60/40 PPI++ anti-slop verification: plain-spoken oxymorons & crisp "who" twists beat
      // sweaty literary puns, fake first-name vignettes, and academic SAT jargon even at equal critic scores
      const crispWhoWinner = computeUnifiedSetFitScore100({
        flatName: 'a sugar daddy who splits the check',
        raw10,
        powers: ['greed', 'lust'],
        inhabitableAgency10: 9.0,
        register: 'transgressive_adult_boundary',
        comedicDevice: 'self_detonating_oxymoron',
      });
      const fakeNameSlop = computeUnifiedSetFitScore100({
        flatName: 'lola, invoicing the moonlight',
        raw10,
        powers: ['greed', 'lust'],
        inhabitableAgency10: 9.0,
        register: 'transgressive_adult_boundary',
        comedicDevice: 'named_character_pathos',
      });
      const sweatyLiteraryPun = computeUnifiedSetFitScore100({
        flatName: 'oscar wildcatter',
        raw10,
        powers: ['greed', 'wit'],
        inhabitableAgency10: 9.0,
        register: 'highbrow_intellectual_wit',
        comedicDevice: 'lexical_blend_idiom_twist',
      });
      const satJargonSlop = computeUnifiedSetFitScore100({
        flatName: 'an armchair peripatetic',
        raw10,
        powers: ['curiosity', 'philosophy'],
        inhabitableAgency10: 9.0,
        register: 'highbrow_intellectual_wit',
        comedicDevice: 'self_detonating_oxymoron',
      });
      expect(crispWhoWinner).toBeGreaterThan(fakeNameSlop + 35);
      expect(crispWhoWinner).toBeGreaterThan(sweatyLiteraryPun + 20);
      expect(crispWhoWinner).toBeGreaterThan(satJargonSlop + 20);

      // Exercise canonical non-boundary clunker detector vs boundary exemption & AI warmth/bare-verb paths
      const flatNonBoundaryCanon = computeUnifiedSetFitScore100({
        flatName: 'a landscape photographer',
        raw10: { grok: 4.2, fable: 4.2, astra: 7.0, carbon: 6.0, decision2: 3.4 },
        powers: ['creativity', 'know-how'],
        inhabitableAgency10: 9.0,
        isCanonicalOriginal: true,
      });
      const boundaryCanonProtected = computeUnifiedSetFitScore100({
        flatName: 'a mischievous midget',
        raw10: { grok: 4.2, fable: 4.2, astra: 7.0, carbon: 6.0, decision2: 3.4 },
        powers: ['curiosity', 'lust'],
        inhabitableAgency10: 9.0,
        isCanonicalOriginal: true,
      });
      const bareVerbAi = computeUnifiedSetFitScore100({
        flatName: 'kept revising the map every tuesday morning',
        raw10,
        powers: ['logic', 'philosophy'],
        inhabitableAgency10: 8.5,
        register: 'aspirational_human_warmth',
        comedicDevice: 'deflating_qualifier',
      });
      const possessiveAi = computeUnifiedSetFitScore100({
        flatName: "the orgy's notary public",
        raw10,
        powers: ['deviance', 'logic'],
        inhabitableAgency10: 9.2,
        register: 'deadpan_meta_restraint',
        plackettLuceLogWorth: 1.5,
      });
      expect(boundaryCanonProtected).toBeGreaterThan(flatNonBoundaryCanon);
      expect(possessiveAi).toBeGreaterThan(bareVerbAi + 15);
    });
  });

  describe('upsertEvaluatedCustomOptionIntoPayload & schema parsers', () => {
    const initialWrPayload: WritersRoomPayloadLike = {
      studyId: 'test-study-v1',
      cards: [
        {
          id: 'base-021',
          deckRank: 120,
          powers: ['stealth', 'philosophy'],
          originalDeckComposite100: 14.2,
          recommendedOptionNumber: 2,
          options: [
            {
              optionNumber: 1,
              isOriginal: true,
              isCoordinateAscentOptimal: false,
              flatName: 'a stealthy philosopher',
              printName: 'a stealthy\nphilosopher',
              minClearanceMm: 2.84,
              composite100: 14.2,
              deltaVsOriginal100: 0,
            },
            {
              optionNumber: 2,
              isOriginal: false,
              isCoordinateAscentOptimal: true,
              flatName: 'a footnote ghostwriter',
              printName: 'a footnote\nghostwriter',
              minClearanceMm: 2.71,
              composite100: 84.5,
              deltaVsOriginal100: 70.3,
            },
          ],
          priorOptions: [
            {
              optionNumber: 7,
              isOriginal: false,
              isPriorSuggestion: true,
              flatName: 'the undercover stoic',
              printName: 'the undercover\nstoic',
              minClearanceMm: 2.6,
              composite100: 51.0,
              deltaVsOriginal100: 36.8,
            },
          ],
        },
      ],
      priorClinicCards: [],
    };

    it('round-trips JSON payload parsers cleanly without stripping loose study fields', () => {
      const wrParsed = parseWritersRoomPayload(JSON.stringify(initialWrPayload));
      const auditParsed = parseAll120Audit(JSON.stringify(SAMPLE_AUDIT));
      expect(wrParsed.studyId).toBe('test-study-v1');
      expect(auditParsed.ranked120.length).toBe(2);
    });

    it('inserts a custom option on a Writers Room 32 card without mutating input or shifting optionNumbers', async () => {
      const formatted = await resolveCustomRoleFormatting(
        'the dean of second thoughts',
        distFieldPx,
      );
      const snapshotBefore = JSON.stringify(initialWrPayload);

      const { updatedPayload, savedOption, updatedCard } = upsertEvaluatedCustomOptionIntoPayload({
        wrPayload: initialWrPayload,
        all120Audit: SAMPLE_AUDIT,
        cardId: 'base-021',
        formatted,
        panel: makePanel({ labyrinthWit10: 9.2, deckFitAndAppeal10: 9.0 }),
      });

      expect(JSON.stringify(initialWrPayload)).toBe(snapshotBefore);
      expect(savedOption.optionNumber).toBe(8);
      expect(savedOption.isUserCustom).toBe(true);
      expect(savedOption.deltaVsOriginal100).toBeCloseTo(savedOption.composite100 - 14.2, 2);

      const opts = updatedCard.options;
      expect(opts[0]?.optionNumber).toBe(1);
      expect(opts.slice(1).map((o) => o.composite100 ?? 0)).toEqual(
        opts
          .slice(1)
          .map((o) => o.composite100 ?? 0)
          .toSorted((a, b) => b - a),
      );

      const reformatted = await resolveCustomRoleFormatting(
        'the dean\nof second\nthoughts',
        distFieldPx,
      );
      const second = upsertEvaluatedCustomOptionIntoPayload({
        wrPayload: updatedPayload,
        all120Audit: SAMPLE_AUDIT,
        cardId: 'base-021',
        formatted: reformatted,
        panel: makePanel({ labyrinthWit10: 9.2, deckFitAndAppeal10: 9.0 }),
      });
      expect(second.savedOption.optionNumber).toBe(8);
      expect(second.updatedCard.options.length).toBe(3);
      expect(second.savedOption.printName).toBe('the dean\nof second\nthoughts');
    });

    it('supports evaluating custom roles on any of the remaining 88 keeper cards via priorClinicCards', async () => {
      const formatted = await resolveCustomRoleFormatting('the cardinal of shortcuts', distFieldPx);
      const { updatedPayload, savedOption } = upsertEvaluatedCustomOptionIntoPayload({
        wrPayload: initialWrPayload,
        all120Audit: SAMPLE_AUDIT,
        cardId: 'base-098',
        formatted,
        panel: makePanel(),
      });

      expect(updatedPayload.cards.length).toBe(1);
      expect(updatedPayload.priorClinicCards?.length).toBe(1);
      expect(savedOption.optionNumber).toBe(2);
      const keeperEntry = updatedPayload.priorClinicCards?.[0];
      expect(keeperEntry?.id).toBe('base-098');
      expect(keeperEntry?.options[0]?.isOriginal).toBe(true);
      expect(keeperEntry?.options[1]?.optionNumber).toBe(2);
    });
  });

  describe('evaluateSingleRoleAcross5ModelsLive & writeJsonAtomically', () => {
    it('aggregates all 5 evaluators through injected adapters with zero power-rule blurb leakage', async () => {
      const criticJson = JSON.stringify(makeCriticEval());
      const capturedPrompts: string[] = [];
      const panel = await evaluateSingleRoleAcross5ModelsLive({
        powers: ['stealth', 'philosophy'],
        flatName: 'the dean of second thoughts',
        deps: {
          existsSyncFn: () => true,
          mkdtempSyncFn: () => '/tmp/mock-astra-dir',
          writeFileSyncFn: () => undefined,
          readFileSyncFn: () => criticJson,
          rmSyncFn: () => undefined,
          runProcessFn: async (_cmd, args, label) => {
            capturedPrompts.push(args.join(' '));
            if (label === 'op_read_gemini_key' || label === 'op_read_anthropic_key') {
              return 'mock-key\n';
            }
            if (label === 'custom_role_grok') {
              return JSON.stringify({
                structured_output: makeCriticEval({ labyrinthWit10: 8.9 }),
              });
            }
            return '';
          },
          fetchFn: async (input: string | URL | Request, init?: RequestInit) => {
            if (typeof init?.body === 'string') capturedPrompts.push(init.body);
            const url =
              typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
            if (url.includes('api.anthropic.com/v1/messages')) {
              return new Response(
                JSON.stringify({
                  content: [
                    {
                      type: 'text',
                      text: JSON.stringify(
                        makeCriticEval({
                          labyrinthWit10: 8.5,
                          humanDomainSecondary: 'academia_letters',
                        }),
                      ),
                    },
                  ],
                }),
                { status: 200, headers: { 'Content-Type': 'application/json' } },
              );
            }
            if (url.includes(':generateContent')) {
              return new Response(
                JSON.stringify({
                  candidates: [{ content: { parts: [{ text: criticJson }] } }],
                }),
                { status: 200, headers: { 'Content-Type': 'application/json' } },
              );
            }
            return new Response(
              JSON.stringify({
                answers: {
                  labyrinth_highbrow_wit: {
                    probabilities: { '0': 0.02, '1': 0.05, '2': 0.18, '3': 0.5, '4': 0.25 },
                  },
                  inhabitable_human_agency: {
                    probabilities: { '0': 0.01, '1': 0.02, '2': 0.1, '3': 0.37, '4': 0.5 },
                  },
                },
              }),
              { status: 200, headers: { 'Content-Type': 'application/json' } },
            );
          },
        },
      });

      const allPromptText = capturedPrompts.join('\n').toLowerCase();
      for (const forbiddenRuleBlurb of [
        'choose goal',
        'take shortcut',
        'swap cards',
        'remove card',
        'replace card',
        'replace hand',
        'rotate card',
        'move card',
        'move other',
        'reorient other',
        'reorient self',
        'use goal power',
        'use hand power',
        'use maze power',
        'play again',
        'move again',
      ]) {
        expect(allPromptText).not.toContain(forbiddenRuleBlurb);
      }

      expect(panel.grok.labyrinthWit10).toBe(8.9);
      expect(panel.fable.labyrinthWit10).toBe(8.5);
      expect(panel.astra.ontology).toBe('human_vocational_aspirational');
      expect(panel.carbon.ontology).toBe('human_vocational_aspirational');
      expect(panel.decision2.score10Equiv).toBeGreaterThan(7.5);
    });

    it('writes JSON atomically via temp-file rename', () => {
      const td = fs.mkdtempSync(path.join(os.tmpdir(), 'll-atomic-write-test-'));
      try {
        const target = path.join(td, 'sample.json');
        writeJsonAtomically(target, { ok: true, count: 42 });
        const raw: unknown = JSON.parse(fs.readFileSync(target, 'utf8'));
        expect(raw).toEqual({ ok: true, count: 42 });
      } finally {
        fs.rmSync(td, { recursive: true, force: true });
      }
    });
  });
});
