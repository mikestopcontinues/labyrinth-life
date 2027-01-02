import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SoloDatasetKey, SoloDatasetPayload } from '~/lib/domain/solo';
import type { SoloSweepConfigPayload } from '~/lib/domain/soloTunerSchemas';

const urlState = $state({ url: new URL('http://localhost/rules/solo/progress') });

const mockFetchSoloData = vi.fn<(dataset: SoloDatasetKey | null) => Promise<SoloDatasetPayload>>();
const mockFetchSoloSweepConfig =
  vi.fn<(dataset: SoloDatasetKey | null) => Promise<SoloSweepConfigPayload>>();
const mockSaveSoloSweepConfig = vi.fn();
const mockSyncSoloFromCosmo = vi.fn();

vi.mock('$app/state', () => ({
  page: {
    get url() {
      return urlState.url;
    },
    params: {},
    route: { id: '/rules/solo/progress' },
    status: 200,
    error: null,
    state: {},
  },
}));

vi.mock('$app/navigation', () => ({
  goto: vi.fn((href: string | URL) => {
    urlState.url = new URL(String(href), 'http://localhost');
    return Promise.resolve();
  }),
  afterNavigate: vi.fn(),
  beforeNavigate: vi.fn(),
  snapshot: vi.fn(),
}));

vi.mock('~/lib/client/echartsCore', () => ({
  echarts: {
    init: () => ({ on: vi.fn(), setOption: vi.fn(), resize: vi.fn(), dispose: vi.fn() }),
  },
}));

vi.mock('~/lib/client/api', () => ({
  fetchSoloData: (dataset: SoloDatasetKey | null) => mockFetchSoloData(dataset),
  fetchSoloSweepConfig: (dataset: SoloDatasetKey | null) => mockFetchSoloSweepConfig(dataset),
  saveSoloSweepConfig: (cfg: unknown) => mockSaveSoloSweepConfig(cfg),
  syncSoloFromCosmo: () => mockSyncSoloFromCosmo(),
}));

import { resetQueryCache } from '~/lib/client/queries.svelte';
import SoloProgressPage from './SoloProgressPage.svelte';

function makeSweepPayload(): SoloSweepConfigPayload {
  return {
    configExists: true,
    configError: null,
    cosmoHost: 'cosmo',
    activeGridSize: 4,
    totalCoherentCells: 4,
    modeActiveCells: { 'patron-tour': 3, 'shadow-hunt': 1 },
    optionPerformance: {},
    status: null,
    spaceMeta: {
      sharedAxes: ['deck_size'],
      totalCoherentCells: 4,
      modes: [
        {
          modeId: 'patron-tour',
          label: 'The Grand Tour',
          shortDescription: 'Stage photo commissions inside a Patron sightline.',
          totalCoherentCells: 3,
          axes: [
            {
              name: 'motion',
              label: 'Patron motion',
              group: 'Mode Rules',
              description: 'Motion style',
              options: [
                { value: 'wandering', label: 'Wandering', hint: 'Steps along arrow' },
                { value: 'rotate-60', label: 'Rotate 60°', hint: 'Sweeps in place' },
              ],
            },
            {
              name: 'diva_selfie',
              label: 'Diva selfie',
              group: 'Threat & Pace',
              description: 'Discard matching commission',
              options: [
                { value: 'false', label: 'Off', hint: 'Keep commissions' },
                { value: 'true', label: 'Diva selfie', hint: 'Discard matching' },
              ],
            },
          ],
          forbiddenPairs: [['motion', 'rotate-60', 'diva_selfie', 'true']],
          interactions: [],
        },
        {
          modeId: 'shadow-hunt',
          label: 'Shadow Hunt',
          shortDescription: 'Evade the stalking Hunter.',
          totalCoherentCells: 1,
          axes: [
            {
              name: 'deck_size',
              label: 'Deck clock size',
              group: 'Shared',
              description: 'Draw deck size',
              options: [{ value: '28', label: '28 cards', hint: 'Balanced' }],
            },
          ],
          forbiddenPairs: [],
          interactions: [],
        },
      ],
    },
    config: {
      schemaVersion: 1,
      updatedAt: '2026-12-30T16:00:00Z',
      updatedBy: 'test',
      enabledModes: ['patron-tour', 'shadow-hunt'],
      modes: {
        'patron-tour': { motion: ['wandering', 'rotate-60'], diva_selfie: ['false', 'true'] },
        'shadow-hunt': { deck_size: ['28'] },
      },
      sampler: { screenBudget: 12, promoteBudget: 4, minPerModeScreen: 1, frontierAlpha: 0.65 },
    },
  };
}

