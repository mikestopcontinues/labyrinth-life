import { query } from '@solidjs/router';
import type { DatasetEpoch } from '~/lib/domain/schemas';
import {
  fetchDynamicPage,
  fetchFrontierData,
  fetchHumanRoleRaterData,
  fetchIconStudioData,
  fetchLoopsData,
  fetchManifest,
  fetchRoleStudioData,
  fetchSimsData,
  fetchSweepData,
  fetchTunerData,
} from '~/lib/server/rpc';

export const getManifestQuery = query(() => fetchManifest(), 'lllab:manifest');
export const getFrontierQuery = query(
  (epoch: DatasetEpoch | null = null) => fetchFrontierData(epoch),
  'lllab:frontier',
);
export const getTunerQuery = query(
  (epoch: DatasetEpoch | null = null) => fetchTunerData(epoch),
  'lllab:tuner',
);
export const getLoopsQuery = query(() => fetchLoopsData(), 'lllab:loops');
export const getSimsQuery = query(() => fetchSimsData(), 'lllab:sims');
export const getRoleStudioQuery = query(() => fetchRoleStudioData(), 'lllab:roles');
export const getHumanRoleRaterQuery = query(() => fetchHumanRoleRaterData(), 'lllab:role-rate');
export const getIconStudioQuery = query(
  (initialPower: string | null = null) => fetchIconStudioData(initialPower),
  'lllab:icons',
);
export const getSweepQuery = query(() => fetchSweepData(), 'lllab:sweep');
export const getDynamicPageQuery = query((slug: string) => fetchDynamicPage(slug), 'lllab:page');
