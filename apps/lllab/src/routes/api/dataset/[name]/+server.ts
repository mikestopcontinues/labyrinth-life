import { error } from '@sveltejs/kit';
import { readFile } from 'node:fs/promises';
import { getDataDir, safeResolve } from '$lib/server/dataRoot';
import { loadManifest } from '$lib/server/manifestLoader';
import type { RequestHandler } from './$types';

export const GET: RequestHandler = async ({ params }) => {
  const filename = params.name;
  if (!/^[a-z0-9._-]+\.json$/i.test(filename)) {
    throw error(400, 'Invalid dataset filename');
  }
  const manifest = await loadManifest();
  const known = manifest.datasets.some((d) => d.file === filename);
  if (!known && filename !== 'manifest.json') {
    throw error(404, 'Dataset not registered in lllab-data/');
  }
  const full = safeResolve(getDataDir(), filename);
  if (!full) throw error(400, 'Invalid path');
  try {
    const content = await readFile(full, 'utf8');
    return new Response(content, {
      headers: {
        'Content-Type': 'application/json; charset=utf-8',
        'Cache-Control': 'no-store',
      },
    });
  } catch {
    throw error(404, 'Dataset file missing');
  }
};
