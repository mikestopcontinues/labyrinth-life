import { CANONICAL_RULESET, createRuleset, RULESET_PRESETS } from '@lablife/engine';
import { describe, expect, it } from 'vitest';
import {
  getActivePowerCopy,
  getCardFacePowerOverrides,
  getCardRolePrintText,
  isSanctuarySlot,
} from './rulesetCardCopy';

describe('rulesetCardCopy', () => {
  it('preserves original power names when Sanctuary occupies a slot and overrides only ability text', () => {
    const overrides = getCardFacePowerOverrides(CANONICAL_RULESET);
    expect('titleOverrides' in overrides).toBe(false);
    expect(overrides.blurbOverrides).toEqual({
      'know-how': 'shield self or ring',
      luck: 'draw 3, keep 3',
      command: 'hijack 3 (you score)',
    });
    expect(isSanctuarySlot('know-how', CANONICAL_RULESET)).toBe(true);
    expect(isSanctuarySlot('luck', CANONICAL_RULESET)).toBe(false);
    expect(isSanctuarySlot('philosophy', CANONICAL_RULESET)).toBe(false);
    const activeKnowHow = getActivePowerCopy('know-how', CANONICAL_RULESET);
    expect(activeKnowHow.label).toBe('KNOW-HOW');
    expect(activeKnowHow.blurb).toBe('Shield self OR 7-card ring');
  });

  it('covers all 5 Sanctuary scopes across know-how, luck, and philosophy slots plus defense.slot === none', () => {
    const noneDefense = createRuleset({
      defense: { slot: 'none', luck: 'replace-hand', philosophy: 'discard-blind-top' },
    });
    expect(isSanctuarySlot('know-how', noneDefense)).toBe(false);
    expect(getCardFacePowerOverrides(noneDefense).blurbOverrides).toEqual({
      command: 'hijack 3 (you score)',
    });
    expect(getActivePowerCopy('luck', noneDefense).blurb).toBe('Replace hand (draw 3)');
    expect(getActivePowerCopy('philosophy', noneDefense).blurb).toBe('Discard Goal, draw top card');
    expect(getActivePowerCopy('philosophy', noneDefense).description).toContain(
      'blind replacement',
    );

    const cases = [
      {
        slot: 'know-how' as const,
        expectedLabel: 'KNOW-HOW',
        sanctuary: 'self-or-perim' as const,
        blurb: 'shield self or ring',
      },
      {
        slot: 'know-how' as const,
        expectedLabel: 'KNOW-HOW',
        sanctuary: 'self-and-perim' as const,
        blurb: 'shield self + ring',
      },
      {
        slot: 'luck' as const,
        expectedLabel: 'LUCK',
        sanctuary: 'card-only' as const,
        blurb: 'shield 1 card',
      },
      {
        slot: 'luck' as const,
        expectedLabel: 'LUCK',
        sanctuary: 'self-or-card' as const,
        blurb: 'shield self or card',
      },
      {
        slot: 'philosophy' as const,
        expectedLabel: 'PHILOSOPHY',
        sanctuary: 'self-and-card' as const,
        blurb: 'shield self + card',
      },
    ];
    for (const c of cases) {
      const rs =
        c.slot === 'know-how'
          ? createRuleset({
              defense: {
                slot: 'know-how',
                sanctuary: c.sanctuary,
                luck: 'draw2-keep3',
                philosophy: 'discard-draw2-pick1',
              },
            })
          : c.slot === 'luck'
            ? createRuleset({
                defense: {
                  slot: 'luck',
                  sanctuary: c.sanctuary,
                  philosophy: 'discard-draw1-hand',
                },
              })
            : createRuleset({
                defense: {
                  slot: 'philosophy',
                  sanctuary: c.sanctuary,
                  luck: 'draw3-keep3',
                },
              });
      expect(isSanctuarySlot(c.slot, rs)).toBe(true);
      const overrides = getCardFacePowerOverrides(rs);
      expect(overrides.blurbOverrides[c.slot]).toBe(c.blurb);
      const copy = getActivePowerCopy(c.slot, rs);
      expect(copy.label).toBe(c.expectedLabel);
      expect(copy.label).not.toContain('SANCTUARY');
      expect(copy.blurb.toLowerCase()).toContain('shield');
    }
  });

  it('maps Luck, Philosophy, Command, Charm, and Stealth v13 modes accurately', () => {
    const custom = createRuleset({
      defense: {
        slot: 'none',
        luck: 'draw2-keep3',
        philosophy: 'keep-goal-hand',
      },
      command: 'canon3',
      charm: 'peek-and-swap',
      stealth: 'local-teleport',
    });
    expect(getCardFacePowerOverrides(custom).blurbOverrides).toEqual({
      luck: 'draw 2, keep 3',
      philosophy: 'keep goal, swap',
      command: 'move other 3',
      charm: 'peek & swap 1',
      stealth: 'local teleport',
    });
    expect(getActivePowerCopy('luck', custom).blurb).toBe('Draw 2, keep 3');
    expect(getActivePowerCopy('philosophy', custom).blurb).toContain('Keep old Goal');
    expect(getActivePowerCopy('command', custom).blurb).toContain('3 steps');
    expect(getActivePowerCopy('charm', custom).blurb).toContain('swap 1');
    expect(getActivePowerCopy('stealth', custom).blurb).toContain('adjacent card');

    const alt = createRuleset({
      defense: {
        slot: 'none',
        luck: 'draw3-keep3',
        philosophy: 'discard-draw2-pick1',
      },
      command: 'canon5',
      charm: 'flip-and-peek',
      stealth: 'white-or-same-card',
    });
    expect(getActivePowerCopy('luck', alt).blurb).toBe('Draw 3, keep 3');
    expect(getActivePowerCopy('philosophy', alt).blurb).toContain('draw 2 pick 1');
    expect(getActivePowerCopy('command', alt).blurb).toContain('5 steps');
    expect(getActivePowerCopy('charm', alt).blurb).toContain('peek hand');
    expect(getActivePowerCopy('stealth', alt).blurb).toContain('whitespace');
    expect(getCardFacePowerOverrides(alt).blurbOverrides).toMatchObject({
      philosophy: 'draw 2, pick 1',
      charm: 'flip & peek hand',
      stealth: 'gap or same card',
    });

    const third = createRuleset({
      defense: {
        slot: 'none',
        luck: 'replace-hand',
        philosophy: 'discard-draw1-hand',
      },
      charm: 'flip-only',
      stealth: 'same-card-only',
    });
    expect(getActivePowerCopy('philosophy', third).blurb).toContain('draw 1');
    expect(getActivePowerCopy('charm', third).label).toBe('CHARM');
    expect(getActivePowerCopy('stealth', third).blurb).toContain('current card');
    expect(getCardFacePowerOverrides(third).blurbOverrides).toMatchObject({
      philosophy: 'draw 1, pick hand',
      stealth: 'same-card jump',
    });

    const baseStealth = createRuleset({ stealth: 'white-only' });
    expect(getActivePowerCopy('stealth', baseStealth).label).toBe('STEALTH');
    expect(getActivePowerCopy('brawn', baseStealth).label).toBe('BRAWN');
    expect(RULESET_PRESETS.find((r) => r.id === 'v13-single-card-sanctuary')).toBeDefined();
  });

  it('prefers rolePrintName over roleName when rendering Role Hexagon text', () => {
    expect(
      getCardRolePrintText({
        roleName: 'midnight cartographer',
        rolePrintName: 'midnight\ncartographer',
      }),
    ).toBe('midnight\ncartographer');
    expect(getCardRolePrintText({ roleName: 'quiet archivist' })).toBe('quiet archivist');
  });
});
