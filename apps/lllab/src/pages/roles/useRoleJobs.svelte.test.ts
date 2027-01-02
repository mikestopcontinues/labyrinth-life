import { flushSync } from 'svelte';
import * as v from 'valibot';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { RoleItem } from '~/lib/client/roleStudioState';
import { RoleStudioPayloadSchema } from '~/lib/domain/apiSchemas';
import { HumanPpiCalibrationSummarySchema } from '~/lib/domain/humanRoleRaterSchemas';
import {
  RoleJobsSnapshotSchema,
  type EvaluateCustomRoleJob,
  type GenerateRoleIdeasJob,
  type RoleJobsSnapshot,
} from '~/lib/domain/jobs';

const mockListRoleJobs = vi.fn<(limit?: number) => Promise<RoleJobsSnapshot>>();
const mockEnqueueGenerate = vi.fn();

vi.mock('~/lib/client/api', () => ({
  listRoleJobs: (limit?: number) => mockListRoleJobs(limit),
  cancelRoleJob: vi.fn(),
  enqueueEvaluateCustomRole: vi.fn(),
  enqueueGenerateRoleIdeas: (...args: unknown[]) => mockEnqueueGenerate(...args),
}));

vi.mock('~/lib/client/queries.svelte', () => ({
  prefetchQuery: vi.fn(() => Promise.resolve({})),
  revalidateQueries: vi.fn(),
  roleStudioQuerySpec: vi.fn(() => ({ key: 'lllab:roles', baseKey: 'lllab:roles' })),
}));

import { useRoleJobs } from './useRoleJobs.svelte';

function makeGenJob(
  id: string,
  status: GenerateRoleIdeasJob['status'],
  error: string | null = null,
  createdAt = '2026-12-30T19:00:00.000Z',
  updatedAt = createdAt,
): GenerateRoleIdeasJob {
  return {
    id,
    kind: 'generate_role_ideas',
    status,
    priority: 0,
    payload: { cardIds: ['base-001'], ideasPerCard: 6, activeFlatNamesByCard: {} },
    progress: null,
    result: status === 'succeeded' ? { ideasAddedTotal: 6, cardsUpdated: 1 } : null,
    error,
    workerPid: null,
    createdAt,
    startedAt: null,
    finishedAt: status === 'failed' || status === 'succeeded' ? updatedAt : null,
    updatedAt,
  };
}

function makeEvalJob(id: string, createdAt: string): EvaluateCustomRoleJob {
  return {
    id,
    kind: 'evaluate_custom_role',
    status: 'succeeded',
    priority: 10,
    payload: { cardId: 'base-001', customText: 'clockwork clerk' },
    progress: null,
    result: {
      cardId: 'base-001',
      savedOption: {
        optionNumber: 2,
        isOriginal: false,
        flatName: 'clockwork clerk',
        printName: 'clockwork\nclerk',
        minClearanceMm: 1.4,
        composite100: 80,
        deltaVsOriginal100: 0,
        meanPunch10: 7.5,
        meanAppeal10: 7.5,
        raw10: { grok: 7, fable: 7, astra: 7, carbon: 7, decision2: 7 },
        notes: {},
      },
      formatted: {
        flatName: 'clockwork clerk',
        printName: 'clockwork\nclerk',
        minClearanceMm: 1.4,
        lineCount: 2,
        preservedExplicitLineBreaks: false,
      },
      elapsedMs: 1200,
      optionCountOnCard: 2,
    },
    error: null,
    workerPid: null,
    createdAt,
    startedAt: null,
    finishedAt: createdAt,
    updatedAt: createdAt,
  };
}

const IDLE_WORKER: RoleJobsSnapshot['worker'] = {
  alive: false,
  pid: null,
  startedAt: null,
  heartbeatAt: null,
  currentJobId: null,
};

function makeMinimalRole(id: string): RoleItem {
  return {
    deckRank: 1,
    id,
    blindCode: 'R01',
    powers: ['logic', 'gusto'],
    flatName: 'Clockwork Clerk',
    printName: 'clockwork\nclerk',
    tier: 'solid_keeper',
    minClearanceMm: 1.4,
    wasInInitial18Clinic: false,
    iterateVotesOutOf4: 0,
    iterateVoters: [],
    deckComposite100: 80,
    meanRaw10: 7.5,
    meanPunch10: 7.5,
    meanAppeal10: 7.5,
    raw10: { grok: 7, fable: 7, astra: 7, carbon: 7, decision2: 7 },
    punch10: { grok: 7, fable: 7, astra: 7, carbon: 7, decision2: 7 },
    appeal10: { grok: 7, fable: 7, astra: 7, carbon: 7, decision2: 7 },
    notes: {},
  };
}

