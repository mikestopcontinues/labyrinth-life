import * as SolidRouter from '@solidjs/router';
import { render } from '@solidjs/web';
import { createSignal, flush, Loading } from 'solid-js';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SoloDatasetKey, SoloDatasetPayload } from '~/lib/domain/solo';
import type { SoloSweepConfigPayload } from '~/lib/domain/soloTunerSchemas';

const [mockParams, setMockParams] = createSignal<{
  db?: SoloDatasetKey;
  archetype?: string;
  config?: string;
}>({});

const mockGetSoloQuery = vi.fn<(dataset: SoloDatasetKey | null) => Promise<SoloDatasetPayload>>();
const mockGetSoloSweepConfigQuery =
  vi.fn<(dataset: SoloDatasetKey | null) => Promise<SoloSweepConfigPayload>>();
const mockSaveSoloSweepConfig = vi.fn();
const mockSyncSoloFromCosmo = vi.fn();

vi.mock('@solidjs/router', async (importOriginal) => {
  const actual = await importOriginal<typeof SolidRouter>();
  return {
    ...actual,
    revalidate: vi.fn(),
    useNavigate: () => vi.fn(),
    useSearchParams: () => [
      {
        get db() {
          return mockParams().db;
        },
        get archetype() {
          return mockParams().archetype;
        },
        get config() {
          return mockParams().config;
        },
      },
      (patch: Record<string, string | undefined>) => {
        setMockParams((prev) => ({
          ...prev,
          ...patch,
        }));
      },
    ],
    A: (props: { href: string; class?: string; children: unknown }) => (
      <a href={props.href} class={props.class}>
        {props.children as never}
      </a>
    ),
  };
});

vi.mock('~/lib/client/queries', () => ({
  getSoloQuery: Object.assign((dataset: SoloDatasetKey | null) => mockGetSoloQuery(dataset), {
    key: 'lllab:solo',
  }),
  getSoloSweepConfigQuery: Object.assign(
    (dataset: SoloDatasetKey | null) => mockGetSoloSweepConfigQuery(dataset),
    { key: 'lllab:solo-sweep-config' },
  ),
}));

vi.mock('~/lib/client/api', () => ({
  saveSoloSweepConfig: (cfg: unknown) => mockSaveSoloSweepConfig(cfg),
  syncSoloFromCosmo: () => mockSyncSoloFromCosmo(),
}));

vi.mock('./solo/SoloFrontierPlate', () => ({
  SoloFrontierPlate: () => <div data-testid="mock-frontier" />,
}));

vi.mock('./solo/SoloCalibrationPlate', () => ({
  SoloCalibrationPlate: () => <div data-testid="mock-calibration" />,
}));

import SoloProgressPage from './SoloProgressPage';

