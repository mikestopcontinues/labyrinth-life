import { invalidate } from '$app/navigation';

class LiveSyncController {
  fingerprint = $state<string>('');
  updatedAt = $state<string | null>(null);
  status = $state<'synced' | 'checking' | 'updated' | 'offline'>('synced');
  lastChecked = $state<string | null>(null);

  private timer: ReturnType<typeof setInterval> | null = null;
  private active = false;

  seed(fingerprint: string, updatedAt: string | null): void {
    if (!this.fingerprint) {
      this.fingerprint = fingerprint;
      this.updatedAt = updatedAt;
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
    this.status = 'checking';
    try {
      const res = await fetch('/api/manifest', { cache: 'no-store' });
      if (!res.ok) {
        this.status = 'offline';
        return;
      }
      const data = (await res.json()) as { fingerprint: string; updatedAt: string | null };
      this.lastChecked = new Date().toLocaleTimeString([], {
        hour: '2-digit',
        minute: '2-digit',
        second: '2-digit',
      });
      if (forceReload || (this.fingerprint && data.fingerprint !== this.fingerprint)) {
        this.fingerprint = data.fingerprint;
        this.updatedAt = data.updatedAt;
        this.status = 'updated';
        await invalidate('lllab:data');
        setTimeout(() => {
          if (this.status === 'updated') this.status = 'synced';
        }, 2500);
        return;
      }
      this.fingerprint = data.fingerprint;
      this.updatedAt = data.updatedAt;
      this.status = 'synced';
    } catch {
      this.status = 'offline';
    }
  }
}

export const liveSync = new LiveSyncController();
