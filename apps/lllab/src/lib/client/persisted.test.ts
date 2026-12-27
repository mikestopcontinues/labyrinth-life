import * as v from 'valibot';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { readStorage, writeStorage } from './persisted';

const SampleSchema = v.object({ count: v.number() });

describe('persisted storage helpers', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('returns fallback on SSR (no window) and ignores writeStorage cleanly', () => {
    vi.stubGlobal('window', undefined);
    expect(readStorage('k', SampleSchema, { count: 7 })).toEqual({ count: 7 });
    expect(() => writeStorage('k', { count: 1 })).not.toThrow();
  });

  it('reads valid JSON, returns fallback on missing/invalid/malformed JSON, and handles storage exceptions', () => {
    const store = new Map<string, string>();
    vi.stubGlobal('window', {});
    vi.stubGlobal('localStorage', {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, val: string) => {
        store.set(k, val);
      },
    });

    expect(readStorage('missing', SampleSchema, { count: 0 })).toEqual({ count: 0 });

    writeStorage('valid', { count: 42 });
    expect(readStorage('valid', SampleSchema, { count: 0 })).toEqual({ count: 42 });

    store.set('wrong-shape', JSON.stringify({ count: 'bad' }));
    expect(readStorage('wrong-shape', SampleSchema, { count: 5 })).toEqual({ count: 5 });

    store.set('corrupt', '{not-json');
    expect(readStorage('corrupt', SampleSchema, { count: 9 })).toEqual({ count: 9 });

    // Storage quota / private mode throws are swallowed cleanly
    vi.stubGlobal('localStorage', {
      getItem: () => {
        throw new Error('blocked');
      },
      setItem: () => {
        throw new Error('quota exceeded');
      },
    });
    expect(readStorage('valid', SampleSchema, { count: 3 })).toEqual({ count: 3 });
    expect(() => writeStorage('valid', { count: 3 })).not.toThrow();
  });
});