function makeSweepPayload(): SoloSweepConfigPayload {
  return {
    configExists: true,
    configError: null,
    cosmoHost: 'cosmo',
    activeGridSize: 4,
    totalCoherentCells: 4,
    modeActiveCells: { 'patron-tour': 3, 'shadow-hunt': 1 },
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
        'patron-tour': {
          motion: ['wandering', 'rotate-60'],
          diva_selfie: ['false', 'true'],
        },
        'shadow-hunt': {
          deck_size: ['28'],
        },
      },
      sampler: {
        screenBudget: 12,
        promoteBudget: 4,
        minPerModeScreen: 1,
        frontierAlpha: 0.65,
      },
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

const disposers: (() => void)[] = [];

function settleAsync(remaining = 6): Promise<void> {
  if (remaining <= 0) return Promise.resolve();
  return Promise.resolve().then(() => {
    flush();
    return settleAsync(remaining - 1);
  });
}

beforeEach(() => {
  setMockParams({});
  mockGetSoloQuery.mockReset();
  mockGetSoloSweepConfigQuery.mockReset();
  mockSaveSoloSweepConfig.mockReset();
  mockSyncSoloFromCosmo.mockReset();
  mockGetSoloSweepConfigQuery.mockResolvedValue(makeSweepPayload());
});

afterEach(() => {
  while (disposers.length > 0) disposers.pop()?.();
});

describe('SoloProgressPage Wave-6 parity and continuous sweep toggles', () => {
  it('shows Per-Seed badge on bayes-wave6, hides All Tested Configs, updates atomically, and hides status on v7', async () => {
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
    const legacyPayload = makePayload('bayes', 'bx/legacy-canonical', {
      runId: 'legacy-r1',
      state: 'completed',
      engineMode: 'neural',
      host: 'cosmo',
      iteration: 3,
      totalCoherentCells: 120,
      baseMpBgg: 7.4,
      soloVoterShare: 0.22,
      modes: [],
      paretoHypervolume: 11.0,
      paretoFrontier: [],
      portfolio: null,
    });
    const v7Payload = makePayload('v7', 'v7-shadow/anchor', null);

    let resolveLegacy!: (p: SoloDatasetPayload) => void;
    const legacyPromise = new Promise<SoloDatasetPayload>((resolve) => {
      resolveLegacy = resolve;
    });

    mockGetSoloQuery.mockImplementation((dataset) => {
      if (dataset === null || dataset === 'bayes-wave6') return Promise.resolve(w6Payload);
      if (dataset === 'bayes') return legacyPromise;
      return Promise.resolve(v7Payload);
    });

    const host = document.createElement('div');
    document.body.append(host);
    const dispose = render(
      () => (
        <Loading fallback={<div>loading</div>}>
          <SoloProgressPage />
        </Loading>
      ),
      host,
    );
    disposers.push(() => {
      dispose();
      host.remove();
    });

    await settleAsync();

    // All Tested Configs sheet must be removed completely.
    expect(host.textContent).not.toContain('All Tested Configs');
    expect(host.textContent).toContain('Explorer Budget & Balance');

    // Initial Wave-6 view displays Per-Seed badge, Idle · Grid Complete sync badge, and iteration 7.
    const statusPlate = () => host.querySelector('#solo-bayes-status');
    expect(statusPlate()?.textContent).toContain('Per-Seed');
    expect(statusPlate()?.textContent).toContain('7');
    expect(host.textContent).toContain('Idle · Grid Complete');

    // Switch to legacy bayes: createDeferred holds previous snapshot atomically.
    const select = host.querySelector('#solo-progress-dataset-select') as HTMLSelectElement;
    select.value = 'bayes';
    select.dispatchEvent(new Event('change', { bubbles: true }));
    await settleAsync();
    expect(statusPlate()?.textContent).toContain('Per-Seed');

    // Resolve legacy bayes: status updates together and Per-Seed badge disappears cleanly.
    resolveLegacy(legacyPayload);
    await settleAsync();
    expect(statusPlate()?.textContent).toContain('3');
    expect(statusPlate()?.textContent).not.toContain('Per-Seed');

    // Switch to v7: Bayes status plate hides entirely.
    select.value = 'v7';
    select.dispatchEvent(new Event('change', { bubbles: true }));
    await settleAsync();
    expect(statusPlate()).toBeNull();
  });

  it('toggles modes, validates forbidden-pair wipeouts, and saves valid sweep config updates', async () => {
    mockGetSoloQuery.mockResolvedValue(makePayload('bayes-wave6', 'bx/w6-1', null));
    mockSaveSoloSweepConfig.mockResolvedValue({
      ok: true,
      config: makeSweepPayload().config,
      activeGridSize: 3,
      totalCoherentCells: 4,
      modeActiveCells: { 'patron-tour': 3, 'shadow-hunt': 0 },
      cosmoSynced: true,
      cosmoError: null,
    });

    const host = document.createElement('div');
    document.body.append(host);
    const dispose = render(
      () => (
        <Loading fallback={<div>loading</div>}>
          <SoloProgressPage />
        </Loading>
      ),
      host,
    );
    disposers.push(() => {
      dispose();
      host.remove();
    });

    await settleAsync();

    const saveBtn = () =>
      [...host.querySelectorAll('button')].find((b) =>
        b.textContent?.includes('Save & Apply to Cosmo'),
      ) as HTMLButtonElement;
    expect(saveBtn().disabled).toBe(true);

    // Toggle Shadow Hunt off -> 3 active cells remain, Save becomes enabled.
    const shToggle = host.querySelector(
      'input[aria-label="Enable Shadow Hunt in continuous testing"]',
    ) as HTMLInputElement;
    shToggle.click();
    flush();
    expect(host.textContent).toContain('Paused');
    expect(host.textContent).toContain('3');
    expect(saveBtn().disabled).toBe(false);

    // Deselect Wandering + Off -> leaves Rotate 60° + Diva selfie (forbidden pair wipeout!).
    const buttons = [...host.querySelectorAll('button[role="checkbox"]')];
    buttons
      .find((b) => b.textContent?.includes('Wandering'))
      ?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    buttons
      .find((b) => b.textContent?.includes('Off'))
      ?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    flush();
    expect(host.textContent).toContain('0 compatible combinations');
    expect(saveBtn().disabled).toBe(true);

    // Re-enable Wandering -> valid grid returns, Save invokes saveSoloSweepConfig cleanly.
    buttons
      .find((b) => b.textContent?.includes('Wandering'))
      ?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    flush();
    expect(saveBtn().disabled).toBe(false);
    saveBtn().click();
    await settleAsync();
    expect(mockSaveSoloSweepConfig).toHaveBeenCalledTimes(1);
    expect(host.textContent).toContain('pushed live to Cosmo');
  });

  it('revalidates solo and sweep queries on Sync from Cosmo, styles cosmoError as caution, and guards activeGridSize 0', async () => {
    const revalidateSpy = vi.mocked(SolidRouter.revalidate);
    revalidateSpy.mockReset();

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
    mockGetSoloSweepConfigQuery.mockResolvedValue(payload);
    mockGetSoloQuery.mockResolvedValue(makePayload('bayes-wave6', 'bx/w6-1', null));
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

    const host = document.createElement('div');
    document.body.append(host);
    const dispose = render(
      () => (
        <Loading fallback={<div>loading</div>}>
          <SoloProgressPage />
        </Loading>
      ),
      host,
    );
    disposers.push(() => {
      dispose();
      host.remove();
    });

    await settleAsync();

    // activeGridSize: 0 must fall back to totalCoherentCells (4), never rendering "/0 screened".
    expect(host.textContent).toContain('1/4');
    expect(host.textContent).not.toContain('1/0');

    // Sync from Cosmo revalidates both solo and solo-sweep-config queries.
    const syncBtn = [...host.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('Sync from Cosmo'),
    ) as HTMLButtonElement;
    syncBtn.click();
    await settleAsync();
    expect(mockSyncSoloFromCosmo).toHaveBeenCalledTimes(1);
    expect(revalidateSpy).toHaveBeenCalledWith('lllab:solo');
    expect(revalidateSpy).toHaveBeenCalledWith('lllab:solo-sweep-config');

    // cosmoError must render caution styling (never green isSaved).
    const shToggle = host.querySelector(
      'input[aria-label="Enable Shadow Hunt in continuous testing"]',
    ) as HTMLInputElement;
    shToggle.click();
    flush();
    const saveBtn = [...host.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('Save & Apply to Cosmo'),
    ) as HTMLButtonElement;
    saveBtn.click();
    await settleAsync();
    expect(host.textContent).toContain('Cosmo push warning: ssh unreachable');
    const warnStrip = [...host.querySelectorAll('span')].find((s) =>
      s.textContent?.includes('Cosmo push warning: ssh unreachable'),
    )?.parentElement;
    expect(warnStrip?.className).toContain('isCaution');
    expect(warnStrip?.className).not.toContain('isSaved');
  });
});
