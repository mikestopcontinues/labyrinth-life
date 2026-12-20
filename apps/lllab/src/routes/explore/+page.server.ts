import { loadManifest } from '$lib/server/manifestLoader';
import { formatBytes } from '$lib/server/dataRoot';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = async ({ depends }) => {
  depends('lllab:data');
  const manifest = await loadManifest();
  return {
    manifest: {
      ...manifest,
      datasets: manifest.datasets.map((d) => ({
        ...d,
        sizeLabel: d.size !== null ? formatBytes(d.size) : '—',
      })),
    },
  };
};
