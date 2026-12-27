import fs from 'node:fs';
import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import type {
  All120AuditLike,
  FiveModelPanelResult,
  FormattedCustomRoleText,
  SingleCriticEvaluation,
  WritersRoomPayloadLike,
} from './customRoleEvaluator';
import {
  assertZeroRuleBlurbs,
  buildQueuedWriterPodPrompt,
  FORBIDDEN_RULE_BLURBS,
  interleaveSeedsAcrossWriters,
  parseWriterPitchOutput,
  refreshWorkingBaselineAuditTopIdeas,
  runQueuedRoleIdeaGeneration,
  selectDiverseValidCandidatesForCards,
  upsertBatchGeneratedOptionsIntoPayload,
} from './queuedRoleGenerator';

function makeCriticEval(
  wit10: number,
  appeal10: number,
  note = 'Sharp character image.',
): SingleCriticEvaluation {
  return {
    note,
    labyrinthWit10: wit10,
    deckFitAndAppeal10: appeal10,
    inhabitableAgency10: 9.2,
    ontology: 'human_vocational_aspirational',
    worldLayer: 'diegetic_labyrinth_lore',
    register: 'highbrow_intellectual_wit',
    humanDomain: 'civic_politics_law',
    comedicDevice: 'lexical_blend_idiom_twist',
  };
}

function makePanel(score10 = 8.6): FiveModelPanelResult {
  return {
    grok: makeCriticEval(score10, score10, 'Grok punchy note.'),
    fable: makeCriticEval(score10, score10, 'Fable punchy note.'),
    astra: makeCriticEval(score10, score10, 'Astra punchy note.'),
    carbon: makeCriticEval(score10, score10, 'Carbon punchy note.'),
    decision2: {
      voice1To5: 4.2,
      agency1To5: 4.8,
      score10Equiv: 8.2,
    },
  };
}

const fakeFormat = async (rawLine: string): Promise<FormattedCustomRoleText> => ({
  flatName: rawLine,
  printName: rawLine.replace(' ', '\n'),
  minClearanceMm: rawLine.includes('too-wide-overflow') ? 1.4 : 4.2,
  lineCount: 2,
  preservedExplicitLineBreaks: false,
});

const MinItemsSchema = v.looseObject({
  properties: v.looseObject({
    evaluations: v.looseObject({
      minItems: v.number(),
    }),
  }),
});

const MockGeminiBodySchema = v.looseObject({
  contents: v.array(
    v.looseObject({
      parts: v.array(v.looseObject({ text: v.string() })),
    }),
  ),
  generationConfig: v.optional(
    v.looseObject({
      responseMimeType: v.optional(v.string()),
    }),
  ),
});

const MockAnthropicBodySchema = v.looseObject({
  messages: v.array(v.looseObject({ content: v.string() })),
  output_config: v.optional(v.looseObject({ format: v.optional(v.unknown()) })),
});

const MockOptionWithRaw10Schema = v.looseObject({
  raw10: v.object({
    grok: v.number(),
  }),
});

const MockBottom15EnvelopeSchema = v.looseObject({
  bottom15Overall: v.array(
    v.looseObject({
      cardId: v.string(),
      topIdeas: v.array(
        v.object({
          flatName: v.string(),
          score: v.number(),
        }),
      ),
    }),
  ),
});

