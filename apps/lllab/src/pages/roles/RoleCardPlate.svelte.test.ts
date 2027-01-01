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
});
