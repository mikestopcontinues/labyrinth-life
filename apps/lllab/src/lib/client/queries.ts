import { query } from '@solidjs/router';
import {
  fetchDynamicPage,
  fetchFrontierData,
  fetchIconStudioData,
  fetchLoopsData,
  fetchManifest,
  fetchRoleStudioData,
  fetchSimsData,
  fetchTunerData,
} from '~/lib/server/rpc';

export const getManifestQuery = query(() => fetchManifest(), 'lllab:manifest');
export const getFrontierQuery = query(() => fetchFrontierData(), 'lllab:frontier');
export const getTunerQuery = query(() => fetchTunerData(), 'lllab:tuner');
export const getLoopsQuery = query(() => fetchLoopsData(), 'lllab:loops');
export const getSimsQuery = query(() => fetchSimsData(), 'lllab:sims');
export const getRoleStudioQuery = query(() => fetchRoleStudioData(), 'lllab:roles');
export const getIconStudioQuery = query(() => fetchIconStudioData(), 'lllab:icons');
export const getDynamicPageQuery = query((slug: string) => fetchDynamicPage(slug), 'lllab:page');