const fakeRunProcess = async (
  cmd: string,
  args: readonly string[],
  label: string,
): Promise<string> => {
  if (label.startsWith('pod_')) {
    if (cmd === 'codex') {
      const outIdx = args.indexOf('-o');
      const outFile = args[outIdx + 1]!;
      fs.writeFileSync(
        outFile,
        '=== base-009 ===\n1. [COMPACT_BADGE] a peer-reviewed daydreamer\n2. [DEADPAN_UNDERSTATEMENT] a quiet know-it-all\n',
      );
      return '';
    }
    return '=== base-009 ===\n1. [BEHAVIORAL_TWIST] a skeptic with a ouija board\n';
  }

  if (label === 'op_read_gemini_key' || label === 'op_read_anthropic_key') {
    return 'mock-key\n';
  }

  // Batch evaluation calls
  if (label.startsWith('qgen_grok_')) {
    // Simulate upstream WAF error on Grok to test parallel binary split + peer-critic imputation!
    throw new Error('HTTP 403 Forbidden WAF');
  }
  const outIdx = args.indexOf('-o');
  const outFile = args[outIdx + 1]!;
  const schemaIdx = args.indexOf('--output-schema');
  const schemaFile = args[schemaIdx + 1]!;
  const schemaObj = v.parse(MinItemsSchema, JSON.parse(fs.readFileSync(schemaFile, 'utf8')));
  const count = schemaObj.properties.evaluations.minItems;
  const evaluations = Array.from({ length: count }, (_, idx) => ({
    evalKey: `k${String(idx + 1)}`,
    ...makeCriticEval(8.7, 8.5, 'Astra batch eval.'),
  }));
  fs.writeFileSync(outFile, JSON.stringify({ evaluations }));
  return '';
};

const fakeFetch: typeof fetch = async (input, init) => {
  const url =
    typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
  if (url.includes('api.anthropic.com/v1/messages')) {
    const rawBody = typeof init?.body === 'string' ? init.body : '{}';
    const bodyObj = v.parse(MockAnthropicBodySchema, JSON.parse(rawBody));
    if (bodyObj.output_config) {
      const promptText = bodyObj.messages[0]!.content;
      const keys = [...promptText.matchAll(/\[(k\d+)\]/g)].map((m) => m[1]!);
      const evaluations = keys.map((k) => ({
        evalKey: k,
        ...makeCriticEval(8.5, 8.4, 'Fable Anthropic API batch eval.'),
      }));
      return new Response(
        JSON.stringify({
          content: [{ type: 'text', text: JSON.stringify({ evaluations }) }],
        }),
        { status: 200 },
      );
    }
    return new Response(
      JSON.stringify({
        content: [
          {
            type: 'text',
            text: '=== base-009 ===\n1. [DIEGETIC_LABYRINTH] the cul-de-sac ombudsman\n',
          },
        ],
      }),
      { status: 200 },
    );
  }
  if (url.includes('gemini-4-carbon')) {
    const rawBody = typeof init?.body === 'string' ? init.body : '{}';
    const bodyObj = v.parse(MockGeminiBodySchema, JSON.parse(rawBody));
    if (bodyObj.generationConfig?.responseMimeType === 'application/json') {
      const promptText = bodyObj.contents[0]!.parts[0]!.text;
      const keys = [...promptText.matchAll(/\[(k\d+)\]/g)].map((m) => m[1]!);
      const evaluations = keys.map((k) => ({
        evalKey: k,
        ...makeCriticEval(8.8, 8.6, 'Carbon batch eval.'),
      }));
      return new Response(
        JSON.stringify({
          candidates: [{ content: { parts: [{ text: JSON.stringify({ evaluations }) }] } }],
        }),
        { status: 200 },
      );
    }
    return new Response(
      JSON.stringify({
        candidates: [
          {
            content: {
              parts: [
                {
                  text: '=== base-009 ===\n1. [HUMAN_MOSAIC] the keyhole metaphysician\n',
                },
              ],
            },
          },
        ],
      }),
      { status: 200 },
    );
  }
  // gemini-decision-2
  return new Response(
    JSON.stringify({
      answers: {
        labyrinth_highbrow_wit: {
          probabilities: { '0': 0, '1': 0.05, '2': 0.15, '3': 0.5, '4': 0.3 },
        },
        inhabitable_human_agency: {
          probabilities: { '0': 0, '1': 0, '2': 0.05, '3': 0.25, '4': 0.7 },
        },
      },
    }),
    { status: 200 },
  );
};