function makePayload(
  dataset: SoloDatasetKey,
  label: string,
  bayesStatus: SoloDatasetPayload['bayesStatus'],
): SoloDatasetPayload {
  return {
    ready: true,
    dataset,
    availableDatasets: ['bayes-wave6', 'bayes', 'v7'],
    datasetLabels: {
      'bayes-wave6': 'Wave 6 · Per-Seed Cross-Mode Bayes',
      bayes: 'Solo Explorer · Cross-Mode Bayes',
      v7: 'Wave 5 Final · solo-v7 AZ',
    },
    sourceFile: `${dataset}.sqlite`,
    updatedAt: null,
    run: {
      runId: `${dataset}-r1`,
      startedAt: '2026-12-30T16:00:00Z',
      gitSha: '8409705',
      host: 'cosmo',
      gamesPerTier: 64,
      notes: '',
    },
    configs: [
      {
        configId: `${dataset}-cfg-1`,
        archetype: 'shadow-hunt',
        label,
        isControl: false,
        commonAxes: [],
        score: {
          total: 85,
          sk: 85,
          dr: 84,
          tn: 86,
          ae: 85,
          sf: 84,
          mn: 83,
          passPhase0: true,
          notes: '',
        },
        tiers: [
          {
            agentTier: 'az',
            numGames: 64,
            winRate: 0.48,
            avgTurns: 22,
            avgProgressNorm: 0.85,
            zeroExitRate: 0,
            pureRotaryRate: 0.02,
            stallRotaryRate: 0,
            uniqueCoordRatio: 0.9,
            charmCmdPickRate: 0.3,
            charmCmdOfferRate: 0.4,
            sanctuaryUseRate: 0.2,
            clutchRate: 0.4,
            walkingDeadFrac: 0.02,
            avgQGap: 0.1,
            avgMaxNoProgress: 2,
            minPowerPickRate: 0.08,
            defeatReasons: {},
            powerOffered: [],
            powerPicked: [],
            modeMetrics: {},
          },
        ],
      },
    ],
    ablations: [],
    audienceStudyLabel: null,
    audienceByArchetype: {},
    audienceByVariant: {},
    audienceCalibration: null,
    singleKnobSwapsByConfig: {},
    bayesStatus,
    convergenceByArchetype: {},
    rulesReport: null,
  };
}

const cleanups: (() => void)[] = [];

function mountPage(): HTMLDivElement {
  const host = document.createElement('div');
  document.body.append(host);
  const app = mount(SoloProgressPage, { target: host });
  cleanups.push(() => {
    void unmount(app);
    host.remove();
  });
  return host;
}

function flushAsync(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 10)).then(() => {
    flushSync();
  });
}

beforeEach(() => {
  resetQueryCache();
  urlState.url = new URL('http://localhost/rules/solo/progress');
  mockFetchSoloData.mockReset();
  mockFetchSoloSweepConfig.mockReset();
  mockSaveSoloSweepConfig.mockReset();
  mockSyncSoloFromCosmo.mockReset();
  mockFetchSoloSweepConfig.mockResolvedValue(makeSweepPayload());
});

afterEach(() => {
  while (cleanups.length > 0) cleanups.pop()?.();
});

