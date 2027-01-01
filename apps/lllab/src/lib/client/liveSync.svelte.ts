import { createContext } from 'svelte';
import * as v from 'valibot';
import {
  diffScreenFingerprints,
  getRouteSyncTarget,
  ScreenFingerprintsSchema,
  type ScreenFingerprints,
} from '~/lib/domain/syncRouting';
import { revalidateQueries } from './queryCache.svelte';

const ManifestPingSchema = v.object({
  fingerprint: v.string(),
  screens: ScreenFingerprintsSchema,
  updatedAt: v.nullable(v.string()),
});

type SyncStatus = 'synced' | 'checking' | 'updated' | 'offline';

export interface LiveSyncController {
  readonly fingerprint: string;
  readonly updatedAt: string | null;
  readonly status: SyncStatus;
  readonly lastChecked: string | null;
  seed(fingerprint: string, updatedAt: string | null, screens?: ScreenFingerprints): void;
  start(intervalMs?: number): void;
  stop(): void;
  onNavigate(pathname: string): void;
  check(forceReload: boolean): Promise<void>;
}

/**
 * Per-app Runes instance factory for live data synchronization.
 * Created inside the root layout and shared via `setLiveSyncContext` (never module-scope signals).
 */
export function createLiveSyncController(): LiveSyncController {
  let fingerprint = $state('');
  let updatedAt = $state<string | null>(null);
  let status = $state<SyncStatus>('synced');
  let lastChecked = $state<string | null>(null);

  let screenFps: Partial<ScreenFingerprints> = {};
  const staleKeys = new Set<string>();
  let timer: ReturnType<typeof setInterval> | null = null;
  let flashTimer: ReturnType<typeof setTimeout> | null = null;
  let active = false;
  let checkSeq = 0;
  let activeController: AbortController | null = null;

  function flashUpdated(): void {
    status = 'updated';
    if (flashTimer) clearTimeout(flashTimer);
    flashTimer = setTimeout(() => {
      flashTimer = null;
      if (status === 'updated') status = 'synced';
    }, 2500);
  }

  async function check(forceReload: boolean): Promise<void> {
    const seq = ++checkSeq;
    activeController?.abort();
    const controller = typeof AbortController !== 'undefined' ? new AbortController() : null;
    activeController = controller;
    if (forceReload) {
      status = 'checking';
    }
    try {
      const res = await fetch('/api/manifest', {
        cache: 'no-store',
        ...(controller ? { signal: controller.signal } : {}),
      });
      if (seq !== checkSeq) return;
      if (!res.ok) {
        status = 'offline';
        return;
      }
      const rawJson: unknown = await res.json();
      if (seq !== checkSeq) return;
      const parsed = v.safeParse(ManifestPingSchema, rawJson);
      if (!parsed.success) {
        status = 'offline';
        return;
      }
      const data = parsed.output;
      lastChecked = new Date().toLocaleTimeString([], {
        hour: '2-digit',
        minute: '2-digit',
        second: '2-digit',
      });

      const pathname = typeof window !== 'undefined' ? window.location.pathname : '/';
      const prevScreens = screenFps;
      screenFps = { ...data.screens };
      fingerprint = data.fingerprint;
      updatedAt = data.updatedAt;

      if (forceReload) {
        const target = getRouteSyncTarget(pathname);
        const keys = [...new Set([...target.queryKeys, 'lllab:manifest'])];
        for (const k of keys) staleKeys.delete(k);
        revalidateQueries(keys);
        flashUpdated();
        return;
      }

      const diff = diffScreenFingerprints(prevScreens, data.screens, pathname);
      for (const k of diff.markStaleForLater) {
        staleKeys.add(k);
      }

      if (diff.revalidateNow.length > 0) {
        for (const k of diff.revalidateNow) staleKeys.delete(k);
        revalidateQueries([...diff.revalidateNow]);
        flashUpdated();
        return;
      }

      if (status !== 'synced') {
        status = 'synced';
      }
    } catch {
      if (seq !== checkSeq) return;
      status = 'offline';
    } finally {
      if (activeController === controller) {
        activeController = null;
      }
    }
  }

  return {
    get fingerprint() {
      return fingerprint;
    },
    get updatedAt() {
      return updatedAt;
    },
    get status() {
      return status;
    },
    get lastChecked() {
      return lastChecked;
    },
    seed(fp: string, updAt: string | null, screens?: ScreenFingerprints): void {
      if (!fingerprint) {
        fingerprint = fp;
        updatedAt = updAt;
        if (screens) {
          screenFps = { ...screens };
        }
      }
    },
    start(intervalMs = 8000): void {
      if (active || typeof window === 'undefined') return;
      active = true;
      timer = setInterval(() => {
        if (document.hidden) return;
        void check(false);
      }, intervalMs);
    },
    stop(): void {
      active = false;
      checkSeq += 1;
      activeController?.abort();
      activeController = null;
      if (timer) {
        clearInterval(timer);
        timer = null;
      }
      if (flashTimer) {
        clearTimeout(flashTimer);
        flashTimer = null;
      }
    },
    onNavigate(pathname: string): void {
      if (staleKeys.size === 0) return;
      const target = getRouteSyncTarget(pathname);
      const due: string[] = [];
      for (const qk of target.queryKeys) {
        if (staleKeys.delete(qk)) {
          due.push(qk);
        }
      }
      if (due.length > 0) {
        revalidateQueries(due);
      }
    },
    check,
  };
}

const [getLiveSyncContext, setLiveSyncContextInternal] = createContext<LiveSyncController>();

export { setLiveSyncContextInternal as setLiveSyncContext };

export function useLiveSync(): LiveSyncController {
  return getLiveSyncContext();
}
