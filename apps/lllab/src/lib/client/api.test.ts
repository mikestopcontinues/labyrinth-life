import { afterEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_SWEEP_CONFIG } from '~/lib/domain/sweep';
import {
  cancelRoleJob,
  enqueueEvaluateCustomRole,
  enqueueGenerateRoleIdeas,
  evaluateRoleDeckHealth,
  evaluateTargetOverrides,
  fetchAblationsData,
  fetchConfigDetails,
  fetchDynamicPage,
  fetchHumanRoleRaterData,
  fetchIconCandidatesForPower,
  fetchIconStudioData,
  fetchLoopsData,
  fetchManifest,
  fetchOverviewData,
  fetchPriorityRequests,
  fetchRoleStudioData,
  fetchRulesCalibrationData,
  fetchRulesData,
  fetchSoloData,
  fetchSoloRulesReport,
  fetchSweepData,
  fetchTunerNeighborhood,
  listRoleJobs,
  recordHumanRoleRating,
  saveRoleExplorerBrowserState,
  saveSweepConfig,
  submitPriorityTargetRequest,
  submitPriorityTargetRequests,
  undoHumanRoleRating,
} from './api';

interface RecordedCall {
  readonly url: string;
  readonly method: string;
  readonly headers: Headers;
  readonly body: string | undefined;
}

const BASE_AXES = {
  board: 'open',
  hazard_move: 'stop',
  fresh_hex: 'off',
  goal_swap: 'draw2-pick1',
  sanctuary_slot: 'none',
  sanctuary_mode: 'none',
  luck: 'draw3-keep3',
  philosophy_mode: 'discard-blind-top',
  command: 'canon3',
  stealth_mode: 'white-only',
  charm_mode: 'flip-only',
  chapters_mode: 'off',
  side_hustle_mode: 'off',
  greed_reinvention: 'on',
  rules_weight: 4,
} as const;

const SAMPLE_RECORD = {
  key: 'open|choice|opt',
  id: 'r1',
  label: 'Open · Choice',
  tags: [],
  coherent: true,
  okAll: true,
  axes: BASE_AXES,
  ai: {
    raw: 84,
    raw246: 84,
    eb246: 84,
    eb5: 84,
    avgN: 36,
    skill: 78,
    pacing: 90,
    arc: 82,
    fairness: 86,
    turns: 36,
    p95: 50,
    sdPct: 1,
    lossPct: 9,
    ded: 0.02,
    vl: 0.2,
  },
  audience: {
    coalition: 7.7,
    bggNorm100: 94,
    coreBgg: 7.9,
    addrBgg: 7.6,
    buyerBgg: 7.5,
    churnPct: 1.4,
    strategy24p: 7.4,
    social46p: 7.3,
    lossAversion: 0.04,
    teachMin: 5.5,
    weight: 2.1,
    playTimeMin: 30,
    sweetMaxP: 5,
    bestAt: 'Best: 3P/4P',
    paretoAudience: true,
    frictions: [],
    cohorts: [],
    poll: [],
  },
  jointScore: 88.5,
  jointScore5p: 88.5,
  cells: [],
  jointParetoStd: true,
};

const EMPTY_RATER_SUMMARY = {
  totalRatingsCount: 0,
  distinctRatersCount: 0,
  distinctRolesRatedCount: 0,
  sharedAnchorInterRaterCorrelation: null,
  mutualOverlapCount: 0,
  mutualOverlapInterRaterCorrelation: null,
  mutualOverlapWithinAiPairwisePct: null,
  overallHumanModelPairwiseConcordancePct: null,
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
};

const SAMPLE_ROLE_HEALTH = {
  objective: {
    totalObjective100: 78.2,
    meanContextualUtility100: 80.1,
    klPenaltyTotal: 1.4,
    klByAxis: { ontology: 0.01 },
    collisionPenaltyTotal: 0.5,
  },
  distributions: {
    shares: { ontology: {}, worldLayer: {}, register: {}, comedicDevice: {}, humanDomain: {} },
    counts: { ontology: {}, worldLayer: {}, register: {}, comedicDevice: {}, humanDomain: {} },
  },
  repeatedStems: [],
  cardIdsByStem: {},
  activeTiersByCardId: {},
  modifiedCount: 0,
};

const SAMPLE_PRIORITY_REQ = {
  id: 'req-1',
  axes: BASE_AXES,
  players: 3,
  target: 24,
  minGames: 16,
  requestedAt: '2026-12-28T00:00:00Z',
  cellKey: 'open|choice|3|24',
};

const SAMPLE_RATING_ENTRY = {
  raterName: 'Mike',
  raterSlug: 'mike',
  roleKey: 'base-001::r',
  cardId: 'base-001',
  flatName: 'maze poet',
  rating1To5: 5,
  ratedAt: '2026-12-28T00:00:00Z',
};

