import { createRoot, flush } from 'solid-js';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { RoleStudioPayload } from '~/lib/client/api';
import type { RoleDeckHealthPayload } from '~/lib/domain/roleHealth';

const evaluateRoleDeckHealthMock = vi.fn();

vi.mock('~/lib/client/api', () => ({
  evaluateRoleDeckHealth: (...args: unknown[]) => evaluateRoleDeckHealthMock(...args),
}));

import {
  buildRoleDimensionDropdownOptions,
  buildRoleExportPayload,
  compareRolesBySortKey,
  formatSlug,
  ontologyBadgeLabel,
  ontologyBadgeTone,
  resolveActiveDimensionTags,
  resolveActiveRoleOption,
  resolveActiveRoleText,
  resolveIsRoleCardEdited,
  useRoleStudioWorkingSet,
  type RoleItem,
  type WritersRoomCard,
  type WritersRoomOption,
} from './roleStudioState';

function makeRole(overrides: Partial<RoleItem> = {}): RoleItem {
  return {
    deckRank: 12,
    id: 'R012',
    blindCode: 'B12',
    powers: ['logic', 'creativity'],
    flatName: 'labyrinth architect',
    printName: 'labyrinth\narchitect',
    tier: 'solid_keeper',
    minClearanceMm: 2.6,
    wasInInitial18Clinic: false,
    iterateVotesOutOf4: 1,
    iterateVoters: ['grok'],
    deckComposite100: 78.5,
    meanRaw10: 7.8,
    meanPunch10: 7.6,
    meanAppeal10: 8.1,
    raw10: { grok: 7.5, fable: 8.0, astra: 7.7, carbon: 7.9, decision2: 8.1 },
    punch10: { grok: 7.4, fable: 7.8, astra: 7.5, carbon: 7.7, decision2: 7.8 },
    appeal10: { grok: 8.0, fable: 8.2, astra: 8.1, carbon: 8.0, decision2: 8.2 },
    notes: { grok: 'Crisp.' },
    ontology: 'human_vocational_aspirational',
    ontologySecondary: 'human_relational_persona',
    worldLayer: 'real_world_grounded',
    worldLayerSecondary: null,
    register: 'dry_wry',
    humanDomain: 'craft_making',
    humanDomainSecondary: 'academics_science',
    comedicDevice: 'deadpan_mismatch',
    ...overrides,
  };
}

function makeOption(overrides: Partial<WritersRoomOption> = {}): WritersRoomOption {
  return {
    optionNumber: 1,
    isOriginal: true,
    flatName: 'labyrinth architect',
    printName: 'labyrinth\narchitect',
    composite100: 78.5,
    ...overrides,
  };
}

