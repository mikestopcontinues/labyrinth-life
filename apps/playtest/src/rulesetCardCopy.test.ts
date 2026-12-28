import { CANONICAL_RULESET, createRuleset, RULESET_PRESETS } from '@lablife/engine';
import { describe, expect, it } from 'vitest';
import {
  getActivePowerCopy,
  getCardFacePowerOverrides,
  getCardRolePrintText,
  getPowerPillLabel,
  isSanctuarySlot,
} from './rulesetCardCopy';

describe('rulesetCardCopy', () => {
  it('returns empty card-face overrides for canonical ruleset', () => {
    const overrides = getCardFacePowerOverrides(CANONICAL_RULESET);
    expect(overrides.titleOverrides).toEqual({});
    expect(overrides.blurbOverrides).toEqual({});
    expect(getPowerPillLabel('deviance', CANONICAL_RULESET)).toBeUndefined();
    expect(getPowerPillLabel('know-how', CANONICAL_RULESET)).toBeUndefined();
  });

  it('maps v8 Kit 1 (Double-Crown) Deviance->Sanctuary and Luck D3K3', () => {
    const kit1 = RULESET_PRESETS.find((r) => r.id === 'v8-kit1-double-crown')!;
    const overrides = getCardFacePowerOverrides(kit1);

    expect(overrides.titleOverrides).toEqual({ deviance: 'SANCTUARY' });
    expect(overrides.blurbOverrides).toEqual({
      deviance: 'shield ring + foes',
      luck: 'draw 3, keep 3',
    });
    expect(getPowerPillLabel('deviance', kit1)).toBe('SANCTUARY');
    expect(getPowerPillLabel('know-how', kit1)).toBeUndefined();
    expect(getActivePowerCopy('deviance', kit1).label).toBe('DEVIANCE → SANCTUARY');
  });

  it('maps v8 Kit 2 (Simpler Ring) perimeter-only Sanctuary', () => {
    const kit2 = RULESET_PRESETS.find((r) => r.id === 'v8-kit2-simpler-ring')!;
    const overrides = getCardFacePowerOverrides(kit2);

    expect(overrides.titleOverrides).toEqual({ deviance: 'SANCTUARY' });
    expect(overrides.blurbOverrides.deviance).toBe('shield 7-card ring');
    expect(overrides.blurbOverrides.luck).toBe('draw 3, keep 3');
  });

  it('maps v8 Kit 3 (Max BGG Open) Know-How->Sanctuary while leaving Deviance printed', () => {
    const kit3 = RULESET_PRESETS.find((r) => r.id === 'v8-kit3-max-bgg-open')!;
    const overrides = getCardFacePowerOverrides(kit3);

    expect(overrides.titleOverrides).toEqual({ 'know-how': 'SANCTUARY' });
    expect(overrides.blurbOverrides['know-how']).toBe('shield self + ring');
    expect(overrides.blurbOverrides.deviance).toBeUndefined();
    expect(getPowerPillLabel('know-how', kit3)).toBe('SANCTUARY');
    expect(getPowerPillLabel('deviance', kit3)).toBeUndefined();
    expect(getActivePowerCopy('know-how', kit3).label).toBe('KNOW-HOW → SANCTUARY');
  });

  it('maps v8 Kit 4 (1-Edit Purist) with printed Luck and Deviance->Sanctuary', () => {
    const kit4 = RULESET_PRESETS.find((r) => r.id === 'v8-kit4-purist-1edit')!;
    const overrides = getCardFacePowerOverrides(kit4);

    expect(overrides.titleOverrides).toEqual({ deviance: 'SANCTUARY' });
    expect(overrides.blurbOverrides.luck).toBeUndefined();
    expect(overrides.blurbOverrides.deviance).toBe('shield ring + foes');
  });

  it('maps custom ruleset tweaks (remove-and-draw, draw2-keep3, positional command)', () => {
    const custom = createRuleset({
      knowHowMode: 'remove-and-draw',
      luckMode: 'draw2-keep3',
      commandMode: 'positional-only',
    });
    const overrides = getCardFacePowerOverrides(custom);

    expect(overrides.titleOverrides).toEqual({});
    expect(overrides.blurbOverrides).toEqual({
      'know-how': 'remove & draw 1',
      luck: 'draw 2, keep 3',
      command: 'move other (safe)',
    });
    expect(getActivePowerCopy('command', custom).blurb).toContain('no hazard penalties');
  });

  it('handles luckMode === sanctuary uniformly across copy, card face, and pill helpers', () => {
    const luckSanc = createRuleset({
      devianceMode: 'swap-cards',
      knowHowMode: 'remove-only',
      luckMode: 'sanctuary',
      sanctuaryMode: 'perimeter-and-inhabitants',
    });

    expect(isSanctuarySlot('luck', luckSanc)).toBe(true);
    expect(isSanctuarySlot('deviance', luckSanc)).toBe(false);
    expect(isSanctuarySlot('know-how', luckSanc)).toBe(false);

    expect(getPowerPillLabel('luck', luckSanc)).toBe('SANCTUARY');
    expect(getActivePowerCopy('luck', luckSanc).label).toBe('LUCK → SANCTUARY');
    expect(getActivePowerCopy('luck', luckSanc).blurb).toContain('7-card ring');

    const overrides = getCardFacePowerOverrides(luckSanc);
    expect(overrides.titleOverrides).toEqual({ luck: 'SANCTUARY' });
    expect(overrides.blurbOverrides).toEqual({ luck: 'shield ring + foes' });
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

  it('covers remaining Sanctuary, Luck, Know-How, and Command active copy & card override branches', () => {
    const selfOnlySanc = createRuleset({
      devianceMode: 'sanctuary',
      sanctuaryMode: 'self-only',
      luckMode: 'draw3-keep3',
      commandMode: 'hijack-score',
      commandSteps: 4,
    });
    expect(getActivePowerCopy('deviance', selfOnlySanc).blurb).toContain('shield self');
    expect(getActivePowerCopy('luck', selfOnlySanc).blurb).toContain('Draw 3');
    expect(getActivePowerCopy('command', selfOnlySanc).blurb).toContain('YOU score');
    expect(getCardFacePowerOverrides(selfOnlySanc).blurbOverrides).toMatchObject({
      deviance: 'shield self',
      luck: 'draw 3, keep 3',
      command: 'hijack 4 (you score)',
    });

    const topDeckAndCustomSteps = createRuleset({
      devianceMode: 'sanctuary',
      sanctuaryMode: 'self-or-perimeter',
      knowHowMode: 'remove-and-draw',
      luckMode: 'top-deck-power',
      commandMode: 'canonical',
      commandSteps: 3,
    });
    expect(getActivePowerCopy('deviance', topDeckAndCustomSteps).blurb).toContain('OR ring');
    expect(getActivePowerCopy('know-how', topDeckAndCustomSteps).blurb).toContain('Remove card');
    expect(getActivePowerCopy('luck', topDeckAndCustomSteps).blurb).toContain('Flip top card');
    expect(getCardFacePowerOverrides(topDeckAndCustomSteps).blurbOverrides).toMatchObject({
      deviance: 'shield self or ring',
      'know-how': 'remove & draw 1',
      luck: 'flip top card power',
      command: 'move other 3',
    });

    const draw2AndCustomLuckDraw = createRuleset({
      luckMode: 'draw2-keep3',
    });
    expect(getActivePowerCopy('luck', draw2AndCustomLuckDraw).blurb).toContain('Draw 2');

    const customLuckDrawCount = createRuleset({
      luckMode: 'discard-and-draw',
      luckDrawCount: 4,
    });
    expect(getCardFacePowerOverrides(customLuckDrawCount).blurbOverrides.luck).toBe('draw 4 new');
    expect(getActivePowerCopy('brawn', customLuckDrawCount).label).toBe('BRAWN');
  });
});
