import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { RoleItem } from '~/lib/client/roleStudioState';
import RoleCardPlate from './RoleCardPlate.svelte';

const cleanups: (() => void)[] = [];

function mountHost(): HTMLDivElement {
  const host = document.createElement('div');
  document.body.append(host);
  return host;
}

afterEach(() => {
  while (cleanups.length > 0) {
    cleanups.pop()?.();
  }
});

function makeRole(notes: RoleItem['notes']): RoleItem {
  return {
    deckRank: 1,
    id: 'role-01',
    blindCode: 'R01',
    powers: ['logic', 'gusto'],
    flatName: 'Clockwork Clerk',
    printName: 'clockwork\nclerk',
    tier: 'solid_keeper',
    minClearanceMm: 1.42,
    wasInInitial18Clinic: false,
    iterateVotesOutOf4: 0,
    iterateVoters: [],
    deckComposite100: 81.5,
    meanRaw10: 7.4,
    meanPunch10: 7.8,
    meanAppeal10: 7.6,
    raw10: {
      grok: 7.1,
      fable: 7.5,
      astra: 7.9,
      carbon: 7.2,
      decision2: 7.6,
    },
    punch10: {
      grok: 7.4,
      fable: 7.9,
      astra: 8.1,
      carbon: 7.6,
      decision2: 7.8,
    },
    appeal10: {
      grok: 7.2,
      fable: 7.7,
      astra: 7.8,
      carbon: 7.5,
      decision2: 7.7,
    },
    notes,
  };
}

