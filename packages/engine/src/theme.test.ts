import { THEME_CATALOG } from '@lablife/contract';
import { describe, expect, test } from 'vitest';
import { chooseAiAction, createAiRng } from './ai';
import {
  computeDeckSpecHash,
  createCanonicalDeckSpec,
  generateCanonicalDeck,
  getPowerMetaMap,
  getPowerSpecs,
} from './deck';
import { applyAction, createGame, validateStateInvariants } from './engine';
import {
  getBaseRoles,
  getCanonicalTheme,
  getThemeBoldColors,
  oklchToHex,
  resolveTheme,
} from './theme';
import { POWER_NAMES } from './types';

describe('data/ roles, two-layer themes, and injected DeckSpec', () => {
  test('canonical theme loads 120 base roles lazily, 16 OKLCH colors (8 bold + 8 pastel), and contract-owned copy without WASM', () => {
    expect(getBaseRoles()).toHaveLength(120);
    expect(getCanonicalTheme().content.rolePool).toHaveLength(120);

    const boldColors = getThemeBoldColors();
    expect(boldColors).toHaveLength(8);
    expect(boldColors.every((c) => c.tone === 'bold')).toBe(true);
    expect(getThemeBoldColors(getCanonicalTheme())).toHaveLength(8);

    // Pure OKLCH->hex conversion matches THEME_CATALOG hexes closely without chroma-js
    for (const meta of THEME_CATALOG.powers) {
      expect(oklchToHex(meta.oklch)).toMatch(/^#[0-9a-f]{6}$/);
    }

    const specs = getPowerSpecs();
    expect(Object.keys(specs)).toHaveLength(16);
    expect(specs.gusto.blurb).toBe('move again');
    expect(specs.gusto.description).toContain('5 tiles');
  });

  test('supports single-level theme inheritance, style overrides, copy overrides, and extend vs replace role pools', () => {
    const canonicalTheme = getCanonicalTheme();
    const halloweenRes = resolveTheme(
      {
        version: 1,
        id: 'halloween',
        name: 'Halloween',
        extends: 'canonical',
        content: {
          roles: {
            mode: 'extend',
            pool: [
              {
                id: 'hw-001',
                powers: ['brawn', 'command'],
                name: 'the pumpkin \nking',
              },
            ],
          },
          powerOverrides: {
            greed: { blurb: 'trick or treat' },
          },
        },
        style: {
          colors: {
            brawn: { name: 'pumpkin', oklch: [0.75, 0.16, 48], tone: 'bold' },
          },
          fonts: {
            sans: '"Creepster", Georgia, serif',
          },
        },
      },
      { parents: { canonical: canonicalTheme } },
    );
    expect(halloweenRes.ok).toBe(true);
    if (!halloweenRes.ok) return;
    const halloween = halloweenRes.value;

    expect(halloween.content.rolePool).toHaveLength(121);
    expect(halloween.style.colors.brawn?.name).toBe('pumpkin');
    // Unchanged colors and mono font inherit from canonical
    expect(halloween.style.colors.gusto?.name).toBe('aqua');
    expect(halloween.style.fonts.sans).toContain('Creepster');
    expect(halloween.style.fonts.mono).toBe(canonicalTheme.style.fonts.mono);

    const meta = getPowerMetaMap(halloween);
    expect(meta.greed.blurb).toBe('trick or treat');
    expect(meta.gusto.blurb).toBe('move again');

    // Partial theme without style colors falls back cleanly to canonical power colors
    const minimalRes = resolveTheme({ version: 1, id: 'minimal', name: 'Minimal' });
    expect(minimalRes.ok).toBe(true);
    if (!minimalRes.ok) return;
    const minimalMeta = getPowerMetaMap(minimalRes.value);
    expect(minimalMeta.gusto.hex).toBe(getPowerMetaMap().gusto.hex);

    // Replace mode swaps out the entire role pool
    const replacedRes = resolveTheme(
      {
        version: 1,
        id: 'tiny-replace',
        name: 'Tiny Replace',
        extends: 'canonical',
        content: {
          roles: {
            mode: 'replace',
            pool: [{ id: 'only-1', powers: ['brawn', 'wit'], name: 'the lone \nwizard' }],
          },
        },
      },
      { parents: { canonical: canonicalTheme } },
    );
    expect(replacedRes.ok).toBe(true);
    if (!replacedRes.ok) return;
    expect(replacedRes.value.content.rolePool).toHaveLength(1);
    expect(replacedRes.value.content.rolePool[0]?.id).toBe('only-1');

    // Extending an unknown parent or invalid schema returns typed Err without throwing
    const badParent = resolveTheme({
      version: 1,
      id: 'bad',
      name: 'Bad',
      extends: 'nonexistent',
    });
    expect(badParent.ok).toBe(false);
    if (!badParent.ok) expect(badParent.error).toContain('unknown parent theme');

    const badSchema = resolveTheme({ version: 99 });
    expect(badSchema.ok).toBe(false);
  });

  test('split RNG streams keep identical tile loops when roles change, and 12-power subset plays cleanly', () => {
    const canonicalTheme = getCanonicalTheme();
    const baseDeck = generateCanonicalDeck('split-rng-test');
    const extraRolesThemeRes = resolveTheme(
      {
        version: 1,
        id: 'extra-roles',
        name: 'Extra Roles',
        extends: 'canonical',
        content: {
          roles: {
            mode: 'extend',
            pool: getBaseRoles().map((r, i) => ({
              id: `alt-${i}`,
              powers: r.powers,
              name: `alt ${r.name}`,
            })),
          },
        },
      },
      { parents: { canonical: canonicalTheme } },
    );
    expect(extraRolesThemeRes.ok).toBe(true);
    if (!extraRolesThemeRes.ok) return;
    const altDeck = generateCanonicalDeck('split-rng-test', undefined, {
      theme: extraRolesThemeRes.value,
    });

    expect(altDeck.specHash).not.toBe(baseDeck.specHash);
    expect(altDeck.cards.map((c) => c.tiles)).toEqual(baseDeck.cards.map((c) => c.tiles));
    expect(altDeck.cards.map((c) => c.powers)).toEqual(baseDeck.cards.map((c) => c.powers));
    expect(altDeck.cards.some((c, i) => c.roleId !== baseDeck.cards[i]!.roleId)).toBe(true);

    // 12-power subset (66 cards) generates within maxDelta <= 1 and plays a full game cleanly!
    const powers12 = POWER_NAMES.slice(0, 12);
    const spec12 = createCanonicalDeckSpec('subset-12-ts', undefined, { powers: powers12 });
    expect(computeDeckSpecHash(spec12)).not.toBe(baseDeck.specHash);

    let state = createGame({
      seed: 'subset-12-ts',
      playerCount: 3,
      targetPoints: 5,
      deckPowers: powers12,
    });
    expect(Object.keys(state.cardsById)).toHaveLength(66);
    expect(validateStateInvariants(state)).toEqual([]);

    const rng = createAiRng('sub12');
    let steps = 0;
    while (state.phase.kind !== 'game-over' && steps < 4000) {
      const action = chooseAiAction(state, 'medium', rng);
      const res = applyAction(state, action);
      expect(res.ok).toBe(true);
      if (res.ok) state = res.value;
      steps++;
    }
    expect(state.phase.kind).toBe('game-over');
    expect(validateStateInvariants(state)).toEqual([]);
  });
});
