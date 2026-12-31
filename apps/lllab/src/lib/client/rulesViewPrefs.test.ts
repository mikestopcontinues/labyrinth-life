import { afterEach, describe, expect, it, vi } from 'vitest';
import { cx } from './cx';
import {
  DEFAULT_RULES_VIEW_PREFS,
  readRulesViewPrefs,
  writeRulesViewPrefs,
} from './rulesViewPrefs';

describe('client UI utility helpers', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('joins truthy class names with cx', () => {
    expect(cx('a', false, null, undefined, '', 'b', 'c')).toBe('a b c');
    expect(cx(false, undefined, null)).toBe('');
  });

  it('persists and reads rules view preferences with safe defaults', () => {
    const store = new Map<string, string>();
    vi.stubGlobal('window', {});
    vi.stubGlobal('localStorage', {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, val: string) => {
        store.set(k, val);
      },
    });

    expect(readRulesViewPrefs()).toEqual(DEFAULT_RULES_VIEW_PREFS);

    writeRulesViewPrefs({ boardFilter: 'pm18' });
    expect(readRulesViewPrefs()).toEqual({ boardFilter: 'pm18' });

    // Invalid stored value falls back cleanly to default
    store.set('lllab-rules-view-prefs-v1', JSON.stringify({ boardFilter: 'invalid-board' }));
    expect(readRulesViewPrefs()).toEqual(DEFAULT_RULES_VIEW_PREFS);
  });
});
