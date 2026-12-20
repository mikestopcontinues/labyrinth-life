import { loadRoleStudioData } from '$lib/server/audienceLoader';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = async ({ depends, url }) => {
  depends('lllab:data');
  const data = await loadRoleStudioData();
  return {
    ...data,
    focusId: url.searchParams.get('focus'),
  };
};