describe('roleStudioState', () => {
  afterEach(() => {
    evaluateRoleDeckHealthMock.mockReset();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('formats slugs and resolves ontology badge labels and tones', () => {
    expect(formatSlug(undefined)).toBe('');
    expect(formatSlug('worldLayer_oddity')).toBe('world layer oddity');
    expect(ontologyBadgeTone('mythic_creature_or_oddity')).toBe('accent');
    expect(ontologyBadgeTone('human_vocational_aspirational')).toBe('neutral');
    expect(ontologyBadgeLabel('mythic_creature_or_oddity')).toBe('Oddity');
    expect(ontologyBadgeLabel('custom_archetype')).toBe('custom archetype');
  });

  it('resolves active role option prioritizing flatName, then optionNumber, then original fallback', () => {
    const optOrig = makeOption({ optionNumber: 1, isOriginal: true, flatName: 'Original Name' });
    const optAlt = makeOption({
      optionNumber: 2,
      isOriginal: false,
      flatName: 'Clockwork Scribe',
      printName: 'clockwork\nscribe',
    });
    const priorOpt = makeOption({
      optionNumber: 9,
      isOriginal: false,
      flatName: 'Prior Pick',
      printName: 'prior\npick',
      isPriorSuggestion: true,
    });
    const entry: WritersRoomCard = {
      id: 'R012',
      options: [optOrig, optAlt],
      priorOptions: [priorOpt],
    };

    expect(resolveActiveRoleOption('R012', undefined, {}, {})).toBeNull();
    expect(resolveActiveRoleOption('R012', { id: 'R012', options: [] }, {}, {})).toBeNull();
    // flatName beats optionNumber (case-insensitive trimmed match)
    expect(resolveActiveRoleOption('R012', entry, { R012: 2 }, { R012: '  prior pick ' })).toBe(
      priorOpt,
    );
    // optionNumber when flatName misses
    expect(resolveActiveRoleOption('R012', entry, { R012: 2 }, { R012: 'missing' })).toBe(optAlt);
    // Original fallback when neither chosen
    expect(resolveActiveRoleOption('R012', entry, {}, {})).toBe(optOrig);
    // Non-original fallback to optionNumber 1 or first element
    const noOrig: WritersRoomCard = {
      id: 'R012',
      options: [makeOption({ optionNumber: 4, isOriginal: false, flatName: 'Fourth' })],
    };
    expect(resolveActiveRoleOption('R012', noOrig, {}, {})?.optionNumber).toBe(4);
  });

  it('resolves active role text, dimension tags, and edited state accurately', () => {
    const role = makeRole();
    const origOpt = makeOption();
    const customOpt = makeOption({
      optionNumber: 3,
      isOriginal: false,
      flatName: 'maze tinker',
      printName: 'maze\ntinker',
      ontology: 'nonhuman_creature_entity',
      ontologySecondary: 'human_vocational_aspirational',
      worldLayer: 'diegetic_labyrinth_lore',
      worldLayerSecondary: null,
    });

    expect(resolveActiveRoleText(role, origOpt, {})).toBe('labyrinth\narchitect');
    expect(resolveActiveRoleText(role, customOpt, {})).toBe('maze\ntinker');
    expect(resolveActiveRoleText(role, customOpt, { R012: 'hand\nedited' })).toBe('hand\nedited');

    // Ontology normalizes legacy alias and deduplicates secondary
    expect(resolveActiveDimensionTags(role, customOpt, 'ontology')).toEqual([
      'mythic_creature_or_oddity',
      'human_vocational_aspirational',
    ]);
    // Non-original option without explicit secondary clears role secondary instead of leaking it
    expect(resolveActiveDimensionTags(role, customOpt, 'humanDomain')).toEqual(['craft_making']);
    // Original option inherits role secondary
    expect(resolveActiveDimensionTags(role, origOpt, 'humanDomain')).toEqual([
      'craft_making',
      'academics_science',
    ]);
    // Register has no secondary field
    expect(resolveActiveDimensionTags(role, origOpt, 'register')).toEqual(['dry_wry']);

    // Edited check ignores whitespace-only custom draft equal to original
    expect(resolveIsRoleCardEdited(role, origOpt, {})).toBe(false);
    expect(resolveIsRoleCardEdited(role, origOpt, { R012: '  labyrinth\narchitect  ' })).toBe(
      false,
    );
    expect(resolveIsRoleCardEdited(role, origOpt, { R012: 'revised\narchitect' })).toBe(true);
    expect(resolveIsRoleCardEdited(role, customOpt, {})).toBe(true);
  });

  it('guards applyEvaluatedOption against stale drafts and clears customPrint on matching draft', () => {
    const role = makeRole();
    const payload: RoleStudioPayload = {
      audit: { ranked120: [role] },
      auditSource: 'drop',
      writersRoom: {
        cards: [
          {
            id: 'R012',
            options: [
              makeOption(),
              makeOption({
                optionNumber: 5,
                isOriginal: false,
                isUserCustom: true,
                flatName: 'draft one',
                printName: 'draft\none',
              }),
            ],
          },
        ],
      },
      writersRoomMtime: null,
      setGradient: null,
      workingBaselineAudit: null,
      initialDeckHealth: {
        objective: {
          totalObjective100: 78.5,
          meanContextualUtility100: 78.5,
          klPenaltyTotal: 0,
          klByAxis: {},
          collisionPenaltyTotal: 0,
        },
        distributions: {
          shares: {
            ontology: { human_vocational_aspirational: 1 },
            worldLayer: {},
            register: {},
            comedicDevice: {},
            humanDomain: {},
          },
          counts: {
            ontology: { human_vocational_aspirational: 1 },
            worldLayer: {},
            register: {},
            comedicDevice: {},
            humanDomain: {},
          },
        },
        repeatedStems: [],
        cardIdsByStem: {},
        activeTiersByCardId: { R012: 'solid_keeper' },
        modifiedCount: 0,
      },
      roleStudies: {
        externalBacktest: null,
        longitudinalFatigue: null,
        cardRanking: null,
        categoryCalibration: null,
      },
    };

    const updatedHealth: RoleDeckHealthPayload = {
      ...payload.initialDeckHealth!,
      objective: {
        ...payload.initialDeckHealth!.objective,
        totalObjective100: 82.0,
      },
      modifiedCount: 1,
    };
    evaluateRoleDeckHealthMock.mockResolvedValue(updatedHealth);
    vi.useFakeTimers();
    vi.stubGlobal('window', {});

    const { ws, dispose } = createRoot((d) => ({
      ws: useRoleStudioWorkingSet(() => payload),
      dispose: d,
    }));

    try {
      flush();
      expect(ws.liveDeckHealth()?.objective.totalObjective100).toBe(78.5);
      expect(ws.liveDistributions().counts.ontology['human_vocational_aspirational']).toBe(1);
      expect(evaluateRoleDeckHealthMock).not.toHaveBeenCalled();

      // User typed a newer draft while evaluation for "draft one" was in flight -> MUST NOT overwrite
      ws.setCustomPrint({ R012: 'newer\ndraft' });
      flush();
      ws.applyEvaluatedOption('R012', 'draft one', { optionNumber: 5, flatName: 'draft one' });
      flush();
      expect(ws.customPrint()['R012']).toBe('newer\ndraft');
      expect(ws.chosenOption()['R012']).toBeUndefined();

      // When draft matches evaluated text (case/whitespace insensitive), promote option & clear draft
      ws.setCustomPrint({ R012: '  DRAFT ONE  ' });
      flush();
      ws.applyEvaluatedOption('R012', 'draft one', { optionNumber: 5, flatName: 'draft one' });
      flush();
      expect(ws.chosenOption()['R012']).toBe(5);
      expect(ws.chosenFlatName()['R012']).toBe('draft one');
      expect(ws.customPrint()['R012']).toBeUndefined();
      expect(ws.activeOption(role)?.optionNumber).toBe(5);
      expect(ws.isCardEdited(role)).toBe(true);

      // Debounced POST /api/roles/health triggers once after edits settle
      vi.advanceTimersByTime(160);
      expect(evaluateRoleDeckHealthMock).toHaveBeenCalledTimes(1);

      // selectOption clears custom draft cleanly
      ws.setCustomPrint({ R012: 'scratch' });
      ws.selectOption(
        role,
        makeOption({ optionNumber: 1, isOriginal: true, flatName: 'labyrinth architect' }),
      );
      flush();
      expect(ws.customPrint()['R012']).toBeUndefined();
      expect(ws.chosenOption()['R012']).toBe(1);
    } finally {
      dispose();
    }
  });

  it('builds sorted dimension dropdown options, compares sort keys, and formats role export payloads', () => {
    const dropdown = buildRoleDimensionDropdownOptions(
      {
        ontology: {
          mythic_creature_or_oddity: 14,
          human_vocational_aspirational: 62,
        },
      },
      {
        ontology: {
          nonhuman_creature_entity: 0.15,
          human_vocational_aspirational: 0.55,
          human_relational_persona: 0.3,
        },
      },
    );
    // Ordered by normalized prior target descending
    expect(dropdown.ontology.map((o) => o.value)).toEqual([
      'human_vocational_aspirational',
      'human_relational_persona',
      'mythic_creature_or_oddity',
    ]);
    expect(dropdown.ontology[0]?.count).toBe('62');
    expect(dropdown.ontology[1]?.count).toBe('0');

    const rA = makeRole({ id: 'R001', deckRank: 1 });
    const rB = makeRole({ id: 'R002', deckRank: 2 });
    const sA = { comp: 70, grok: 6.5, fable: 8.5, punch: 7.0 };
    const sB = { comp: 80, grok: 7.5, fable: 7.0, punch: 6.0 };
    expect(compareRolesBySortKey(rA, rB, sA, sB, 'weakest')).toBeLessThan(0);
    expect(compareRolesBySortKey(rA, rB, sA, sB, 'strongest')).toBeGreaterThan(0);
    expect(compareRolesBySortKey(rA, rB, sA, sB, 'grok_low')).toBeLessThan(0);
    expect(compareRolesBySortKey(rA, rB, sA, sB, 'fable_low')).toBeGreaterThan(0);
    expect(compareRolesBySortKey(rA, rB, sA, sB, 'punch_low')).toBeGreaterThan(0);
    expect(compareRolesBySortKey(rA, rB, sA, sB, 'id')).toBeLessThan(0);

    const customOpt = makeOption({
      optionNumber: 4,
      isOriginal: false,
      isPriorSuggestion: true,
      priorSourceLabel: 'Clinic v2',
      isUserCustom: true,
      flatName: 'bold cartographer',
      printName: 'bold\ncartographer',
    });
    const rawExport = buildRoleExportPayload({
      roles: [rA, rB],
      queuedMap: { R002: true },
      queuedCount: 1,
      getActiveText: (r) => (r.id === 'R001' ? 'bold\ncartographer' : r.printName),
      getActiveOption: (r) => (r.id === 'R001' ? customOpt : makeOption()),
      isQueued: (r) => r.id === 'R002',
    });
    const parsed = JSON.parse(rawExport) as {
      totalRoles: number;
      queuedCount: number;
      modifiedCount: number;
      changes: Array<{
        id: string;
        selectedOptionNumber: number;
        isPriorSuggestion?: boolean;
        priorSourceLabel?: string;
        isUserCustom?: boolean;
        queuedForPunchUp: boolean;
      }>;
    };
    expect(parsed.totalRoles).toBe(2);
    expect(parsed.queuedCount).toBe(1);
    expect(parsed.modifiedCount).toBe(2);
    expect(parsed.changes[0]).toMatchObject({
      id: 'R001',
      selectedOptionNumber: 4,
      isPriorSuggestion: true,
      priorSourceLabel: 'Clinic v2',
      isUserCustom: true,
      queuedForPunchUp: false,
    });
    expect(parsed.changes[1]).toMatchObject({
      id: 'R002',
      selectedOptionNumber: 1,
      queuedForPunchUp: true,
    });
  });

  it('prevents Object.prototype corruption in dropdown counts, ontology badges, and option lookups', () => {
    expect(ontologyBadgeTone('constructor')).toBe('neutral');
    expect(ontologyBadgeLabel('toString')).toBe('to string');

    const dropdown = buildRoleDimensionDropdownOptions(
      { register: { constructor: 2 } },
      { register: { constructor: 0.25, toString: 0.1 } },
    );
    const ctorOpt = dropdown.register.find((o) => o.value === 'constructor');
    const toStrOpt = dropdown.register.find((o) => o.value === 'toString');
    expect(ctorOpt).toEqual({ value: 'constructor', label: 'constructor', count: '2' });
    expect(toStrOpt).toEqual({ value: 'toString', label: 'toString', count: '0' });
  });
});
