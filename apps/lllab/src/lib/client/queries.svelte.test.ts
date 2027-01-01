import { beforeEach, describe, expect, it, vi } from 'vitest';

const apiMocks = vi.hoisted(() => ({
  fetchAblationsData: vi.fn(),
  fetchDynamicPage: vi.fn(),
  fetchHumanRoleRaterData: vi.fn(),
  fetchIconStudioData: vi.fn(),
  fetchLoopsData: vi.fn(),
  fetchManifest: vi.fn(),
  fetchOverviewData: vi.fn(),
  fetchRoleStudioData: vi.fn(),
  fetchRulesCalibrationData: vi.fn(),
  fetchRulesData: vi.fn(),
  fetchSoloData: vi.fn(),
  fetchSoloRulesReport: vi.fn(),
  fetchSoloSweepConfig: vi.fn(),
  fetchSweepData: vi.fn(),
}));

vi.mock('~/lib/client/api', () => apiMocks);

import {
  ablationsQuerySpec,
  dynamicPageQuerySpec,
  getAblationsQuery,
  getDynamicPageQuery,
  getHumanRoleRaterQuery,
  getIconStudioQuery,
  getLoopsQuery,
  getManifestQuery,
  getOverviewQuery,
  getRoleStudioQuery,
  getRulesCalibrationQuery,
  getRulesQuery,
  getSoloQuery,
  getSoloRulesReportQuery,
  getSoloSweepConfigQuery,
  getSweepQuery,
  humanRoleRaterQuerySpec,
  iconStudioQuerySpec,
  loopsQuerySpec,
  manifestQuerySpec,
  overviewQuerySpec,
  resetQueryCache,
  revalidateQueries,
  roleStudioQuerySpec,
  rulesCalibrationQuerySpec,
  rulesQuerySpec,
  soloQuerySpec,
  soloRulesReportQuerySpec,
  soloSweepConfigQuerySpec,
  sweepQuerySpec,
} from './queries.svelte';

