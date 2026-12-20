import { loadManifest } from '$lib/server/manifestLoader';
import type { LayoutServerLoad } from './$types';

export const load: LayoutServerLoad = async ({ depends }) => {
  depends('lllab:data');
  const manifest = await loadManifest();
  return {
    manifest,
  };
};