describe('RoleCardPlate scores and notes', () => {
  it('renders all 7 scores and critic notes inline with zero collapsed disclosures', () => {
    const role = makeRole({
      grok: 'Tight rhythm and clear image.',
      fable: 'Playable straight out of the box.',
      astra: 'Strong contrast against neighboring titles.',
      carbon: 'Readable at arm length.',
    });
    const host = mountHost();
    const app = mount(RoleCardPlate, {
      target: host,
      props: {
        role,
        rank: 1,
        optionsEntry: undefined,
        activeOption: null,
        chosenOptionNumber: undefined,
        customDraft: undefined,
        liveText: role.printName,
        activeTier: role.tier,
        isEdited: false,
        isQueued: false,
        ontologyValue: undefined,
        worldLayerValue: undefined,
        activeEvalJob: null,
        isSubmittingEval: false,
        evalError: null,
        onToggleQueue: vi.fn(),
        onSelectOption: vi.fn(),
        onUpdateCustomText: vi.fn(),
        onEvaluateCustom: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    expect(host.querySelectorAll('details')).toHaveLength(0);
    expect(host.querySelectorAll('summary')).toHaveLength(0);

    const section = host.querySelector('section[aria-label="Scores and critic notes"]');
    expect(section).toBeTruthy();
    expect(section?.textContent).toContain('Scores & notes');

    for (const label of ['Grok', 'Fable', 'Astra', 'Helium', 'Play', 'Punch', 'Appeal']) {
      expect(section?.textContent).toContain(label);
    }
    for (const val of ['7.1', '7.5', '7.9', '7.2', '7.6', '7.8']) {
      expect(section?.textContent).toContain(val);
    }

    expect(section?.textContent).toContain('Grok 4.7: Tight rhythm and clear image.');
    expect(section?.textContent).toContain('Fable 5.2: Playable straight out of the box.');
    expect(section?.textContent).toContain(
      'Astra 6.3: Strong contrast against neighboring titles.',
    );
    expect(section?.textContent).toContain('Helium: Readable at arm length.');
  });

  it('omits the critic notes block when all notes are empty or undefined', () => {
    const role = makeRole({ grok: '', fable: undefined, astra: '', carbon: undefined });
    const host = mountHost();
    const app = mount(RoleCardPlate, {
      target: host,
      props: {
        role,
        rank: 2,
        optionsEntry: undefined,
        activeOption: null,
        chosenOptionNumber: undefined,
        customDraft: undefined,
        liveText: role.printName,
        activeTier: role.tier,
        isEdited: false,
        isQueued: false,
        ontologyValue: undefined,
        worldLayerValue: undefined,
        activeEvalJob: null,
        isSubmittingEval: false,
        evalError: null,
        onToggleQueue: vi.fn(),
        onSelectOption: vi.fn(),
        onUpdateCustomText: vi.fn(),
        onEvaluateCustom: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    const section = host.querySelector('section[aria-label="Scores and critic notes"]');
    expect(section).toBeTruthy();
    expect(section?.querySelectorAll('p')).toHaveLength(0);
    expect(section?.textContent).not.toContain('Grok 4.7:');
    expect(section?.textContent).not.toContain('Helium:');
  });

  it('renders em-dash for pruned grok/carbon on a 3-model option instead of borrowing canonical scores and uses /2 flagged denominator', () => {
    const legacyRole = makeRole({
      grok: 'Legacy note.',
      fable: 'Fable note.',
      astra: 'Astra note.',
      carbon: 'Legacy helium note.',
    });
    const threeModelOpt = {
      optionNumber: 2,
      isOriginal: false,
      isUserCustom: true,
      flatName: 'maze auditor',
      printName: 'maze\nauditor',
      composite100: 84.0,
      deltaVsOriginal100: 2.5,
      meanPunch10: 8.1,
      meanAppeal10: 7.9,
      raw10: {
        fable: 8.2,
        astra: 8.0,
        decision2: 8.4,
      },
      notes: {
        fable: 'Fresh 3-model fable note.',
        astra: 'Fresh 3-model astra note.',
      },
    };
    const host1 = mountHost();
    const app1 = mount(RoleCardPlate, {
      target: host1,
      props: {
        role: legacyRole,
        rank: 1,
        optionsEntry: { id: legacyRole.id, options: [threeModelOpt] },
        activeOption: threeModelOpt,
        chosenOptionNumber: 2,
        customDraft: undefined,
        liveText: threeModelOpt.printName,
        activeTier: legacyRole.tier,
        isEdited: true,
        isQueued: false,
        ontologyValue: undefined,
        worldLayerValue: undefined,
        activeEvalJob: null,
        isSubmittingEval: false,
        evalError: null,
        onToggleQueue: vi.fn(),
        onSelectOption: vi.fn(),
        onUpdateCustomText: vi.fn(),
        onEvaluateCustom: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app1);
      host1.remove();
    });
    flushSync();

    const sec1 = host1.querySelector('section[aria-label="Scores and critic notes"]');
    expect(sec1?.textContent).toContain('—');
    expect(sec1?.textContent).not.toContain('7.1');
    expect(sec1?.textContent).not.toContain('7.2');
    expect(sec1?.textContent).toContain('8.2');
    expect(sec1?.textContent).toContain('8.0');
    expect(sec1?.textContent).toContain('8.4');
    expect(sec1?.textContent).not.toContain('Grok 4.7:');
    expect(sec1?.textContent).not.toContain('Helium:');

    const threeModelRole: RoleItem = {
      ...legacyRole,
      iterateVotesOutOf4: 2,
      iterateVoters: ['fable', 'astra'],
      raw10: { fable: 5.0, astra: 4.8, decision2: 5.2 },
      punch10: { fable: 5.0, astra: 4.8, decision2: 5.2 },
      appeal10: { fable: 5.0, astra: 4.8, decision2: 5.2 },
      notes: { fable: 'Needs rewrite.', astra: 'Flat.' },
    };
    const host2 = mountHost();
    const app2 = mount(RoleCardPlate, {
      target: host2,
      props: {
        role: threeModelRole,
        rank: 3,
        optionsEntry: undefined,
        activeOption: null,
        chosenOptionNumber: undefined,
        customDraft: undefined,
        liveText: threeModelRole.printName,
        activeTier: threeModelRole.tier,
        isEdited: false,
        isQueued: false,
        ontologyValue: undefined,
        worldLayerValue: undefined,
        activeEvalJob: null,
        isSubmittingEval: false,
        evalError: null,
        onToggleQueue: vi.fn(),
        onSelectOption: vi.fn(),
        onUpdateCustomText: vi.fn(),
        onEvaluateCustom: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app2);
      host2.remove();
    });
    flushSync();

    expect(host2.textContent).toContain('2/2 flagged');
  });
});
