import { createRoot, flush } from 'solid-js';
import * as v from 'valibot';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RoleStudioPayloadSchema } from '~/lib/domain/apiSchemas';
import { HumanPpiCalibrationSummarySchema } from '~/lib/domain/humanRoleRaterSchemas';
import type { GenerateRoleIdeasJob, RoleJobsSnapshot } from '~/lib/domain/jobs';

const mockListRoleJobs = vi.fn<(limit?: number) => Promise<RoleJobsSnapshot>>();
const mockEnqueueGenerate = vi.fn();

vi.mock('~/lib/client/api', () => ({
  listRoleJobs: (limit?: number) => mockListRoleJobs(limit),
  cancelRoleJob: vi.fn(),
  enqueueEvaluateCustomRole: vi.fn(),
  enqueueGenerateRoleIdeas: (...args: unknown[]) => mockEnqueueGenerate(...args),
}));

vi.mock('@solidjs/router', () => ({
  revalidate: vi.fn(),
}));

vi.mock('~/lib/client/queries', () => ({
  getRoleStudioQuery: Object.assign(
    vi.fn(() => Promise.resolve({})),
    { key: 'lllab:roles' },
  ),
}));

import { useRoleJobs } from './useRoleJobs';

function makeGenJob(
  id: string,
  status: GenerateRoleIdeasJob['status'],
  error: string | null = null,
): GenerateRoleIdeasJob {
  return {
    id,
    kind: 'generate_role_ideas',
    status,
    priority: 1,
    payload: { cardIds: ['base-001'], ideasPerCard: 6, activeFlatNamesByCard: {} },
    progress: null,
    result: status === 'succeeded' ? { ideasAddedTotal: 6, cardsUpdated: 1 } : null,
    error,
    workerPid: null,
    createdAt: '2026-12-30T19:00:00.000Z',
    startedAt: null,
    finishedAt: status === 'failed' || status === 'succeeded' ? '2026-12-30T19:00:05.000Z' : null,
    updatedAt: '2026-12-30T19:00:05.000Z',
  };
}

const IDLE_WORKER: RoleJobsSnapshot['worker'] = {
  alive: false,
  pid: null,
  startedAt: null,
  heartbeatAt: null,
  currentJobId: null,
};

function createHarness() {
  let api!: ReturnType<typeof useRoleJobs>;
  let dispose!: () => void;
  createRoot((d) => {
    dispose = d;
    api = useRoleJobs({ onEvaluatedCustomRole: vi.fn() });
  });
  return { api, dispose };
}

const disposers: (() => void)[] = [];

beforeEach(() => {
  localStorage.clear();
  mockListRoleJobs.mockReset();
  mockEnqueueGenerate.mockReset();
});

afterEach(() => {
  while (disposers.length > 0) disposers.pop()?.();
});

describe('useRoleJobs failed Generate Ideas persistence', () => {
  it('surfaces the latest failed generate_role_ideas error across reloads until dismissed', async () => {
    const failed = makeGenJob('job-fail-1', 'failed', 'Anthropic quota exceeded');
    mockListRoleJobs.mockResolvedValue({ worker: IDLE_WORKER, jobs: [failed] });

    const first = createHarness();
    disposers.push(first.dispose);
    first.api.hydrateAppliedJobs();
    await first.api.refreshJobs(true);
    expect(first.api.genError()).toBe('Anthropic quota exceeded');

    // Simulated reload before dismissing: error remains visible!
    const reloaded = createHarness();
    disposers.push(reloaded.dispose);
    reloaded.api.hydrateAppliedJobs();
    await reloaded.api.refreshJobs(true);
    expect(reloaded.api.genError()).toBe('Anthropic quota exceeded');

    // Explicit dismissal records job ID and suppresses it on future reloads.
    reloaded.api.dismissGenError();
    flush();
    expect(reloaded.api.genError()).toBeNull();

    const afterDismiss = createHarness();
    disposers.push(afterDismiss.dispose);
    afterDismiss.api.hydrateAppliedJobs();
    await afterDismiss.api.refreshJobs(true);
    expect(afterDismiss.api.genError()).toBeNull();
  });

  it('hides older failures when a newer generate_role_ideas job succeeded or is running', async () => {
    const olderFail = makeGenJob('job-old-fail', 'failed', 'Old error');
    const newerOk = makeGenJob('job-new-ok', 'succeeded', null);
    mockListRoleJobs.mockResolvedValue({ worker: IDLE_WORKER, jobs: [newerOk, olderFail] });

    const h1 = createHarness();
    disposers.push(h1.dispose);
    h1.api.hydrateAppliedJobs();
    await h1.api.refreshJobs(true);
    expect(h1.api.genError()).toBeNull();

    const newerRunning = makeGenJob('job-new-run', 'running', null);
    mockListRoleJobs.mockResolvedValue({ worker: IDLE_WORKER, jobs: [newerRunning, olderFail] });
    const h2 = createHarness();
    disposers.push(h2.dispose);
    h2.api.hydrateAppliedJobs();
    await h2.api.refreshJobs(true);
    expect(h2.api.genError()).toBeNull();
  });

  it('tracks newly failing jobs during live polling and bounds dismissed IDs to 20', async () => {
    const liveFail = makeGenJob('job-live-fail', 'failed', 'Gemini HTTP 500');
    mockListRoleJobs.mockResolvedValue({ worker: IDLE_WORKER, jobs: [liveFail] });

    const preSeeded = Array.from({ length: 22 }, (_, i) => `old-${i}`);
    localStorage.setItem('lllab-dismissed-role-gen-errors-v1', JSON.stringify(preSeeded));

    const h = createHarness();
    disposers.push(h.dispose);
    h.api.hydrateAppliedJobs();
    await h.api.refreshJobs(false);
    expect(h.api.genError()).toBe('Gemini HTTP 500');

    h.api.dismissGenError();
    flush();
    const stored = JSON.parse(
      localStorage.getItem('lllab-dismissed-role-gen-errors-v1') ?? '[]',
    ) as string[];
    expect(stored).toHaveLength(20);
    expect(stored.at(-1)).toBe('job-live-fail');
  });
});

