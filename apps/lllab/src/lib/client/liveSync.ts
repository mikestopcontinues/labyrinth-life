import { revalidate } from '@solidjs/router';
import { createSignal } from 'solid-js';
import * as v from 'valibot';

const ManifestPingSchema = v.object({
  fingerprint: v.string(),
  rulesFingerprint: v.optional(v.string()),
  audienceFingerprint: v.optional(v.string()),
  pagesFingerprint: v.optional(v.string()),
  updatedAt: v.nullable(v.string()),
});

export interface DomainFingerprints {
  readonly rules?: string;
  readonly audience?: string;
  readonly pages?: string;
}

export type SyncStatus = 'synced' | 'checking' | 'updated' | 'offline';

class LiveSyncController {
  private readonly fingerprintSig = createSignal<string>('');
  private readonly updatedAtSig = createSignal<string | null>(null);
  private readonly statusSig = createSignal<SyncStatus>('synced');
  private readonly lastCheckedSig = createSignal<string | null>(null);

  private rulesFp = '';
  private audienceFp = '';
  private pagesFp = '';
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

  seed(fingerprint: string, updatedAt: string | null, domains?: DomainFingerprints): void {
    if (!this.fingerprintSig[0]()) {
      this.fingerprintSig[1](fingerprint);
      this.updatedAtSig[1](updatedAt);
      if (domains?.rules) this.rulesFp = domains.rules;
      if (domains?.audience) this.audienceFp = domains.audience;
      if (domains?.pages) this.pagesFp = domains.pages;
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
      const prevRules = this.rulesFp;
      const prevAudience = this.audienceFp;
      const prevPages = this.pagesFp;
      const nextRules = data.rulesFingerprint ?? '';
      const nextAudience = data.audienceFingerprint ?? '';
      const nextPages = data.pagesFingerprint ?? '';

      this.rulesFp = nextRules;
      this.audienceFp = nextAudience;
      this.pagesFp = nextPages;

      if (forceReload || (prev && data.fingerprint !== prev)) {
        this.fingerprintSig[1](data.fingerprint);
        this.updatedAtSig[1](data.updatedAt);
        this.statusSig[1]('updated');
        if (forceReload || (!prevRules && !prevAudience && !prevPages)) {
          revalidate();
        } else {
          const keys: string[] = ['lllab:manifest'];
          if (nextRules !== prevRules) {
            keys.push('lllab:frontier', 'lllab:tuner', 'lllab:loops', 'lllab:sweep');
          }
          if (nextAudience !== prevAudience) {
            keys.push('lllab:sims', 'lllab:roles', 'lllab:icons');
          }
          if (nextPages !== prevPages) {
            keys.push('lllab:page');
          }
          revalidate(keys);
        }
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