describe('SoloProgressPage Wave-6 parity and continuous sweep toggles', () => {
  it('shows Per-Seed badge on bayes-wave6, hides All Tested Configs, and hides status on v7', async () => {
    const w6Payload = makePayload('bayes-wave6', 'bx/w6-per-seed', {
      runId: 'w6-r1',
      state: 'idle',
      engineMode: 'neural',
      deckMode: 'per-seed',
      host: 'cosmo',
      iteration: 7,
      totalCoherentCells: 120,
      activeGridSize: 4,
      configUpdatedAt: null,
      enabledModes: ['patron-tour', 'shadow-hunt'],
      warning: null,
      baseMpBgg: 7.4,
      soloVoterShare: 0.22,
      modes: [],
      paretoHypervolume: 14.0,
      paretoFrontier: [],
      portfolio: null,
    });
    const v7Payload = makePayload('v7', 'v7-shadow/anchor', null);
    mockFetchSoloData.mockImplementation((dataset) =>
      Promise.resolve(dataset === 'v7' ? v7Payload : w6Payload),
    );

    const host = mountPage();
    await flushAsync();

    expect(host.textContent).not.toContain('All Tested Configs');
    expect(host.textContent).toContain('Explorer Budget & Balance');
    const statusPlate = () => host.querySelector('#solo-bayes-status');
    expect(statusPlate()?.textContent).toContain('Per-Seed');
    expect(statusPlate()?.textContent).toContain('7');
    expect(host.textContent).toContain('Idle · Grid Complete');

    const select = host.querySelector<HTMLSelectElement>('#solo-progress-dataset-select')!;
    select.value = 'v7';
    select.dispatchEvent(new Event('change', { bubbles: true }));
    await flushAsync();
    expect(statusPlate()).toBeNull();
  });

  it('toggles modes, validates forbidden-pair wipeouts, and saves valid sweep config updates', async () => {
    mockFetchSoloData.mockResolvedValue(makePayload('bayes-wave6', 'bx/w6-1', null));
    mockSaveSoloSweepConfig.mockResolvedValue({
      ok: true,
      config: makeSweepPayload().config,
      activeGridSize: 3,
      totalCoherentCells: 4,
      modeActiveCells: { 'patron-tour': 3, 'shadow-hunt': 0 },
      cosmoSynced: true,
      cosmoError: null,
    });

    const host = mountPage();
    await flushAsync();

    const saveBtn = () =>
      [...host.querySelectorAll('button')].find((b) =>
        b.textContent?.includes('Save & Apply to Cosmo'),
      )!;
    expect(saveBtn().disabled).toBe(true);

    const shToggle = host.querySelector<HTMLInputElement>(
      'input[aria-label="Enable Shadow Hunt in continuous testing"]',
    )!;
    shToggle.click();
    flushSync();
    expect(host.textContent).toContain('Paused');
    expect(saveBtn().disabled).toBe(false);

    const buttons = [...host.querySelectorAll<HTMLButtonElement>('button[role="checkbox"]')];
    buttons.find((b) => b.textContent?.includes('Wandering'))?.click();
    buttons.find((b) => b.textContent?.includes('Off'))?.click();
    flushSync();
    expect(host.textContent).toContain('0 compatible combinations');
    expect(saveBtn().disabled).toBe(true);

    buttons.find((b) => b.textContent?.includes('Wandering'))?.click();
    flushSync();
    expect(saveBtn().disabled).toBe(false);
    saveBtn().click();
    await flushAsync();
    expect(mockSaveSoloSweepConfig).toHaveBeenCalledTimes(1);
    expect(host.textContent).toContain('pushed live to Cosmo');
  });

  it('refetches on Sync from Cosmo, styles cosmoError as caution, and guards activeGridSize 0', async () => {
    const payload = makeSweepPayload();
    payload.status = {
      runId: 'w6-r1',
      state: 'running',
      engineMode: 'neural',
      deckMode: 'per-seed',
      host: 'cosmo',
      iteration: 2,
      totalCoherentCells: 4,
      activeGridSize: 0,
      configUpdatedAt: null,
      enabledModes: ['patron-tour', 'shadow-hunt'],
      warning: null,
      baseMpBgg: 7.4,
      soloVoterShare: 0.22,
      modes: [
        {
          modeId: 'shadow-hunt',
          totalCells: 1,
          screened: 1,
          promoted: 0,
          calibrationPairs: 0,
          scoreDeltaMean: 0,
          scoreDeltaSd: 0,
          appealDeltaMean: 0,
          appealDeltaSd: 0,
        },
      ],
      paretoHypervolume: 5.0,
      paretoFrontier: [],
      portfolio: null,
    };
    mockFetchSoloSweepConfig.mockResolvedValue(payload);
    mockFetchSoloData.mockResolvedValue(makePayload('bayes-wave6', 'bx/w6-1', null));
    mockSyncSoloFromCosmo.mockResolvedValue({
      ok: true,
      output: 'synced',
      syncedAt: '2026-12-30T16:10:00Z',
    });
    mockSaveSoloSweepConfig.mockResolvedValue({
      ok: true,
      config: payload.config,
      activeGridSize: 3,
      totalCoherentCells: 4,
      modeActiveCells: { 'patron-tour': 3, 'shadow-hunt': 0 },
      cosmoSynced: false,
      cosmoError: 'ssh unreachable',
    });

    const host = mountPage();
    await flushAsync();

    expect(host.textContent).toContain('1/4');
    expect(host.textContent).not.toContain('1/0');

    const initialSoloCalls = mockFetchSoloData.mock.calls.length;
    const initialSweepCalls = mockFetchSoloSweepConfig.mock.calls.length;
    const syncBtn = [...host.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('Sync from Cosmo'),
    )!;
    syncBtn.click();
    await flushAsync();
    expect(mockSyncSoloFromCosmo).toHaveBeenCalledTimes(1);
    expect(mockFetchSoloData.mock.calls.length).toBeGreaterThan(initialSoloCalls);
    expect(mockFetchSoloSweepConfig.mock.calls.length).toBeGreaterThan(initialSweepCalls);

    const shToggle = host.querySelector<HTMLInputElement>(
      'input[aria-label="Enable Shadow Hunt in continuous testing"]',
    )!;
    shToggle.click();
    flushSync();
    const saveBtn = [...host.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('Save & Apply to Cosmo'),
    )!;
    saveBtn.click();
    await flushAsync();
    expect(host.textContent).toContain('Cosmo push warning: ssh unreachable');
    const warnStrip = [...host.querySelectorAll('span')].find((s) =>
      s.textContent?.includes('Cosmo push warning: ssh unreachable'),
    )?.parentElement;
    expect(warnStrip?.className).toContain('isCaution');
    expect(warnStrip?.className).not.toContain('isSaved');
  });

  it('shows quiet auto-sync indicator when enabled and hides it when disabled', async () => {
    const enabledPayload = makeSweepPayload();
    enabledPayload.autoSync = {
      enabled: true,
      state: 'offline',
      lastCheckedAt: '2027-01-02T13:30:00Z',
      lastError: 'ssh timeout',
      pollIntervalSecs: 60,
    };
    mockFetchSoloSweepConfig.mockResolvedValue(enabledPayload);
    mockFetchSoloData.mockResolvedValue(makePayload('bayes-wave6', 'bx/w6-1', null));

    const host = mountPage();
    await flushAsync();
    const note = host.querySelector('[data-testid="solo-auto-sync-status"]');
    expect(note?.textContent).toContain('Auto-sync · offline');
    expect(note?.getAttribute('title')).toContain('ssh timeout');

    // Synced timestamp display
    resetQueryCache();
    enabledPayload.autoSync = {
      enabled: true,
      state: 'synced',
      lastCheckedAt: '2027-01-02T13:31:00Z',
      lastSyncedAt: '2027-01-02T13:31:00Z',
      lastRemoteIteration: 12,
      pollIntervalSecs: 60,
    };
    const host2 = mountPage();
    await flushAsync();
    expect(host2.querySelector('[data-testid="solo-auto-sync-status"]')?.textContent).toContain(
      'Auto-sync ·',
    );

    // Disabled hides indicator completely
    resetQueryCache();
    enabledPayload.autoSync = {
      enabled: false,
      state: 'disabled',
      pollIntervalSecs: 60,
    };
    const host3 = mountPage();
    await flushAsync();
    expect(host3.querySelector('[data-testid="solo-auto-sync-status"]')).toBeNull();
  });

  it('shows exact idle cap reason and persists maxCellGames selector updates', async () => {
    const cappedPayload = makeSweepPayload();
    cappedPayload.status = {
      runId: 'w6-cap',
      state: 'idle',
      engineMode: 'neural',
      deckMode: 'per-seed',
      host: 'cosmo',
      iteration: 14,
      totalCoherentCells: 4,
      activeGridSize: 4,
      maxCellGames: 1536,
      deepenedCells: 2,
      configUpdatedAt: null,
      enabledModes: ['patron-tour', 'shadow-hunt'],
      warning: null,
      baseMpBgg: 7.4,
      soloVoterShare: 0.22,
      modes: [],
      paretoHypervolume: 10.0,
      paretoFrontier: [],
      portfolio: null,
    };
    mockFetchSoloSweepConfig.mockResolvedValue(cappedPayload);
    mockFetchSoloData.mockResolvedValue(
      makePayload('bayes-wave6', 'bx/w6-1', cappedPayload.status),
    );
    mockSaveSoloSweepConfig.mockImplementation((cfg: { maxCellGames?: number }) =>
      Promise.resolve({
        ok: true,
        config: { ...cappedPayload.config, maxCellGames: cfg.maxCellGames },
        activeGridSize: 4,
        totalCoherentCells: 4,
        modeActiveCells: { 'patron-tour': 3, 'shadow-hunt': 1 },
        cosmoSynced: true,
        cosmoError: null,
      }),
    );

    const host = mountPage();
    await flushAsync();
    expect(host.textContent).toContain('Idle · 1,536g Cap');
    expect(host.textContent).toContain('2 deepened');
    expect(host.textContent).toContain('cap 1,536g');

    const capSelect = host.querySelector<HTMLSelectElement>('#solo-sweep-max-cell-games')!;
    capSelect.value = '0';
    capSelect.dispatchEvent(new Event('change', { bubbles: true }));
    flushSync();
    const saveBtn = [...host.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('Save & Apply to Cosmo'),
    )!;
    expect(saveBtn.disabled).toBe(false);
    saveBtn.click();
    await flushAsync();
    expect(mockSaveSoloSweepConfig).toHaveBeenCalledWith(
      expect.objectContaining({ maxCellGames: 0 }),
    );
  });
});
