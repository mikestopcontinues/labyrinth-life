export function readStorage<T>(key: string, fallback: T): T {
  if (typeof window === 'undefined') return fallback;
  try {
    const raw = localStorage.getItem(key);
    if (raw === null) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

export function writeStorage<T>(key: string, value: T): void {
  if (typeof window === 'undefined') return;
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

/**
 * Svelte 5 rune-backed value persisted cleanly in localStorage.
 * SSR-safe: renders `fallback` on server, hydrates from localStorage on client mount,
 * and persists every mutation immediately so hard reloads never discard work.
 */
export function persistedState<T>(key: string, fallback: T) {
  let value = $state<T>(fallback);
  let hydrated = false;

  if (typeof window !== 'undefined') {
    value = readStorage<T>(key, fallback);
    hydrated = true;
  }

  return {
    get value(): T {
      return value;
    },
    set value(next: T) {
      value = next;
      if (hydrated || typeof window !== 'undefined') {
        hydrated = true;
        writeStorage(key, next);
      }
    },
  };
}
