import { unmount } from 'svelte';

export interface TestMountRegistry {
  mountHost(): HTMLDivElement;
  track(instance: Record<string, unknown>, host: Element): void;
  trackCleanup(fn: () => void): void;
  flushAll(): void;
}

export function createMountRegistry(): TestMountRegistry {
  const cleanups: (() => void)[] = [];
  return {
    mountHost(): HTMLDivElement {
      const host = document.createElement('div');
      document.body.append(host);
      return host;
    },
    track(instance: Record<string, unknown>, host: Element): void {
      cleanups.push(() => {
        void unmount(instance);
        host.remove();
      });
    },
    trackCleanup(fn: () => void): void {
      cleanups.push(fn);
    },
    flushAll(): void {
      while (cleanups.length > 0) {
        cleanups.pop()?.();
      }
    },
  };
}
