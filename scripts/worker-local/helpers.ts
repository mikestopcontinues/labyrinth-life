import assert from 'node:assert/strict';
import { execFileSync, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as v from 'valibot';
import {
  initSync,
  room_legal_actions_json,
} from '../../crates/lablife-worker/pkg/lablife_worker.js';
import {
  initSync as initEngineWasmSync,
  WasmSoloSession,
} from '../../packages/engine/dist-wasm/lablife_wasm.js';

let workerWasmInitialized = false;
let engineWasmInitialized = false;

export function generateSoloReplayJson(
  presetId: string,
  seed: string,
  steps = 2,
): { readonly json: string; readonly actionCount: number } {
  if (!engineWasmInitialized) {
    const wasmPath = path.join(repoRoot, 'packages/engine/dist-wasm/lablife_wasm_bg.wasm');
    initEngineWasmSync({ module: fs.readFileSync(wasmPath) });
    engineWasmInitialized = true;
  }
  const session = new WasmSoloSession(seed, presetId);
  try {
    for (let i = 0; i < steps; i += 1) {
      if (session.is_game_over()) break;
      const legal = v.parse(v.array(v.unknown()), JSON.parse(session.legal_actions_json(4)));
      const first = legal[0];
      assert.ok(first !== undefined, `Expected legal action for solo preset ${presetId}`);
      session.apply_action_json(JSON.stringify(first));
    }
    return { json: session.to_replay_json(), actionCount: session.action_count() };
  } finally {
    session.free();
  }
}

export function getRoomLegalActions(
  seed: string,
  maxPlayers: number,
  committedActions: readonly unknown[] = [],
  limit = 16,
): unknown[] {
  if (!workerWasmInitialized) {
    const wasmPath = path.join(repoRoot, 'crates/lablife-worker/pkg/lablife_worker_bg.wasm');
    initSync({ module: fs.readFileSync(wasmPath) });
    workerWasmInitialized = true;
  }
  const raw = room_legal_actions_json(
    seed,
    maxPlayers,
    undefined,
    undefined,
    JSON.stringify(committedActions),
    limit,
  );
  return v.parse(v.array(v.unknown()), JSON.parse(raw));
}

export const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
export const wranglerBin = path.join(repoRoot, 'node_modules/.bin/wrangler');
export const workerConfig = path.join(repoRoot, 'crates/lablife-worker/wrangler.jsonc');

export function readContractRulesetSchemaVersion(): number {
  const typesPath = path.join(repoRoot, 'packages/contract/src/generated/types.ts');
  const text = fs.readFileSync(typesPath, 'utf8');
  const match = /export const RULESET_SCHEMA_VERSION = (\d+) as const;/.exec(text);
  assert.ok(match?.[1], 'Could not read RULESET_SCHEMA_VERSION from generated contract');
  return Number(match[1]);
}

export const healthSchema = v.object({
  ok: v.literal(true),
  service: v.literal('lablife-worker'),
  rulesetSchemaVersion: v.number(),
});

export const deckSchema = v.object({
  seed: v.string(),
  specHash: v.string(),
  source: v.string(),
  config: v.object({
    maxDelta: v.number(),
    maxTries: v.number(),
    spanValue: v.number(),
    exitValue: v.number(),
  }),
  cards: v.array(v.unknown()),
});

export const deckListSchema = v.object({
  decks: v.array(v.object({ seed: v.string() })),
});

export const modelsListSchema = v.object({
  models: v.array(v.object({ id: v.string(), sha256: v.string() })),
});

export const replayMetaSchema = v.object({
  id: v.string(),
  rulesetSchemaVersion: v.number(),
  actionCount: v.number(),
});

export const replayRecordSchema = v.object({
  id: v.string(),
  createdAt: v.string(),
  replay: v.object({
    ruleset: v.object({
      deck: v.object({ market: v.string() }),
      powers: v.object({ creativity: v.string() }),
    }),
  }),
});

export const soloReplayRecordSchema = v.object({
  id: v.string(),
  createdAt: v.string(),
  replay: v.object({
    seed: v.string(),
    config: v.record(v.string(), v.unknown()),
    mpRulesetHint: v.record(v.string(), v.unknown()),
    actions: v.array(v.unknown()),
  }),
});

const roomSeatSchema = v.object({
  seatIndex: v.number(),
  playerName: v.string(),
  connected: v.boolean(),
});

export const roomSnapshotSchema = v.object({
  roomId: v.string(),
  seed: v.string(),
  maxPlayers: v.number(),
  targetPoints: v.number(),
  ruleset: v.record(v.string(), v.unknown()),
  seats: v.array(roomSeatSchema),
  actionSeq: v.number(),
});

export const roomInitResponseSchema = v.object({
  snapshot: roomSnapshotSchema,
  inviteToken: v.pipe(v.string(), v.minLength(32)),
  seatIndex: v.optional(v.number()),
  seatToken: v.optional(v.pipe(v.string(), v.minLength(32))),
});

export const errorBodySchema = v.object({
  error: v.string(),
});

export const wsTypeOnlySchema = v.object({
  type: v.string(),
});

export const roomJoinResponseSchema = v.object({
  snapshot: roomSnapshotSchema,
  seatIndex: v.number(),
  seatToken: v.pipe(v.string(), v.minLength(32)),
});

export const roomEventsListSchema = v.object({
  roomId: v.string(),
  actionSeq: v.number(),
  hasMore: v.boolean(),
  actions: v.array(
    v.object({
      seq: v.number(),
      seatIndex: v.number(),
      action: v.record(v.string(), v.unknown()),
    }),
  ),
});

export const wsFrameSchema = v.object({
  type: v.string(),
  snapshot: roomSnapshotSchema,
});

export const wsAuthOkFrameSchema = v.object({
  type: v.literal('auth-ok'),
  seatIndex: v.nullable(v.number()),
  snapshot: roomSnapshotSchema,
});

export const wsSeatJoinedFrameSchema = v.object({
  type: v.literal('seat-joined'),
  seatIndex: v.number(),
  seatToken: v.pipe(v.string(), v.minLength(32)),
  snapshot: roomSnapshotSchema,
});

export const wsErrorFrameSchema = v.object({
  type: v.literal('room-error'),
  status: v.number(),
  error: v.string(),
});

export function parseJsonString<T extends v.BaseSchema<unknown, unknown, v.BaseIssue<unknown>>>(
  schema: T,
  raw: string,
): v.InferOutput<T> {
  const parsed: unknown = JSON.parse(raw);
  return v.parse(schema, parsed);
}

export function getFreePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const addr = srv.address();
      if (!addr || typeof addr === 'string') {
        srv.close();
        reject(new Error('failed to allocate free TCP port'));
        return;
      }
      const { port } = addr;
      srv.close(() => resolve(port));
    });
  });
}

