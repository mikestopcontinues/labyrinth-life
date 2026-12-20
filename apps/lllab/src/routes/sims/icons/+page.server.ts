import { loadIconStudioData } from '$lib/server/audienceLoader';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = async ({ depends }) => {
  depends('lllab:data');
  const data = await loadIconStudioData();
  return data;
};
