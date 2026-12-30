import type * as SolidRouter from '@solidjs/router';
import { render } from '@solidjs/web';
import { createSignal, flush, Loading } from 'solid-js';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SoloDatasetKey, SoloDatasetPayload } from '~/lib/domain/solo';

const [mockParams, setMockParams] = createSignal<{
  db?: SoloDatasetKey;
  archetype?: string;
  config?: string;
}>({});

const mockGetSoloQuery = vi.fn<(dataset: SoloDatasetKey | null) => Promise<SoloDatasetPayload>>();

vi.mock('@solidjs/router', async (importOriginal) => {
  const actual = await importOriginal<typeof SolidRouter>();
  return {
    ...actual,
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
  getSoloQuery: (dataset: SoloDatasetKey | null) => mockGetSoloQuery(dataset),
}));

vi.mock('./solo/SoloFrontierPlate', () => ({
  SoloFrontierPlate: () => <div data-testid="mock-frontier" />,
}));

vi.mock('./solo/SoloCalibrationPlate', () => ({
  SoloCalibrationPlate: () => <div data-testid="mock-calibration" />,
}));

import SoloProgressPage from './SoloProgressPage';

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
});

afterEach(() => {
  while (disposers.length > 0) disposers.pop()?.();
});

describe('SoloProgressPage Wave-6 deckMode and dataset switching', () => {
  it('shows Per-Seed badge on bayes-wave6, updates atomically on bayes switch, and hides status on v7', async () => {
    const w6Payload = makePayload('bayes-wave6', 'bx/w6-per-seed', {
      runId: 'w6-r1',
      state: 'running',
      engineMode: 'neural',
      deckMode: 'per-seed',
      host: 'cosmo',
      iteration: 7,
      totalCoherentCells: 120,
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

    // Initial Wave-6 view displays Per-Seed badge, iteration 7, and Wave-6 row.
    const statusPlate = () => host.querySelector('#solo-bayes-status');
    expect(statusPlate()?.textContent).toContain('Per-Seed');
    expect(statusPlate()?.textContent).toContain('7');
    expect(host.textContent).toContain('w6-per-seed');

    // Switch to legacy bayes: while promise is in flight, createDeferred holds previous snapshot atomically.
    const select = host.querySelector('#solo-progress-dataset-select') as HTMLSelectElement;
    select.value = 'bayes';
    select.dispatchEvent(new Event('change', { bubbles: true }));
    await settleAsync();
    expect(statusPlate()?.textContent).toContain('Per-Seed');
    expect(host.textContent).toContain('w6-per-seed');

    // Resolve legacy bayes: rows and bayesStatus commit together; Per-Seed badge disappears cleanly.
    resolveLegacy(legacyPayload);
    await settleAsync();
    expect(statusPlate()?.textContent).toContain('3');
    expect(statusPlate()?.textContent).not.toContain('Per-Seed');
    expect(host.textContent).toContain('legacy-canonical');
    expect(host.textContent).not.toContain('w6-per-seed');

    // Switch to v7: Bayes status plate hides entirely.
    select.value = 'v7';
    select.dispatchEvent(new Event('change', { bubbles: true }));
    await settleAsync();
    expect(statusPlate()).toBeNull();
    expect(host.textContent).toContain('anchor');
  });
});