export async function stopChildProcess(proc: ChildProcess, graceMs = 2_000): Promise<void> {
  if (proc.exitCode !== null || proc.signalCode !== null) return;
  await new Promise<void>((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      clearTimeout(escalateTimer);
      clearTimeout(fallbackTimer);
      proc.off('exit', finish);
      proc.off('close', finish);
      resolve();
    };
    proc.once('exit', finish);
    proc.once('close', finish);
    const escalateTimer = setTimeout(() => {
      if (proc.exitCode === null && proc.signalCode === null) {
        try {
          proc.kill('SIGKILL');
        } catch {
          // Process may have exited between the status check and SIGKILL.
        }
      }
    }, graceMs);
    const fallbackTimer = setTimeout(finish, graceMs + 2_000);
    escalateTimer.unref();
    fallbackTimer.unref();
    try {
      const signaled = proc.kill('SIGTERM');
      if (!signaled && (proc.exitCode !== null || proc.signalCode !== null)) {
        finish();
      }
    } catch {
      finish();
    }
  });
}

export function runWrangler(args: readonly string[]): void {
  execFileSync(wranglerBin, [...args], {
    cwd: repoRoot,
    env: { ...process.env, WRANGLER_HIDE_BANNER: 'true', WRANGLER_SEND_METRICS: 'false' },
    stdio: 'pipe',
  });
}

export async function pollUntil<T>(
  check: () => Promise<T | null | undefined | false> | T | null | undefined | false,
  options: { readonly timeoutMs?: number; readonly intervalMs?: number; readonly label: string },
): Promise<T> {
  const timeoutMs = options.timeoutMs ?? 10_000;
  const intervalMs = options.intervalMs ?? 25;
  const deadline = Date.now() + timeoutMs;
  while (true) {
    // Sequential polling awaits until the condition holds or deadline expires.
    // oxlint-disable-next-line no-await-in-loop
    const value = await check();
    if (value !== null && value !== undefined && value !== false) {
      return value;
    }
    if (Date.now() >= deadline) {
      throw new Error(`Timed out after ${String(timeoutMs)}ms waiting for ${options.label}`);
    }
    // oxlint-disable-next-line no-await-in-loop
    await new Promise((resolve) => setTimeout(resolve, intervalMs));
  }
}

export async function waitForHealth(
  baseUrl: string,
  proc: ChildProcess,
  logs: readonly string[],
): Promise<void> {
  await pollUntil(
    async () => {
      if (proc.exitCode !== null) {
        throw new Error(
          `wrangler dev exited early (code ${String(proc.exitCode)}):\n${logs.join('')}`,
        );
      }
      try {
        const res = await fetch(`${baseUrl}/api/health`);
        return res.ok;
      } catch {
        return false;
      }
    },
    {
      timeoutMs: 30_000,
      intervalMs: 100,
      label: `wrangler dev health at ${baseUrl}\n${logs.join('')}`,
    },
  );
}

