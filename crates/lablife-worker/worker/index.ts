/**
 * Thin Cloudflare Workers entrypoint delegating deck generation, replay validation,
 * model manifest resolution, and GameRoom state transitions to `crates/lablife-worker`
 * Rust WASM (`wasm-bindgen --target web`) while binding D1 (`DB`), R2 (`MODELS_BUCKET`),
 * SQLite-backed Durable Objects (`GAME_ROOM`), and Playtest SPA Static Assets (`ASSETS`).
 */
import { initSync } from '../pkg/lablife_worker.js';
import wasmModule from '../pkg/lablife_worker_bg.wasm';
import { NO_STORE_HEADERS, jsonResponse, parseWasmError } from './http.js';
import { handleApiRoute } from './routes.js';

export { GameRoom } from './gameRoom.js';
export type {
  RoomEventsRpcResult,
  RoomRpcResult,
  RoomSeat,
  RoomSnapshot,
} from './gameRoom.js';

// Instantiate precompiled WebAssembly.Module once at isolate startup (zero per-request cost).
initSync({ module: wasmModule });

export default {
  async fetch(request: Request, env: Env, _ctx: ExecutionContext): Promise<Response> {
    const url = new URL(request.url);
    const path = url.pathname.replace(/\/$/, '') || '/';

    if (path !== '/api' && !path.startsWith('/api/')) {
      return env.ASSETS.fetch(request);
    }

    try {
      return await handleApiRoute(request, url, env, path);
    } catch (err) {
      const { status, error } = parseWasmError(err);
      console.error(
        JSON.stringify({
          event: 'worker_error',
          method: request.method,
          path,
          status,
          error,
        }),
      );
      return jsonResponse({ error }, status, path.startsWith('/api/rooms/') ? NO_STORE_HEADERS : {});
    }
  },
} satisfies ExportedHandler<Env>;
