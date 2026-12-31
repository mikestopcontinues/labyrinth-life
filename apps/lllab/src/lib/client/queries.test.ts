import { beforeEach, describe, expect, it, vi } from 'vitest';

const queryRegistrations = vi.hoisted(() => [] as { readonly key: string }[]);

vi.mock('@solidjs/router', () => ({
  query: <T extends (...args: never[]) => unknown>(fn: T, key: string) => {
    queryRegistrations.push({ key });
    const wrapped = (...args: Parameters<T>) => fn(...args);
    return Object.assign(wrapped, { key, keyFor: () => key });
  },
}));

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
} from './queries';

describe('lllab router query bindings', () => {
  beforeEach(() => {
    for (const fn of Object.values(apiMocks)) {
      fn.mockReset();
    }
  });

  it('registers stable unique cache keys for all 14 route queries', () => {
    const keys = queryRegistrations.map((r) => r.key);
    expect(keys).toEqual([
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
    expect(new Set(keys).size).toBe(keys.length);
  });

  it('delegates zero-argument queries directly to their API fetchers', async () => {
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
    await expect(getOverviewQuery()).resolves.toEqual({ overview: true });
    await expect(getRulesCalibrationQuery()).resolves.toEqual({ modelName: 'cqr-v3' });
    await expect(getLoopsQuery()).resolves.toEqual({ loops: [] });
    await expect(getRoleStudioQuery()).resolves.toEqual({ auditSource: 'drop' });
    await expect(getHumanRoleRaterQuery()).resolves.toEqual({ pool: null });
    await expect(getSweepQuery()).resolves.toEqual({ configExists: true });
    await expect(getAblationsQuery()).resolves.toEqual({ ready: true });
    await expect(getSoloRulesReportQuery()).resolves.toEqual({ title: 'Solo' });

    expect(apiMocks.fetchManifest).toHaveBeenCalledTimes(1);
    expect(apiMocks.fetchOverviewData).toHaveBeenCalledTimes(1);
    expect(apiMocks.fetchRulesCalibrationData).toHaveBeenCalledTimes(1);
    expect(apiMocks.fetchLoopsData).toHaveBeenCalledTimes(1);
    expect(apiMocks.fetchRoleStudioData).toHaveBeenCalledTimes(1);
    expect(apiMocks.fetchHumanRoleRaterData).toHaveBeenCalledTimes(1);
    expect(apiMocks.fetchSweepData).toHaveBeenCalledTimes(1);
    expect(apiMocks.fetchAblationsData).toHaveBeenCalledTimes(1);
    expect(apiMocks.fetchSoloRulesReport).toHaveBeenCalledTimes(1);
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
    await getIconStudioQuery('charm');
    expect(apiMocks.fetchIconStudioData).toHaveBeenNthCalledWith(1, null);
    expect(apiMocks.fetchIconStudioData).toHaveBeenNthCalledWith(2, 'charm');

    await getSoloQuery();
    await getSoloQuery('v7');
    expect(apiMocks.fetchSoloData).toHaveBeenNthCalledWith(1, null);
    expect(apiMocks.fetchSoloData).toHaveBeenNthCalledWith(2, 'v7');

    await getSoloSweepConfigQuery();
    await getSoloSweepConfigQuery('bayes-wave6');
    expect(apiMocks.fetchSoloSweepConfig).toHaveBeenNthCalledWith(1, null);
    expect(apiMocks.fetchSoloSweepConfig).toHaveBeenNthCalledWith(2, 'bayes-wave6');

    await getDynamicPageQuery('rules-v10-calibration');
    expect(apiMocks.fetchDynamicPage).toHaveBeenCalledWith('rules-v10-calibration');
  });
});