const SAMPLE_AUDIT: All120AuditLike = {
  ranked120: [
    {
      id: 'base-009',
      deckRank: 118,
      powers: ['curiosity', 'philosophy'],
      flatName: 'an esoteric character',
      printName: 'an esoteric\ncharacter',
      tier: 'consensus_iterate',
      minClearanceMm: 4.1,
      iterateVotesOutOf4: 4,
      deckComposite100: 18.5,
      meanPunch10: 4.8,
      meanAppeal10: 5.0,
      raw10: { grok: 5.0, fable: 4.8, astra: 5.2, carbon: 5.1, decision2: 4.5 },
      notes: { grok: 'Flat.', fable: 'Thin.', astra: 'Generic.', carbon: 'Vague.' },
    },
    {
      id: 'base-057',
      deckRank: 31,
      powers: ['curiosity', 'greed'],
      flatName: 'a cross-dressing banker',
      printName: 'a cross-\ndressing\nbanker',
      tier: 'solid_keeper',
      minClearanceMm: 4.4,
      iterateVotesOutOf4: 0,
      deckComposite100: 73.29,
      meanPunch10: 7.5,
      meanAppeal10: 7.4,
      ontology: 'human_vocational_aspirational',
      humanDomain: 'commerce_hustle',
      humanDomainSecondary: 'romance_subculture',
      softShares: {
        humanDomain: { commerce_hustle: 0.7, romance_subculture: 0.3 },
      },
      raw10: { grok: 7.1, fable: 6.0, astra: 7.3, carbon: 7.9, decision2: 7.0 },
      notes: { grok: 'Vivid.', fable: 'Clear.', astra: 'Sharp.', carbon: 'Wry.' },
    },
  ],
};