export async function waitForRoomAfterWsClose(
  baseUrl: string,
  roomId: string,
  sockets: readonly WebSocket[],
  expectedActionSeq: number,
  inviteToken: string,
): Promise<v.InferOutput<typeof roomSnapshotSchema>> {
  return pollUntil(
    async () => {
      if (sockets.some((ws) => ws.readyState !== WebSocket.CLOSED)) {
        return false;
      }
      const res = await fetch(`${baseUrl}/api/rooms/${encodeURIComponent(roomId)}`, {
        headers: { 'X-Room-Invite': inviteToken },
      });
      if (!res.ok) return false;
      const snap = v.parse(roomSnapshotSchema, await res.json());
      return snap.actionSeq === expectedActionSeq ? snap : false;
    },
    {
      timeoutMs: 10_000,
      intervalMs: 25,
      label: `room '${roomId}' DO barrier after WebSocket close (actionSeq=${String(expectedActionSeq)})`,
    },
  );
}

export function collectWsUntil(
  ws: WebSocket,
  predicate: (raw: string) => boolean,
  timeoutMs = 10_000,
): Promise<{ readonly matched: string; readonly all: readonly string[] }> {
  return new Promise((resolve, reject) => {
    const received: string[] = [];
    const timer = setTimeout(() => {
      ws.removeEventListener('message', onMsg);
      ws.removeEventListener('error', onErr);
      reject(
        new Error(
          `WebSocket message timeout after ${String(timeoutMs)}ms; received=${JSON.stringify(received)}`,
        ),
      );
    }, timeoutMs);
    const onMsg = (ev: MessageEvent) => {
      const raw = typeof ev.data === 'string' ? ev.data : String(ev.data);
      received.push(raw);
      if (predicate(raw)) {
        clearTimeout(timer);
        ws.removeEventListener('message', onMsg);
        ws.removeEventListener('error', onErr);
        resolve({ matched: raw, all: received });
      }
    };
    const onErr = () => {
      clearTimeout(timer);
      ws.removeEventListener('message', onMsg);
      ws.removeEventListener('error', onErr);
      reject(new Error('WebSocket error'));
    };
    ws.addEventListener('message', onMsg);
    ws.addEventListener('error', onErr);
  });
}

export function nextWsMessage(ws: WebSocket, timeoutMs = 5_000): Promise<string> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('WebSocket message timeout')), timeoutMs);
    const onMsg = (ev: MessageEvent) => {
      clearTimeout(timer);
      ws.removeEventListener('message', onMsg);
      ws.removeEventListener('error', onErr);
      resolve(typeof ev.data === 'string' ? ev.data : String(ev.data));
    };
    const onErr = () => {
      clearTimeout(timer);
      ws.removeEventListener('message', onMsg);
      ws.removeEventListener('error', onErr);
      reject(new Error('WebSocket error'));
    };
    ws.addEventListener('message', onMsg);
    ws.addEventListener('error', onErr);
  });
}

export function closeWsAndWait(ws: WebSocket, code?: number, reason?: string): Promise<void> {
  if (ws.readyState === WebSocket.CLOSED) return Promise.resolve();
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      ws.removeEventListener('close', onClose);
      resolve();
    }, 5_000);
    const onClose = () => {
      clearTimeout(timer);
      ws.removeEventListener('close', onClose);
      resolve();
    };
    ws.addEventListener('close', onClose);
    if (code === undefined) {
      ws.close();
    } else {
      ws.close(code, reason);
    }
  });
}

export function sendWsUpgradeRequest(
  port: number,
  reqPath: string,
  extraHeaders: Record<string, string> = {},
): Promise<{ readonly status: number; readonly upgraded: boolean }> {
  return new Promise((resolve, reject) => {
    const req = http.request({
      host: '127.0.0.1',
      port,
      path: reqPath,
      method: 'GET',
      headers: {
        Connection: 'Upgrade',
        Upgrade: 'websocket',
        'Sec-WebSocket-Key': 'dGhlIHNhbXBsZSBub25jZQ==',
        'Sec-WebSocket-Version': '13',
        ...extraHeaders,
      },
    });
    req.on('upgrade', (_res, socket) => {
      socket.destroy();
      resolve({ status: 101, upgraded: true });
    });
    req.on('response', (res) => {
      res.resume();
      res.on('end', () => {
        resolve({ status: res.statusCode ?? 0, upgraded: false });
      });
    });
    req.on('error', reject);
    req.end();
  });
}
