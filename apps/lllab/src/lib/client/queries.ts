import { query } from '@solidjs/router';
import type { DatasetEpoch } from '~/lib/domain/schemas';
import {
  fetchDynamicPage,
  fetchHumanRoleRaterData,
  fetchIconStudioData,
  fetchLoopsData,
  fetchManifest,
  fetchOverviewData,
  fetchRoleStudioData,
  fetchRulesCalibrationData,
  fetchRulesData,
  fetchSweepData,
} from '~/lib/server/rpc';

export const getManifestQuery = query(() => fetchManifest(), 'lllab:manifest');
export const getOverviewQuery = query(() => fetchOverviewData(), 'lllab:overview');
export const getRulesQuery = query(
  (epoch: DatasetEpoch | null = null) => fetchRulesData(epoch),
  'lllab:rules',
);
export const getRulesCalibrationQuery = query(
  () => fetchRulesCalibrationData(),
  'lllab:rules-calibration',
);
export const getLoopsQuery = query(() => fetchLoopsData(), 'lllab:loops');
export const getRoleStudioQuery = query(() => fetchRoleStudioData(), 'lllab:roles');
export const getHumanRoleRaterQuery = query(() => fetchHumanRoleRaterData(), 'lllab:role-rate');
export const getIconStudioQuery = query(
  (initialPower: string | null = null) => fetchIconStudioData(initialPower),
  'lllab:icons',
);
export const getSweepQuery = query(() => fetchSweepData(), 'lllab:sweep');
export const getDynamicPageQuery = query((slug: string) => fetchDynamicPage(slug), 'lllab:page');
