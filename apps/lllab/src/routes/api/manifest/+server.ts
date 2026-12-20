import { json } from '@sveltejs/kit';
import { loadManifest } from '$lib/server/manifestLoader';
import type { RequestHandler } from './$types';

export const GET: RequestHandler = async () => {
  const manifest = await loadManifest();
  return json(manifest, {
    headers: {
      'Cache-Control': 'no-store',
    },
  });
};