describe('prompt-v2 audit schema compatibility', () => {
  it('accepts optional prompt-v2 extra fields on audit and PPI calibration payloads', () => {
    const studioParsed = v.safeParse(RoleStudioPayloadSchema, {
      audit: {
        studyId: 'prompt-v2',
        ranked120: [
          {
            deckRank: 1,
            id: 'base-001',
            blindCode: 'R01',
            powers: ['logic', 'gusto'],
            flatName: 'Clockwork Clerk',
            printName: 'clockwork\nclerk',
            tier: 'solid_keeper',
            minClearanceMm: 1.4,
            wasInInitial18Clinic: false,
            iterateVotesOutOf4: 0,
            iterateVoters: [],
            deckComposite100: 82.0,
            meanRaw10: 7.5,
            meanPunch10: 7.8,
            meanAppeal10: 7.6,
            raw10: { grok: 7.1, fable: 7.5, astra: 7.9, carbon: 7.2, decision2: 7.6 },
            punch10: { grok: 7.4, fable: 7.9, astra: 8.1, carbon: 7.6, decision2: 7.8 },
            appeal10: { grok: 7.2, fable: 7.7, astra: 7.8, carbon: 7.5, decision2: 7.7 },
            notes: { carbon: 'Clean wording.' },
            isRubricAnchor: true,
            blindEvaluated: true,
          },
        ],
      },
      auditSource: 'drop',
      writersRoom: null,
      writersRoomMtime: null,
      setGradient: null,
      workingBaselineAudit: null,
      initialDeckHealth: null,
      canonicalTileLoops: null,
      roleStudies: {
        externalBacktest: null,
        longitudinalFatigue: null,
        cardRanking: null,
        categoryCalibration: null,
      },
    });
    expect(studioParsed.success).toBe(true);

    const ppiParsed = v.safeParse(HumanPpiCalibrationSummarySchema, {
      totalRatingsCount: 240,
      distinctRatersCount: 2,
      distinctRolesRatedCount: 120,
      sharedAnchorInterRaterCorrelation: -0.55,
      mutualOverlapCount: 120,
      mutualOverlapInterRaterCorrelation: 0.31,
      mutualOverlapWithinAiPairwisePct: 74.1,
      overallHumanModelPairwiseConcordancePct: 58.2,
      raters: [],
      ppiByRegister: [],
      ppiByOntology: [],
      ppiByWorldLayer: [],
      ppiBySyntacticFrame: [],
      humanLovedSleepers: [],
      modelOverratedFalsePositives: [],
      deconfoundedCraftVsFamiliarity: null,
      consensusClassics: [],
      consensusAiBreakthroughs: [],
      unanimousAiSlop: [],
      coldReaderBlindSpots: [],
      coldReaderSleepers: [],
      heldOut90LocoConcordancePct: 57.5,
      all120LocoConcordancePct: 59.1,
      promptFnv1a64: '0x1234abcd5678ef90',
    });
    expect(ppiParsed.success).toBe(true);
  });
});