const SAMPLE_EVAL_JOB = {
  id: 'job-eval-1',
  kind: 'evaluate_custom_role',
  status: 'queued',
  priority: 1,
  progress: null,
  error: null,
  workerPid: null,
  createdAt: '2026-12-28T00:00:00Z',
  startedAt: null,
  updatedAt: '2026-12-28T00:00:00Z',
  finishedAt: null,
  payload: { cardId: 'base-001', customText: 'maze poet' },
  result: null,
};

const SAMPLE_GEN_JOB = {
  id: 'job-gen-1',
  kind: 'generate_role_ideas',
  status: 'queued',
  priority: 1,
  progress: null,
  error: null,
  workerPid: null,
  createdAt: '2026-12-28T00:00:00Z',
  startedAt: null,
  updatedAt: '2026-12-28T00:00:00Z',
  finishedAt: null,
  payload: { cardIds: ['base-001'], ideasPerCard: 4 },
  result: null,
};

function stubFetchRouter(responder: (url: string, method: string) => unknown): RecordedCall[] {
  const calls: RecordedCall[] = [];
  vi.stubGlobal(
    'fetch',
    vi.fn((input: string | URL | Request, init?: RequestInit) => {
      const url =
        typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      const method = init?.method ?? 'GET';
      calls.push({
        url,
        method,
        headers: new Headers(init?.headers),
        body: typeof init?.body === 'string' ? init.body : undefined,
      });
      return Promise.resolve(
        new Response(JSON.stringify(responder(url, method)), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      );
    }),
  );
  return calls;
}

describe('lllab client API boundary with Valibot runtime validation', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('extracts structured JSON error messages and falls back to HTTP status for non-JSON failures', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(() =>
        Promise.resolve(
          new Response(JSON.stringify({ error: 'Invalid ruleset key' }), { status: 400 }),
        ),
      ),
    );
    await expect(fetchManifest()).rejects.toThrow('Invalid ruleset key');

    vi.stubGlobal(
      'fetch',
      vi.fn(() => Promise.resolve(new Response('<html>502 Bad Gateway</html>', { status: 502 }))),
    );
    await expect(fetchManifest()).rejects.toThrow('API 502: /api/manifest');
  });

  it('rejects malformed payloads at runtime with contextual endpoint and field paths', async () => {
    stubFetchRouter((url) => {
      if (url === '/api/manifest') return { dataDir: 123 };
      if (url === '/api/rules/target-overrides') return { record: { bad: true } };
      if (url === '/api/roles/health') return { objective: 'not-an-object' };
      return null;
    });

    await expect(fetchManifest()).rejects.toThrow(
      /Invalid API response from \/api\/manifest at dataDir:/,
    );
    await expect(evaluateTargetOverrides('k1', { '2': 22 })).rejects.toThrow(
      /Invalid API response from \/api\/rules\/target-overrides at record/,
    );
    await expect(
      evaluateRoleDeckHealth({ chosenOption: {}, chosenFlatName: {}, customPrint: {} }),
    ).rejects.toThrow(/Invalid API response from \/api\/roles\/health at objective/);
  });

  it('validates and routes all GET endpoints with proper query/path encoding and Accept headers', async () => {
    const calls = stubFetchRouter((url) => {
      if (url === '/api/manifest') {
        return {
          dataDir: '/tmp/lab',
          fingerprint: 'fp1',
          screens: {
            overview: 'a',
            rules: 'b',
            progress: 'c',
            ablations: 'd',
            solo: 'e',
            roles: 'f',
            roleRate: 'g',
            icons: 'h',
            manifest: 'i',
          },
          updatedAt: null,
          datasets: [],
          pages: [],
          hasManifestFile: false,
        };
      }
      if (url === '/api/overview') {
        return {
          ruleset: {
            ready: false,
            epoch: 'mp',
            model: null,
            generatedAt: null,
            bayesianRun: null,
            defaultKey: null,
            candidates: [],
            initialDetails: {},
          },
          sweep: { config: DEFAULT_SWEEP_CONFIG, status: null, pendingPriorityCount: 0 },
          audience: {
            roles: {
              totalCards: 120,
              meanScore: null,
              tierCounts: null,
              workingBaselineObjective: null,
              backupEditedCount: 0,
              backupCustomCount: 0,
              backupQueuedCount: 0,
              backupSavedAt: null,
            },
            icons: null,
          },
          rater: { poolSize: 0, totalRatings: 0, ratersCount: 0, updatedAt: null },
          reports: { rulesCount: 0, audienceCount: 0 },
        };
      }
      if (url === '/api/loops') {
        return { loops: null, loopsMtime: null, datasets: [], dataDir: '/tmp/lab' };
      }
      if (url.startsWith('/api/rules/calibration')) {
        return {
          modelName: null,
          generatedAt: null,
          cqrCalibrationSummary: null,
          rulesCalibration: {
            corpusSummary: null,
            groupedCvBenchmarks: [],
            conformalCoverageAudit: [],
            rankStability: null,
            cohorts: [],
            coalitionWeights: null,
            bggEmpiricalCorpus: null,
          },
        };
      }
      if (url.startsWith('/api/rules')) {
        return {
          ready: true,
          epoch: 'mp',
          availableEpochs: ['mp'],
          bayesianRun: null,
          model: 'v12',
          sourceFile: 'mp-sweep.sqlite',
          records: [SAMPLE_RECORD],
          topPeakKey: SAMPLE_RECORD.key,
          initialDetails: {},
          activeSweepConfig: DEFAULT_SWEEP_CONFIG,
          generatedAt: '2026-12-28T00:00:00Z',
        };
      }
      if (url === '/api/priority') return [SAMPLE_PRIORITY_REQ];
      if (url === '/api/roles/studio') {
        return {
          audit: null,
          auditSource: 'missing',
          writersRoom: null,
          writersRoomMtime: null,
          setGradient: null,
          workingBaselineAudit: null,
          initialDeckHealth: SAMPLE_ROLE_HEALTH,
          roleStudies: {
            externalBacktest: null,
            longitudinalFatigue: null,
            cardRanking: null,
            categoryCalibration: null,
          },
        };
      }
      if (url === '/api/roles/rater') {
        return {
          pool: null,
          store: { version: 1, updatedAt: '2026-12-28T00:00:00Z', ratings: [] },
          summary: EMPTY_RATER_SUMMARY,
        };
      }
      if (url.startsWith('/api/icons/studio')) {
        return {
          permutations: null,
          permutationsMtime: null,
          iconStudies: { iconAudit: null, legibilityAudit: null },
        };
      }
      if (url.startsWith('/api/icons/candidates/')) {
        return { power: 'know-how', candidates: [] };
      }
      if (url.startsWith('/api/pages/')) return { spec: null };
      if (url === '/api/sweep') {
        return {
          config: DEFAULT_SWEEP_CONFIG,
          configExists: false,
          configMtimeIso: null,
          status: null,
          statusMtimeIso: null,
          dataDir: '/tmp/lab',
        };
      }
      if (url.startsWith('/api/roles/jobs')) {
        return {
          worker: {
            alive: false,
            pid: null,
            startedAt: null,
            heartbeatAt: null,
            currentJobId: null,
          },
          jobs: [],
        };
      }
      if (url === '/api/solo/rules-report') return null;
      if (url.startsWith('/api/solo')) {
        return {
          ready: false,
          dataset: 'wave5',
          availableDatasets: ['wave5'],
          datasetLabels: { wave5: 'Wave 5' },
          sourceFile: 'solo-wave5.sqlite',
          updatedAt: null,
          run: null,
          configs: [],
          ablations: [],
          audienceStudyLabel: null,
          audienceByArchetype: {},
          audienceByVariant: {},
          audienceCalibration: null,
          convergenceByArchetype: {},
          rulesReport: null,
        };
      }
      if (url === '/api/ablations') {
        return { ready: false, updatedAt: null, index: [], experiments: [] };
      }
      return {};
    });

    await fetchManifest();
    await fetchOverviewData();
    await fetchLoopsData();
    await fetchRulesData();
    await fetchRulesData('mp');
    await fetchRulesCalibrationData();
    await fetchPriorityRequests();
    await fetchRoleStudioData();
    await fetchHumanRoleRaterData();
    await fetchIconStudioData();
    await fetchIconStudioData('know-how');
    await fetchIconCandidatesForPower('know-how');
    await fetchDynamicPage('report 1/a');
    await fetchSweepData();
    await listRoleJobs();
    await listRoleJobs(15);
    await fetchSoloData();
    await fetchSoloData('wave5');
    await fetchSoloRulesReport();
    await fetchAblationsData();

    expect(calls.map((c) => c.url)).toEqual([
      '/api/manifest',
      '/api/overview',
      '/api/loops',
      '/api/rules',
      '/api/rules?epoch=mp',
      '/api/rules/calibration',
      '/api/priority',
      '/api/roles/studio',
      '/api/roles/rater',
      '/api/icons/studio',
      '/api/icons/studio?power=know-how',
      '/api/icons/candidates/know-how',
      '/api/pages/report%201%2Fa',
      '/api/sweep',
      '/api/roles/jobs?limit=40',
      '/api/roles/jobs?limit=15',
      '/api/solo',
      '/api/solo?dataset=wave5',
      '/api/solo/rules-report',
      '/api/ablations',
    ]);
    for (const c of calls) {
      expect(c.method).toBe('GET');
      expect(c.headers.get('Accept')).toBe('application/json');
      expect(c.headers.get('Content-Type')).toBeNull();
    }
  });

  it('validates and serializes JSON bodies and HTTP methods for POST and DELETE endpoints', async () => {
    const calls = stubFetchRouter((url, method) => {
      if (url === '/api/rules/details') return {};
      if (url === '/api/rules/tuner') {
        return { records: [], details: {}, synthesizedKeys: [] };
      }
      if (url === '/api/rules/target-overrides') {
        return {
          record: SAMPLE_RECORD,
          detail: null,
          isOverridden: true,
          activeTargets: [22, 20, 18, 16],
          overrideSummary: {
            dAi5: -0.5,
            dBgg: -0.02,
            dJoint5: -0.4,
            dTurns: -1.5,
            activeTargets: [22, 20, 18, 16],
          },
        };
      }
      if (url === '/api/priority') {
        return { request: SAMPLE_PRIORITY_REQ, deduplicated: false, pendingCount: 1 };
      }
      if (url === '/api/priority/batch') {
        return {
          requests: [SAMPLE_PRIORITY_REQ],
          addedCount: 1,
          deduplicatedCount: 0,
          pendingCount: 1,
        };
      }
      if (url === '/api/roles/health') return SAMPLE_ROLE_HEALTH;
      if (url === '/api/roles/rater' && method === 'POST') {
        return {
          store: { version: 1, updatedAt: '2026-12-28T00:00:00Z', ratings: [SAMPLE_RATING_ENTRY] },
          entry: SAMPLE_RATING_ENTRY,
          summary: EMPTY_RATER_SUMMARY,
        };
      }
      if (url === '/api/roles/rater' && method === 'DELETE') {
        return {
          store: { version: 1, updatedAt: '2026-12-28T00:00:00Z', ratings: [] },
          summary: EMPTY_RATER_SUMMARY,
        };
      }
      if (url === '/api/sweep') {
        return { ok: true, config: DEFAULT_SWEEP_CONFIG, totalConfigs: 120 };
      }
      if (url === '/api/roles/browser-state') return { ok: true, skippedEmpty: true };
      if (url === '/api/roles/jobs/eval') {
        return { job: SAMPLE_EVAL_JOB, deduplicated: false };
      }
      if (url === '/api/roles/jobs/generate') {
        return { job: SAMPLE_GEN_JOB, deduplicated: false };
      }
      if (url.endsWith('/cancel')) return null;
      return {};
    });

    await fetchConfigDetails(['k1', 'k2']);
    await fetchTunerNeighborhood(['k1']);
    await evaluateTargetOverrides(SAMPLE_RECORD.key, { '2': 22 });
    await submitPriorityTargetRequest({ axes: BASE_AXES, players: 3, target: 24 });
    await submitPriorityTargetRequests([
      { axes: { ...BASE_AXES, board: 'pm18' }, players: 2, target: 20 },
    ]);
    await evaluateRoleDeckHealth({
      chosenOption: { 'base-001': 2 },
      chosenFlatName: {},
      customPrint: {},
    });
    await recordHumanRoleRating({ raterName: 'Mike', roleKey: 'base-001::r', rating1To5: 5 });
    await undoHumanRoleRating({ raterName: 'Mike', roleKey: 'base-001::r' });
    await saveSweepConfig(DEFAULT_SWEEP_CONFIG);
    await saveRoleExplorerBrowserState({ filter: 'all' });
    await enqueueEvaluateCustomRole({ cardId: 'base-001', customText: 'maze poet' });
    await enqueueGenerateRoleIdeas({ cardIds: ['base-001'], ideasPerCard: 4 });
    await cancelRoleJob('job/42');

    expect(calls.map((c) => `${c.method} ${c.url}`)).toEqual([
      'POST /api/rules/details',
      'POST /api/rules/tuner',
      'POST /api/rules/target-overrides',
      'POST /api/priority',
      'POST /api/priority/batch',
      'POST /api/roles/health',
      'POST /api/roles/rater',
      'DELETE /api/roles/rater',
      'POST /api/sweep',
      'POST /api/roles/browser-state',
      'POST /api/roles/jobs/eval',
      'POST /api/roles/jobs/generate',
      'POST /api/roles/jobs/job%2F42/cancel',
    ]);
    expect(calls[0]?.headers.get('Content-Type')).toBe('application/json');
    expect(calls[0]?.body).toBe(JSON.stringify({ keys: ['k1', 'k2'] }));
    expect(calls[12]?.body).toBeUndefined();
    expect(calls[12]?.headers.get('Content-Type')).toBeNull();
  });
});