describe('lllab Runes query cache bindings', () => {
  beforeEach(() => {
    resetQueryCache();
    for (const fn of Object.values(apiMocks)) {
      fn.mockReset();
    }
  });

  it('registers stable unique base keys for all 14 route queries', () => {
    const baseKeys = [
      manifestQuerySpec().baseKey,
      overviewQuerySpec().baseKey,
      rulesQuerySpec().baseKey,
      rulesCalibrationQuerySpec().baseKey,
      loopsQuerySpec().baseKey,
      roleStudioQuerySpec().baseKey,
      humanRoleRaterQuerySpec().baseKey,
      iconStudioQuerySpec().baseKey,
      sweepQuerySpec().baseKey,
      ablationsQuerySpec().baseKey,
      soloQuerySpec().baseKey,
      soloRulesReportQuerySpec().baseKey,
      soloSweepConfigQuerySpec().baseKey,
      dynamicPageQuerySpec('slug-1').baseKey,
    ];
    expect(baseKeys).toEqual([
      'lllab:manifest',
      'lllab:overview',
      'lllab:rules',
      'lllab:rules-calibration',
      'lllab:loops',
      'lllab:roles',
      'lllab:role-rate',
      'lllab:icons',
      'lllab:sweep',
      'lllab:ablations',
      'lllab:solo',
      'lllab:solo-rules-report',
      'lllab:solo-sweep-config',
      'lllab:page',
    ]);
    expect(new Set(baseKeys).size).toBe(baseKeys.length);
  });

  it('delegates zero-argument queries, deduplicates cached reads, and invalidates by baseKey', async () => {
    apiMocks.fetchManifest.mockResolvedValue({ fingerprint: 'm1' });
    apiMocks.fetchOverviewData.mockResolvedValue({ overview: true });
    apiMocks.fetchRulesCalibrationData.mockResolvedValue({ modelName: 'cqr-v3' });
    apiMocks.fetchLoopsData.mockResolvedValue({ loops: [] });
    apiMocks.fetchRoleStudioData.mockResolvedValue({ auditSource: 'drop' });
    apiMocks.fetchHumanRoleRaterData.mockResolvedValue({ pool: null });
    apiMocks.fetchSweepData.mockResolvedValue({ configExists: true });
    apiMocks.fetchAblationsData.mockResolvedValue({ ready: true });
    apiMocks.fetchSoloRulesReport.mockResolvedValue({ title: 'Solo' });

    await expect(getManifestQuery()).resolves.toEqual({ fingerprint: 'm1' });
    await expect(getManifestQuery()).resolves.toEqual({ fingerprint: 'm1' });
    expect(apiMocks.fetchManifest).toHaveBeenCalledTimes(1);

    revalidateQueries(['lllab:manifest']);
    apiMocks.fetchManifest.mockResolvedValue({ fingerprint: 'm2' });
    await expect(getManifestQuery()).resolves.toEqual({ fingerprint: 'm2' });
    expect(apiMocks.fetchManifest).toHaveBeenCalledTimes(2);

    await expect(getOverviewQuery()).resolves.toEqual({ overview: true });
    await expect(getRulesCalibrationQuery()).resolves.toEqual({ modelName: 'cqr-v3' });
    await expect(getLoopsQuery()).resolves.toEqual({ loops: [] });
    await expect(getRoleStudioQuery()).resolves.toEqual({ auditSource: 'drop' });
    await expect(getHumanRoleRaterQuery()).resolves.toEqual({ pool: null });
    await expect(getSweepQuery()).resolves.toEqual({ configExists: true });
    await expect(getAblationsQuery()).resolves.toEqual({ ready: true });
    await expect(getSoloRulesReportQuery()).resolves.toEqual({ title: 'Solo' });
  });

  it('forwards default null and explicit parameters for parameterized queries', async () => {
    apiMocks.fetchRulesData.mockResolvedValue({ ready: true });
    apiMocks.fetchIconStudioData.mockResolvedValue({ permutations: null });
    apiMocks.fetchSoloData.mockResolvedValue({ ready: true });
    apiMocks.fetchSoloSweepConfig.mockResolvedValue({ configExists: false });
    apiMocks.fetchDynamicPage.mockResolvedValue({ spec: null });

    await getRulesQuery();
    await getRulesQuery('mp');
    expect(apiMocks.fetchRulesData).toHaveBeenNthCalledWith(1, null);
    expect(apiMocks.fetchRulesData).toHaveBeenNthCalledWith(2, 'mp');

    await getIconStudioQuery();
    await getIconStudioQuery('logic');
    expect(apiMocks.fetchIconStudioData).toHaveBeenNthCalledWith(1, null);
    expect(apiMocks.fetchIconStudioData).toHaveBeenNthCalledWith(2, 'logic');

    await getSoloQuery();
    await getSoloQuery('bayes-wave6');
    expect(apiMocks.fetchSoloData).toHaveBeenNthCalledWith(1, null);
    expect(apiMocks.fetchSoloData).toHaveBeenNthCalledWith(2, 'bayes-wave6');

    await getSoloSweepConfigQuery();
    await getSoloSweepConfigQuery('bayes-wave6');
    expect(apiMocks.fetchSoloSweepConfig).toHaveBeenNthCalledWith(1, null);
    expect(apiMocks.fetchSoloSweepConfig).toHaveBeenNthCalledWith(2, 'bayes-wave6');

    await getDynamicPageQuery('custom-report');
    expect(apiMocks.fetchDynamicPage).toHaveBeenCalledWith('custom-report');
  });

  it('does not leave slot.loading stranded true when revalidateQueries fires during an unmounted prefetch', async () => {
    let resolveFirst: ((value: { fingerprint: string }) => void) | undefined;
    apiMocks.fetchManifest.mockImplementationOnce(
      () =>
        new Promise<{ fingerprint: string }>((resolve) => {
          resolveFirst = resolve;
        }),
    );

    const spec = manifestQuerySpec();
    const pending = getManifestQuery();
    const slot = spec.store.slot(spec.key);
    expect(slot.loading).toBe(true);

    // Invalidating clears inFlight; settling P1 with no superseding fetch must still clear loading.
    revalidateQueries(['lllab:manifest']);
    resolveFirst?.({ fingerprint: 'stale-1' });
    await pending;
    expect(slot.loading).toBe(false);
    expect(slot.inFlight).toBeNull();
  });
});
