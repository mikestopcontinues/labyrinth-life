import type { StartMiddleware } from '@solidjs/vite-plugin';
import { loadManifest } from '~/lib/server/manifestLoader';

const middleware: StartMiddleware = async (event, next) => {
  const url = new URL(event.request.url);
  if (url.pathname === '/api/manifest' && event.request.method === 'GET') {
    const manifest = await loadManifest();
    return new Response(JSON.stringify(manifest), {
      status: 200,
      headers: {
        'content-type': 'application/json; charset=utf-8',
        'cache-control': 'no-store',
      },
    });
  }
  return next();
};

export default middleware;
