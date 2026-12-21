import { revalidate } from '@solidjs/router';
import { createSignal } from 'solid-js';
import * as v from 'valibot';

const ManifestPingSchema = v.object({
  fingerprint: v.string(),
  updatedAt: v.nullable(v.string()),
});

export type SyncStatus = 'synced' | 'checking' | 'updated' | 'offline';

class LiveSyncController {
  private readonly fingerprintSig = createSignal<string>('');
  private readonly updatedAtSig = createSignal<string | null>(null);
  private readonly statusSig = createSignal<SyncStatus>('synced');
  private readonly lastCheckedSig = createSignal<string | null>(null);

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

  seed(fingerprint: string, updatedAt: string | null): void {
    if (!this.fingerprintSig[0]()) {
      this.fingerprintSig[1](fingerprint);
      this.updatedAtSig[1](updatedAt);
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

  async check(forceReload: boolean): Promise<void> {
    this.statusSig[1]('checking');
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
      const prev = this.fingerprintSig[0]();
      if (forceReload || (prev && data.fingerprint !== prev)) {
        this.fingerprintSig[1](data.fingerprint);
        this.updatedAtSig[1](data.updatedAt);
        this.statusSig[1]('updated');
        revalidate();
        setTimeout(() => {
          if (this.statusSig[0]() === 'updated') this.statusSig[1]('synced');
        }, 2500);
        return;
      }
      this.fingerprintSig[1](data.fingerprint);
      this.updatedAtSig[1](data.updatedAt);
      this.statusSig[1]('synced');
    } catch {
      this.statusSig[1]('offline');
    }
  }
}

export const liveSync = new LiveSyncController();
