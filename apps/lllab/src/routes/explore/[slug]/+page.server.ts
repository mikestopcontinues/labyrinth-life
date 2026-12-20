import { error } from '@sveltejs/kit';
import { loadDynamicPage } from '$lib/server/manifestLoader';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = async ({ depends, params }) => {
  depends('lllab:data');
  const spec = await loadDynamicPage(params.slug);
  if (!spec) {
    throw error(404, `No dynamic peer page found for "${params.slug}"`);
  }
  return { spec };
};
