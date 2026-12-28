import { revalidate } from '@solidjs/router';
import { createContext, createSignal, useContext } from 'solid-js';
import * as v from 'valibot';
import {
  diffScreenFingerprints,
  getRouteSyncTarget,
  ScreenFingerprintsSchema,
  type ScreenFingerprints,
} from '~/lib/domain/syncRouting';

const ManifestPingSchema = v.object({
  fingerprint: v.string(),
  screens: ScreenFingerprintsSchema,
  updatedAt: v.nullable(v.string()),
});

export type SyncStatus = 'synced' | 'checking' | 'updated' | 'offline';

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
 * Per-app instance factory for live data synchronization.
 * Created inside `AppShell` and shared through `LiveSyncContext` (never module-scope signals).
 */
export function createLiveSyncController(): LiveSyncController {
  const [fingerprint, setFingerprint] = createSignal<string>('');
  const [updatedAt, setUpdatedAt] = createSignal<string | null>(null);
  const [status, setStatus] = createSignal<SyncStatus>('synced');
  const [lastChecked, setLastChecked] = createSignal<string | null>(null);

  let screenFps: Partial<ScreenFingerprints> = {};
  const staleKeys = new Set<string>();
  let timer: ReturnType<typeof setInterval> | null = null;
  let flashTimer: ReturnType<typeof setTimeout> | null = null;
  let active = false;
  let checkSeq = 0;
  let activeController: AbortController | null = null;

  function flashUpdated(): void {
    setStatus('updated');
    if (flashTimer) clearTimeout(flashTimer);
    flashTimer = setTimeout(() => {
      flashTimer = null;
      if (status() === 'updated') setStatus('synced');
    }, 2500);
  }

  async function check(forceReload: boolean): Promise<void> {
    const seq = ++checkSeq;
    activeController?.abort();
    const controller = typeof AbortController !== 'undefined' ? new AbortController() : null;
    activeController = controller;
    if (forceReload) {
      setStatus('checking');
    }
    try {
      const res = await fetch('/api/manifest', {
        cache: 'no-store',
        ...(controller ? { signal: controller.signal } : {}),
      });
      if (seq !== checkSeq) return;
      if (!res.ok) {
        setStatus('offline');
        return;
      }
      const rawJson: unknown = await res.json();
      if (seq !== checkSeq) return;
      const parsed = v.safeParse(ManifestPingSchema, rawJson);
      if (!parsed.success) {
        setStatus('offline');
        return;
      }
      const data = parsed.output;
      setLastChecked(
        new Date().toLocaleTimeString([], {
          hour: '2-digit',
          minute: '2-digit',
          second: '2-digit',
        }),
      );

      const pathname = typeof window !== 'undefined' ? window.location.pathname : '/';
      const prevScreens = screenFps;
      screenFps = { ...data.screens };
      setFingerprint(data.fingerprint);
      setUpdatedAt(data.updatedAt);

      if (forceReload) {
        const target = getRouteSyncTarget(pathname);
        const keys = [...new Set([...target.queryKeys, 'lllab:manifest'])];
        for (const k of keys) staleKeys.delete(k);
        revalidate(keys);
        flashUpdated();
        return;
      }

      const diff = diffScreenFingerprints(prevScreens, data.screens, pathname);
      for (const k of diff.markStaleForLater) {
        staleKeys.add(k);
      }

      if (diff.revalidateNow.length > 0) {
        for (const k of diff.revalidateNow) staleKeys.delete(k);
        revalidate([...diff.revalidateNow]);
        flashUpdated();
        return;
      }

      if (status() !== 'synced') {
        setStatus('synced');
      }
    } catch {
      if (seq !== checkSeq) return;
      setStatus('offline');
    } finally {
      if (activeController === controller) {
        activeController = null;
      }
    }
  }

  return {
    get fingerprint() {
      return fingerprint();
    },
    get updatedAt() {
      return updatedAt();
    },
    get status() {
      return status();
    },
    get lastChecked() {
      return lastChecked();
    },
    seed(fp: string, updAt: string | null, screens?: ScreenFingerprints): void {
      if (!fingerprint()) {
        setFingerprint(fp);
        setUpdatedAt(updAt);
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
        revalidate(due);
      }
    },
    check,
  };
}

export const LiveSyncContext = createContext<LiveSyncController | null>(null);

export function useLiveSync(): LiveSyncController {
  const ctx = useContext(LiveSyncContext);
  if (!ctx) {
    throw new Error('useLiveSync must be called inside LiveSyncContext provider');
  }
  return ctx;
}
