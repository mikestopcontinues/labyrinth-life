import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  cancelRoleJob,
  enqueueEvaluateCustomRole,
  enqueueGenerateRoleIdeas,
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

function stubFetchOk(payload: unknown = { ok: true }): RecordedCall[] {
  const calls: RecordedCall[] = [];
  vi.stubGlobal(
    'fetch',
    vi.fn((input: string | URL | Request, init?: RequestInit) => {
      const url =
        typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      calls.push({
        url,
        method: init?.method ?? 'GET',
        headers: new Headers(init?.headers),
        body: typeof init?.body === 'string' ? init.body : undefined,
      });
      return Promise.resolve(
        new Response(JSON.stringify(payload), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      );
    }),
  );
  return calls;
}

describe('lllab client API boundary', () => {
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

  it('routes GET endpoints with proper query/path encoding and Accept headers', async () => {
    const calls = stubFetchOk({});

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

  it('serializes JSON bodies and HTTP methods for POST and DELETE endpoints', async () => {
    const calls = stubFetchOk({ ok: true });

    const baseAxes = {
      board: 'open',
      turn_order: 'choice',
      hazards: 'physical-only',
      void_rule: 'optional-swap',
      hazard_move: 'stop',
      luck: 'draw3-keep3',
      sanctuary_slot: 'none',
      sanctuary_mode: 'none',
      command: 'canon3',
      rules_weight: 4,
    } as const;

    await fetchConfigDetails(['k1', 'k2']);
    await fetchTunerNeighborhood(['k1']);
    await submitPriorityTargetRequest({ axes: baseAxes, players: 3, target: 24 });
    await submitPriorityTargetRequests([
      { axes: { ...baseAxes, board: 'pm9' }, players: 2, target: 20 },
    ]);
    await recordHumanRoleRating({ raterName: 'Mike', roleKey: 'base-001::r', rating1To5: 5 });
    await undoHumanRoleRating({ raterName: 'Mike', roleKey: 'base-001::r' });
    await saveSweepConfig({ version: 1 });
    await saveRoleExplorerBrowserState({ filter: 'all' });
    await enqueueEvaluateCustomRole({ cardId: 'base-001', customText: 'maze poet' });
    await enqueueGenerateRoleIdeas({ cardIds: ['base-001'], ideasPerCard: 4 });
    await cancelRoleJob('job/42');

    expect(calls.map((c) => `${c.method} ${c.url}`)).toEqual([
      'POST /api/rules/details',
      'POST /api/rules/tuner',
      'POST /api/priority',
      'POST /api/priority/batch',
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
    expect(calls[10]?.body).toBeUndefined();
    expect(calls[10]?.headers.get('Content-Type')).toBeNull();
  });
});
