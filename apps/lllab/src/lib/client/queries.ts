import { query } from '@solidjs/router';
import type { DatasetEpoch } from '~/lib/domain/schemas';
import {
  fetchAblationsData,
  fetchDynamicPage,
  fetchHumanRoleRaterData,
  fetchIconStudioData,
  fetchLoopsData,
  fetchManifest,
  fetchOverviewData,
  fetchRoleStudioData,
  fetchRulesCalibrationData,
  fetchRulesData,
  fetchSoloData,
  fetchSoloRulesReport,
  fetchSoloSweepConfig,
  fetchSweepData,
} from '~/lib/client/api';
import type { SoloDatasetKey } from '~/lib/domain/solo';

export const getManifestQuery = query(() => fetchManifest(), 'lllab:manifest');
export const getOverviewQuery = query(
  (configKey: string | null = null) => fetchOverviewData(configKey),
  'lllab:overview',
);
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
export const getAblationsQuery = query(() => fetchAblationsData(), 'lllab:ablations');
export const getSoloQuery = query(
  (dataset: SoloDatasetKey | null = null) => fetchSoloData(dataset),
  'lllab:solo',
);
export const getSoloRulesReportQuery = query(
  () => fetchSoloRulesReport(),
  'lllab:solo-rules-report',
);
export const getSoloSweepConfigQuery = query(
  (dataset: SoloDatasetKey | null = null) => fetchSoloSweepConfig(dataset),
  'lllab:solo-sweep-config',
);
export const getDynamicPageQuery = query((slug: string) => fetchDynamicPage(slug), 'lllab:page');
