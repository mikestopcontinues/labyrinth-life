import { loadJointDataset } from '$lib/server/jointLoader';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = async ({ depends, url }) => {
  depends('lllab:data');
  const joint = await loadJointDataset();
  const initialKey = url.searchParams.get('key');

  if (!joint) {
    return {
      ready: false as const,
      records: [],
      generatedAt: null,
      initialKey: null,
    };
  }

  return {
    ready: true as const,
    records: joint.dataset.records,
    generatedAt: joint.dataset.generatedAt,
    initialKey,
  };
};
