import { afterEach, describe, expect, it } from 'vitest';
import {
  clearResumeSummary,
  DEFAULT_SPLASH_PREFS,
  inferOpponentMode,
  readResumeSummary,
  readSplashPrefs,
  writeResumeSummary,
  writeSplashPrefs,
} from './prefs';

function installMockWindowStorage(opts?: { readonly shouldThrow?: boolean }) {
  const store = new Map<string, string>();
  const storage = {
    getItem(key: string): string | null {
      if (opts?.shouldThrow) throw new Error('storage blocked');
      return store.get(key) ?? null;
    },
    setItem(key: string, value: string): void {
      if (opts?.shouldThrow) throw new Error('quota exceeded');
      store.set(key, value);
    },
    removeItem(key: string): void {
      if (opts?.shouldThrow) throw new Error('storage blocked');
      store.delete(key);
    },
  };
  Object.defineProperty(globalThis, 'window', {
    value: { localStorage: storage },
    configurable: true,
    writable: true,
  });
  return store;
}

describe('playtest prefs', () => {
  afterEach(() => {
    Reflect.deleteProperty(globalThis, 'window');
  });

  it('reads, writes, validates, and falls back safely for splash preferences', () => {
    // Missing window -> returns defaults cleanly without throwing
    expect(readSplashPrefs()).toEqual(DEFAULT_SPLASH_PREFS);
    expect(() =>
      writeSplashPrefs({ players: 4, opponentMode: 'sharp', playmat: true }),
    ).not.toThrow();

    const store = installMockWindowStorage();
    expect(readSplashPrefs()).toEqual(DEFAULT_SPLASH_PREFS);

    writeSplashPrefs({ players: 5, opponentMode: 'master', playmat: true });
    expect(readSplashPrefs()).toEqual({ players: 5, opponentMode: 'master', playmat: true });

    // Invalid / out-of-range stored payload falls back to defaults
    store.set(
      'labyrinth-life.splash-prefs.v1',
      JSON.stringify({ players: 99, opponentMode: 'bad' }),
    );
    expect(readSplashPrefs()).toEqual(DEFAULT_SPLASH_PREFS);

    store.set('labyrinth-life.splash-prefs.v1', '{not-json');
    expect(readSplashPrefs()).toEqual(DEFAULT_SPLASH_PREFS);

    installMockWindowStorage({ shouldThrow: true });
    expect(readSplashPrefs()).toEqual(DEFAULT_SPLASH_PREFS);
    expect(() => writeSplashPrefs(DEFAULT_SPLASH_PREFS)).not.toThrow();
  });

  it('reads, writes, clears, and validates resumable game summaries', () => {
    expect(readResumeSummary()).toBeNull();

    const store = installMockWindowStorage();
    expect(readResumeSummary()).toBeNull();

    const summary = {
      href: '/play?seed=123456',
      turn: 4,
      playerCount: 3,
      boardCount: 7,
      rulesetName: 'Kit #1',
      updatedAt: 1_700_000_000_000,
    };
    writeResumeSummary(summary);
    expect(readResumeSummary()).toEqual(summary);

    clearResumeSummary();
    expect(readResumeSummary()).toBeNull();

    // Non-/play href is rejected by schema
    store.set(
      'labyrinth-life.resume-game.v1',
      JSON.stringify({ ...summary, href: 'https://evil.example/play' }),
    );
    expect(readResumeSummary()).toBeNull();

    installMockWindowStorage({ shouldThrow: true });
    expect(readResumeSummary()).toBeNull();
    expect(() => writeResumeSummary(summary)).not.toThrow();
    expect(() => clearResumeSummary()).not.toThrow();
  });

  it('infers opponent difficulty mode across all seat control tiers and falls back cleanly', () => {
    expect(inferOpponentMode(['human', 'human'])).toBe('pass-and-play');
    expect(inferOpponentMode(['human', 'easy'])).toBe('relaxed');
    expect(inferOpponentMode(['human', 'az-novice'])).toBe('relaxed');
    expect(inferOpponentMode(['human', 'medium'])).toBe('standard');
    expect(inferOpponentMode(['human', 'az-casual'])).toBe('standard');
    expect(inferOpponentMode(['human', 'hard'])).toBe('sharp');
    expect(inferOpponentMode(['human', 'az-club'])).toBe('sharp');
    expect(inferOpponentMode(['human', 'az-expert'])).toBe('sharp');
    expect(inferOpponentMode(['human', 'az-master'])).toBe('master');
    expect(inferOpponentMode(['human', 'az-oracle'])).toBe('master');
    expect(inferOpponentMode(['human', 'custom-bot'], 'sharp')).toBe('sharp');
    expect(inferOpponentMode(['human', 'custom-bot'])).toBe('standard');
  });
});
