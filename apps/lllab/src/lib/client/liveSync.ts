import { revalidate } from '@solidjs/router';
import { createSignal } from 'solid-js';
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

class LiveSyncController {
  private readonly fingerprintSig = createSignal<string>('');
  private readonly updatedAtSig = createSignal<string | null>(null);
  private readonly statusSig = createSignal<SyncStatus>('synced');
  private readonly lastCheckedSig = createSignal<string | null>(null);

  private screenFps: Partial<ScreenFingerprints> = {};
  private readonly staleKeys = new Set<string>();
  private timer: ReturnType<typeof setInterval> | null = null;
  private active = false;

  get fingerprint(): string {
    return this.fingerprintSig[0]();
  }

  get updatedAt(): string | null {
    return this.updatedAtSig[0]();
  }

  get status(): SyncStatus {
    return this.statusSig[0]();
  }

  get lastChecked(): string | null {
    return this.lastCheckedSig[0]();
  }

  seed(fingerprint: string, updatedAt: string | null, screens?: ScreenFingerprints): void {
    if (!this.fingerprintSig[0]()) {
      this.fingerprintSig[1](fingerprint);
      this.updatedAtSig[1](updatedAt);
      if (screens) {
        this.screenFps = { ...screens };
      }
    }
  }

  start(intervalMs = 8000): void {
    if (this.active || typeof window === 'undefined') return;
    this.active = true;
    this.timer = setInterval(() => {
      if (document.hidden) return;
      void this.check(false);
    }, intervalMs);
  }

  stop(): void {
    this.active = false;
    if (this.timer) {
      clearInterval(this.timer);
      this.timer = null;
    }
  }

  /**
   * Called on client route changes. If data for the newly visited route changed
   * while the user was on another screen, refresh only those keys right now.
   */
  onNavigate(pathname: string): void {
    if (this.staleKeys.size === 0) return;
    const target = getRouteSyncTarget(pathname);
    const due: string[] = [];
    for (const qk of target.queryKeys) {
      if (this.staleKeys.delete(qk)) {
        due.push(qk);
      }
    }
    if (due.length > 0) {
      revalidate(due);
    }
  }

  async check(forceReload: boolean): Promise<void> {
    if (forceReload) {
      this.statusSig[1]('checking');
    }
    try {
      const res = await fetch('/api/manifest', { cache: 'no-store' });
      if (!res.ok) {
        this.statusSig[1]('offline');
        return;
      }
      const rawJson: unknown = await res.json();
      const parsed = v.safeParse(ManifestPingSchema, rawJson);
      if (!parsed.success) {
        this.statusSig[1]('offline');
        return;
      }
      const data = parsed.output;
      this.lastCheckedSig[1](
        new Date().toLocaleTimeString([], {
          hour: '2-digit',
          minute: '2-digit',
          second: '2-digit',
        }),
      );

      const pathname = typeof window !== 'undefined' ? window.location.pathname : '/';
      const prevScreens = this.screenFps;
      this.screenFps = { ...data.screens };
      this.fingerprintSig[1](data.fingerprint);
      this.updatedAtSig[1](data.updatedAt);

      if (forceReload) {
        const target = getRouteSyncTarget(pathname);
        const keys = [...new Set([...target.queryKeys, 'lllab:manifest'])];
        for (const k of keys) this.staleKeys.delete(k);
        revalidate(keys);
        this.flashUpdated();
        return;
      }

      const diff = diffScreenFingerprints(prevScreens, data.screens, pathname);
      for (const k of diff.markStaleForLater) {
        this.staleKeys.add(k);
      }

      if (diff.revalidateNow.length > 0) {
        for (const k of diff.revalidateNow) this.staleKeys.delete(k);
        revalidate([...diff.revalidateNow]);
        this.flashUpdated();
        return;
      }

      if (this.statusSig[0]() !== 'synced') {
        this.statusSig[1]('synced');
      }
    } catch {
      this.statusSig[1]('offline');
    }
  }

  private flashUpdated(): void {
    this.statusSig[1]('updated');
    setTimeout(() => {
      if (this.statusSig[0]() === 'updated') this.statusSig[1]('synced');
    }, 2500);
  }
}

export const liveSync = new LiveSyncController();