function createHarness() {
  let api!: ReturnType<typeof useRoleJobs>;
  const dispose = $effect.root(() => {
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

describe('useRoleJobs failed Generate Ideas persistence (Svelte 5 Runes)', () => {
  it('surfaces the latest failed generate_role_ideas error across reloads until dismissed', async () => {
    const failed = makeGenJob(
      'job-fail-1',
      'failed',
      'Anthropic quota exceeded',
      '2026-12-30T19:05:00.000Z',
    );
    mockListRoleJobs.mockResolvedValue({ worker: IDLE_WORKER, jobs: [failed] });

    const first = createHarness();
    disposers.push(first.dispose);
    first.api.hydrateAppliedJobs();
    await first.api.refreshJobs(true);
    expect(first.api.genError).toBe('Anthropic quota exceeded');

    const reloaded = createHarness();
    disposers.push(reloaded.dispose);
    reloaded.api.hydrateAppliedJobs();
    await reloaded.api.refreshJobs(true);
    expect(reloaded.api.genError).toBe('Anthropic quota exceeded');

    reloaded.api.dismissGenError();
    flushSync();
    expect(reloaded.api.genError).toBeNull();

    const afterDismiss = createHarness();
    disposers.push(afterDismiss.dispose);
    afterDismiss.api.hydrateAppliedJobs();
    await afterDismiss.api.refreshJobs(true);
    expect(afterDismiss.api.genError).toBeNull();
  });

  it('selects newest generate job by createdAt even when out of order or interleaved with evals', async () => {
    const olderFail = makeGenJob('job-old-fail', 'failed', 'Old error', '2026-12-30T19:01:00.000Z');
    const newerOk = makeGenJob('job-new-ok', 'succeeded', null, '2026-12-30T19:04:00.000Z');
    const evalMid = makeEvalJob('eval-mid', '2026-12-30T19:03:00.000Z');

    mockListRoleJobs.mockResolvedValue({
      worker: IDLE_WORKER,
      jobs: [olderFail, evalMid, newerOk],
    });
    const h1 = createHarness();
    disposers.push(h1.dispose);
    h1.api.hydrateAppliedJobs();
    await h1.api.refreshJobs(true);
    expect(h1.api.genError).toBeNull();

    const olderOk = makeGenJob('job-old-ok', 'succeeded', null, '2026-12-30T19:00:00.000Z');
    const newerFail = makeGenJob(
      'job-new-fail',
      'failed',
      '  Latest timeout  ',
      '2026-12-30T19:06:00.000Z',
    );
    mockListRoleJobs.mockResolvedValue({
      worker: IDLE_WORKER,
      jobs: [evalMid, olderOk, newerFail],
    });
    const h2 = createHarness();
    disposers.push(h2.dispose);
    h2.api.hydrateAppliedJobs();
    await h2.api.refreshJobs(true);
    expect(h2.api.genError).toBe('Latest timeout');

    const activeRun = makeGenJob('job-run', 'running', null, '2026-12-30T18:59:00.000Z');
    mockListRoleJobs.mockResolvedValue({ worker: IDLE_WORKER, jobs: [newerFail, activeRun] });
    const h3 = createHarness();
    disposers.push(h3.dispose);
    h3.api.hydrateAppliedJobs();
    await h3.api.refreshJobs(true);
    expect(h3.api.genError).toBeNull();
  });

  it('prevents an in-flight initial load from re-applying an old failure after starting a new run', async () => {
    let resolveInitial!: (snap: RoleJobsSnapshot) => void;
    const initialPromise = new Promise<RoleJobsSnapshot>((resolve) => {
      resolveInitial = resolve;
    });
    const queuedRun = makeGenJob('job-new-queued', 'queued', null, '2026-12-30T19:10:00.000Z');
    const oldFail = makeGenJob(
      'job-old-fail',
      'failed',
      'Stale failure',
      '2026-12-30T19:01:00.000Z',
    );

    mockListRoleJobs
      .mockReturnValueOnce(initialPromise)
      .mockResolvedValueOnce({ worker: IDLE_WORKER, jobs: [queuedRun, oldFail] });
    mockEnqueueGenerate.mockResolvedValue({ job: queuedRun, deduplicated: false });

    const h = createHarness();
    disposers.push(h.dispose);
    h.api.hydrateAppliedJobs();

    const refreshTask = h.api.refreshJobs(true);
    const startTask = h.api.handleStartGenerateIdeas(
      [makeMinimalRole('base-001')],
      [makeMinimalRole('base-001')],
      (r) => r.flatName,
    );
    resolveInitial({ worker: IDLE_WORKER, jobs: [oldFail] });
    await Promise.all([refreshTask, startTask]);
    flushSync();

    expect(h.api.genError).toBeNull();
  });

  it('tracks newly failing jobs during live polling, trims whitespace, and bounds dismissed IDs to 20', async () => {
    const blankFail = makeGenJob('job-blank', 'failed', '   ', '2026-12-30T19:02:00.000Z');
    const liveFail = makeGenJob(
      'job-live-fail',
      'failed',
      '  Gemini HTTP 500  ',
      '2026-12-30T19:05:00.000Z',
    );
    mockListRoleJobs.mockResolvedValue({ worker: IDLE_WORKER, jobs: [blankFail, liveFail] });

    const preSeeded = Array.from({ length: 22 }, (_, i) => `old-${i}`);
    localStorage.setItem('lllab-dismissed-role-gen-errors-v1', JSON.stringify(preSeeded));

    const h = createHarness();
    disposers.push(h.dispose);
    h.api.hydrateAppliedJobs();
    await h.api.refreshJobs(false);
    expect(h.api.genError).toBe('Gemini HTTP 500');

    h.api.dismissGenError();
    flushSync();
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

  it('accepts pruned 3-model payloads (omitting grok and carbon) for both role jobs and studio audits', async () => {
    const threeModelEvalJob = makeEvalJob('eval-3m', '2027-01-02T16:00:00.000Z');
    const saved3m = {
      ...threeModelEvalJob.result!.savedOption,
      raw10: { fable: 7.5, astra: 7.9, decision2: 7.6 },
      notes: { fable: 'Sharp.', astra: 'Clear.' },
    };
    const job3m: EvaluateCustomRoleJob = {
      ...threeModelEvalJob,
      result: { ...threeModelEvalJob.result!, savedOption: saved3m },
    };

    const studio3m = v.safeParse(RoleStudioPayloadSchema, {
      audit: {
        studyId: 'frontier-3m',
        ranked120: [
          {
            ...makeMinimalRole('base-002'),
            iterateVotesOutOf4: 2,
            iterateVoters: ['fable', 'astra'],
            raw10: { fable: 7.5, astra: 7.9, decision2: 7.6 },
            punch10: { fable: 7.4, astra: 8.0, decision2: 7.6 },
            appeal10: { fable: 7.6, astra: 7.8, decision2: 7.6 },
            notes: { fable: 'Sharp.', astra: 'Clear.' },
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
    expect(studio3m.success).toBe(true);
    expect(
      v.safeParse(RoleJobsSnapshotSchema, { worker: IDLE_WORKER, jobs: [threeModelEvalJob] })
        .success,
    ).toBe(true);
    expect(
      v.safeParse(RoleJobsSnapshotSchema, { worker: IDLE_WORKER, jobs: [job3m] }).success,
    ).toBe(true);

    mockListRoleJobs.mockResolvedValue({ worker: IDLE_WORKER, jobs: [job3m] });
    const h = createHarness();
    disposers.push(h.dispose);
    h.api.hydrateAppliedJobs();
    await h.api.refreshJobs(true);
    expect(h.api.genError).toBeNull();
  });

  it('surfaces schema mismatches even while a job is running and auto-clears on recovery', async () => {
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    const runningGen = makeGenJob('job-running-1', 'running', null, '2027-01-02T16:00:00.000Z');
    mockListRoleJobs
      .mockResolvedValueOnce({ worker: IDLE_WORKER, jobs: [runningGen] })
      .mockRejectedValueOnce(
        new Error(
          'Invalid API response from /api/roles/jobs at jobs.0.result.savedOption.raw10.grok',
        ),
      )
      .mockResolvedValueOnce({ worker: IDLE_WORKER, jobs: [runningGen] });

    const h = createHarness();
    disposers.push(h.dispose);
    h.api.hydrateAppliedJobs();
    await h.api.refreshJobs(false);
    expect(h.api.isGenerating).toBe(true);
    expect(h.api.schemaError).toBeNull();

    await h.api.refreshJobs(false);
    expect(h.api.isGenerating).toBe(true);
    expect(h.api.schemaError).toContain('Invalid API response from /api/roles/jobs');
    expect(h.api.genError).toBeNull();
    expect(errSpy).toHaveBeenCalledTimes(1);

    await h.api.refreshJobs(false);
    expect(h.api.schemaError).toBeNull();
    errSpy.mockRestore();
  });
});