describe('queuedRoleGenerator', () => {
  describe('buildQueuedWriterPodPrompt & assertZeroRuleBlurbs', () => {
    it('embeds inline elastic attribute spectrum glosses, pan-humanist framing, and leaks zero rule blurbs', () => {
      const prompt = buildQueuedWriterPodPrompt({
        podLabel: 'pod_1_fable',
        activeDeckFlats: ['minotaur jackson', 'the maze pope'],
        podSpecs: [
          {
            cardId: 'base-009',
            powers: ['curiosity', 'philosophy'],
            currentActiveFlatName: 'an esoteric character',
            existingOptionFlats: ['an esoteric character', 'socrates with binoculars'],
            deficitHumanDomains: ['civic_politics_law', 'athletics_exploration'],
            deficitRegisters: ['wry_institutional_civic_satire'],
            deficitWorldLayers: ['diegetic_labyrinth_lore', 'life_navigation_metaphor'],
          },
        ],
      });

      expect(prompt).toContain('Pan-Humanist Humor');
      expect(prompt).toContain('CURIOSITY');
      expect(prompt).toContain('PHILOSOPHY');
      expect(prompt).toContain('socrates with binoculars');
      expect(prompt).toContain('world-layers [diegetic_labyrinth_lore, life_navigation_metaphor]');
      expect(prompt).toContain('[DIEGETIC_LABYRINTH]');
      expect(prompt).toContain('[MAZE_CULTURE_OR_METAPHOR]');
      expect(() => assertZeroRuleBlurbs(prompt, 'test')).not.toThrow();
      for (const blurb of FORBIDDEN_RULE_BLURBS) {
        expect(prompt.toLowerCase()).not.toContain(blurb);
      }
      expect(() => assertZeroRuleBlurbs('please choose goal on turn 2', 'bad')).toThrow(
        /choose goal/,
      );
    });
  });

  describe('parseWriterPitchOutput & interleaveSeedsAcrossWriters', () => {
    it('parses both === base-XXX === and ### base-XXX blocks, strips quotes/dashes, and round-robins across writers', () => {
      const rawFable = `
=== base-009 ===
SCRATCHPAD: Combine nosy investigation with existential metaphysics.
1. [DIEGETIC_LABYRINTH] "the ombudsman of cul-de-sac parish" — unites civic inquiry & philosophy
2. [HIGHBROW_WIT] peeping aristotle
`;
      const rawAstra = `
### base-009 · curiosity + philosophy
- **[LIFE_PATH_METAPHOR]**: a detective investigating his own motive (blends both attributes)
- **[MAZE_CULTURE_OR_METAPHOR]**: warm-up comic for "dead ends live" — maze broadcast satire
`;
      const fableSeeds = parseWriterPitchOutput(rawFable, ['base-009'], 'fable-5.2');
      const astraSeeds = parseWriterPitchOutput(rawAstra, ['base-009'], 'astra-6.3');

      expect(fableSeeds).toEqual([
        {
          cardId: 'base-009',
          writer: 'fable-5.2',
          slotTag: 'DIEGETIC_LABYRINTH',
          rawLine: 'the ombudsman of cul-de-sac parish',
        },
        {
          cardId: 'base-009',
          writer: 'fable-5.2',
          slotTag: 'HIGHBROW_WIT',
          rawLine: 'peeping aristotle',
        },
      ]);
      expect(astraSeeds).toEqual([
        {
          cardId: 'base-009',
          writer: 'astra-6.3',
          slotTag: 'LIFE_PATH_METAPHOR',
          rawLine: 'a detective investigating his own motive',
        },
        {
          cardId: 'base-009',
          writer: 'astra-6.3',
          slotTag: 'MAZE_CULTURE_OR_METAPHOR',
          rawLine: 'warm-up comic for "dead ends live"',
        },
      ]);

      const interleaved = interleaveSeedsAcrossWriters([...fableSeeds, ...astraSeeds.slice(0, 1)]);
      expect(interleaved.map((s) => s.writer)).toEqual(['fable-5.2', 'astra-6.3', 'fable-5.2']);
    });
  });

  describe('selectDiverseValidCandidatesForCards', () => {
    it('filters structural bans, enforces >= 2.2mm clearance, deduplicates active/existing roles, and round-robins writers', async () => {
      const selected = await selectDiverseValidCandidatesForCards({
        cardIds: ['base-009'],
        powersByCardId: new Map([['base-009', ['curiosity', 'philosophy']]]),
        activeDeckFlats: new Set(['an esoteric character', 'a cross-dressing banker']),
        existingFlatsByCardId: new Map([
          ['base-009', new Set(['an esoteric character', 'already pitched title'])],
        ]),
        ideasPerCard: 3,
        formatFn: fakeFormat,
        rawSeeds: [
          // Structural bans (reused L.L.U. or card mechanic) -> rejected
          {
            cardId: 'base-009',
            writer: 'fable-5.2',
            slotTag: 'DIEGETIC_LABYRINTH',
            rawLine: 'dean of l.l.u. philosophy',
          },
          {
            cardId: 'base-009',
            writer: 'grok-4.7',
            slotTag: 'HIGHBROW_WIT',
            rawLine: 'the extra card counter',
          },
          // Existing duplicate -> rejected
          {
            cardId: 'base-009',
            writer: 'astra-6.3',
            slotTag: 'HIGHBROW_WIT',
            rawLine: 'already pitched title',
          },
          // Clearance < 2.2mm -> rejected
          {
            cardId: 'base-009',
            writer: 'carbon-4.0',
            slotTag: 'HUMAN_MOSAIC',
            rawLine: 'a too-wide-overflow metaphysician',
          },
          // Valid across 3 distinct writers
          {
            cardId: 'base-009',
            writer: 'fable-5.2',
            slotTag: 'HIGHBROW_WIT',
            rawLine: 'peeping aristotle',
          },
          {
            cardId: 'base-009',
            writer: 'astra-6.3',
            slotTag: 'LIFE_PATH_METAPHOR',
            rawLine: 'the question-mark surveyor',
          },
          {
            cardId: 'base-009',
            writer: 'grok-4.7',
            slotTag: 'CHARACTER_MINIATURE',
            rawLine: 'nosy spinoza',
          },
        ],
      });

      expect(selected).toHaveLength(3);
      expect(selected.map((c) => c.formatted.flatName)).toEqual([
        'peeping aristotle',
        'the question-mark surveyor',
        'nosy spinoza',
      ]);
      expect(selected.map((c) => c.authorModel)).toEqual(['fable-5.2', 'astra-6.3', 'grok-4.7']);
    });

    it('enforces 1-per-slot mechanism diversity and accepted-writer round-robin across 6 pitch slots', async () => {
      const selected = await selectDiverseValidCandidatesForCards({
        cardIds: ['base-009'],
        powersByCardId: new Map([['base-009', ['curiosity', 'philosophy']]]),
        activeDeckFlats: new Set(),
        existingFlatsByCardId: new Map(),
        ideasPerCard: 6,
        formatFn: fakeFormat,
        rawSeeds: [
          {
            cardId: 'base-009',
            writer: 'fable-5.2',
            slotTag: 'COMPACT_BADGE',
            rawLine: 'a peer-reviewed mystic',
          },
          {
            cardId: 'base-009',
            writer: 'fable-5.2',
            slotTag: 'BEHAVIORAL_TWIST',
            rawLine: 'a coroner with follow-ups',
          },
          {
            cardId: 'base-009',
            writer: 'fable-5.2',
            slotTag: 'DIEGETIC_LABYRINTH',
            rawLine: 'curator of dead-end museum',
          },
          {
            cardId: 'base-009',
            writer: 'astra-6.3',
            slotTag: 'COMPACT_BADGE',
            rawLine: 'an empirical fortune-teller',
          },
          {
            cardId: 'base-009',
            writer: 'astra-6.3',
            slotTag: 'BEHAVIORAL_TWIST',
            rawLine: 'a monk with binoculars',
          },
          {
            cardId: 'base-009',
            writer: 'astra-6.3',
            slotTag: 'MAZE_CULTURE_OR_METAPHOR',
            rawLine: 'host of wrong-turn radio',
          },
          {
            cardId: 'base-009',
            writer: 'grok-4.7',
            slotTag: 'CONCEPTUAL_OXYMORON',
            rawLine: 'an optimistic fatalist',
          },
          {
            cardId: 'base-009',
            writer: 'carbon-4.0',
            slotTag: 'DEADPAN_UNDERSTATEMENT',
            rawLine: 'a skeptic, still checking',
          },
        ],
      });

      expect(selected).toHaveLength(6);
      const mechanisms = new Set(selected.map((c) => c.mechanism));
      expect(mechanisms.has('diegetic_labyrinth')).toBe(true);
      expect(mechanisms.has('maze_culture_or_metaphor')).toBe(true);
      expect(mechanisms.size).toBe(6);
    });
  });

  describe('upsertBatchGeneratedOptionsIntoPayload & refreshWorkingBaselineAuditTopIdeas', () => {
    it('preserves studyId and all existing optionNumbers while promoting keeper cards into writersRoom.cards', () => {
      const initialWr: WritersRoomPayloadLike = {
        studyId: 'role-writers-room-32-v3.0-rule-blind-attributes',
        cards: [
          {
            id: 'base-009',
            deckRank: 118,
            originalDeckComposite100: 18.5,
            options: [
              {
                optionNumber: 1,
                isOriginal: true,
                flatName: 'an esoteric character',
                printName: 'an esoteric\ncharacter',
                composite100: 18.5,
              },
              {
                optionNumber: 9,
                isOriginal: false,
                flatName: 'existing option nine',
                printName: 'existing\noption nine',
                composite100: 71.0,
              },
            ],
            priorOptions: [
              {
                optionNumber: 4,
                isOriginal: false,
                isPriorSuggestion: true,
                flatName: 'folded option four',
                printName: 'folded\noption four',
                composite100: 60.0,
              },
            ],
          },
        ],
        priorClinicCards: [
          {
            id: 'base-057',
            deckRank: 31,
            originalDeckComposite100: 73.29,
            options: [
              {
                optionNumber: 1,
                isOriginal: true,
                flatName: 'a cross-dressing banker',
                printName: 'a cross-\ndressing\nbanker',
                composite100: 73.29,
              },
              {
                optionNumber: 2,
                isOriginal: false,
                isUserCustom: true,
                flatName: 'custom user option',
                printName: 'custom\nuser option',
                composite100: 76.0,
              },
            ],
          },
        ],
      };

      const { updatedPayload, addedByCard } = upsertBatchGeneratedOptionsIntoPayload({
        wrPayload: initialWr,
        all120Audit: SAMPLE_AUDIT,
        evaluatedCandidates: [
          {
            candidate: {
              cardId: 'base-009',
              powers: ['curiosity', 'philosophy'],
              authorModel: 'fable-5.2',
              mechanism: 'conceptual_oxymoron',
              formatted: {
                flatName: 'a peer-reviewed daydreamer',
                printName: 'a peer-\nreviewed\ndaydreamer',
                minClearanceMm: 4.8,
                lineCount: 3,
                preservedExplicitLineBreaks: false,
              },
            },
            panel: makePanel(9.0),
          },
          {
            candidate: {
              cardId: 'base-057',
              powers: ['curiosity', 'greed'],
              authorModel: 'astra-6.3',
              mechanism: 'human_mosaic',
              formatted: {
                flatName: 'an investigative pawnbroker',
                printName: 'an investigative\npawnbroker',
                minClearanceMm: 3.9,
                lineCount: 2,
                preservedExplicitLineBreaks: false,
              },
            },
            panel: makePanel(8.9),
          },
        ],
      });

      expect(updatedPayload.studyId).toBe('role-writers-room-32-v3.0-rule-blind-attributes');
      expect(addedByCard).toEqual({ 'base-009': 1, 'base-057': 1 });

      const c009 = updatedPayload.cards.find((c) => c.id === 'base-009')!;
      expect(c009.options.find((o) => o.flatName === 'existing option nine')?.optionNumber).toBe(9);
      expect(
        c009.priorOptions?.find((o) => o.flatName === 'folded option four')?.optionNumber,
      ).toBe(4);
      const new009 = c009.options.find((o) => o.flatName === 'a peer-reviewed daydreamer')!;
      expect(new009.optionNumber).toBe(10); // max(1, 9, 4) + 1
      expect(new009.isUserCustom).toBe(false);

      // base-057 promoted into cards and removed from priorClinicCards while preserving custom user option #2
      const c057 = updatedPayload.cards.find((c) => c.id === 'base-057')!;
      expect(c057).toBeDefined();
      expect(updatedPayload.priorClinicCards).toHaveLength(0);
      expect(c057.options.find((o) => o.flatName === 'custom user option')?.optionNumber).toBe(2);
      expect(
        c057.options.find((o) => o.flatName === 'an investigative pawnbroker')?.optionNumber,
      ).toBe(3);

      const refreshedWb = refreshWorkingBaselineAuditTopIdeas(
        {
          bottom15Overall: [
            { cardId: 'base-009', flatName: 'an esoteric character', topIdeas: [] },
          ],
        },
        updatedPayload,
      );
      const b15 = v.parse(MockBottom15EnvelopeSchema, refreshedWb).bottom15Overall;
      expect(b15[0]!.topIdeas[0]!.flatName).toBe('a peer-reviewed daydreamer');
    });
  });

  describe('runQueuedRoleIdeaGeneration (end-to-end with injected mocks)', () => {
    it('orchestrates 4 writers + 5 evaluators in parallel, imputes WAF blocks cleanly, and emits progress ticks', async () => {
      const progressPhases: string[] = [];
      const fakeDistField = new Float32Array(320 * 320).fill(35);

      const res = await runQueuedRoleIdeaGeneration({
        request: {
          jobId: 'qgen-test-1',
          cardIds: ['base-009'],
          ideasPerCard: 4,
        },
        wrPayload: {
          studyId: 'role-writers-room-32-v3.0-rule-blind-attributes',
          cards: [],
          priorClinicCards: [],
        },
        all120Audit: SAMPLE_AUDIT,
        onProgress: (p) => progressPhases.push(p.phase),
        deps: {
          runProcessFn: fakeRunProcess,
          fetchFn: fakeFetch,
          distFieldPx: fakeDistField,
          geminiApiKey: 'fake-key',
          retryDelayMs: 0,
        },
      });

      expect(res.cardsUpdated).toBe(1);
      expect(res.ideasAddedTotal).toBe(4);
      expect(progressPhases).toContain('pitching');
      expect(progressPhases).toContain('formatting');
      expect(progressPhases).toContain('scoring');
      expect(progressPhases.at(-1)).toBe('done');

      const c009 = res.updatedPayload.cards.find((c) => c.id === 'base-009')!;
      expect(c009.options).toHaveLength(5); // 1 Original + 4 newly generated
      // Verify Grok WAF sentinel (-1) was cleanly imputed from peer critics (~8.6) rather than docking the card!
      const topNew = v.parse(MockOptionWithRaw10Schema, c009.options[1]);
      expect(topNew.raw10.grok).toBeGreaterThan(8.0);
    });
  });
});
