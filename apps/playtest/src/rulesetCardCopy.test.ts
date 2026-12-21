import { CANONICAL_RULESET, createRuleset, RULESET_PRESETS } from '@labyrinth-life/engine';
import { describe, expect, it } from 'vitest';
import {
  getActivePowerCopy,
  getCardFacePowerOverrides,
  getPowerPillLabel,
} from './rulesetCardCopy';

describe('rulesetCardCopy', () => {
  it('returns empty card-face overrides for canonical ruleset', () => {
    const overrides = getCardFacePowerOverrides(CANONICAL_RULESET);
    expect(overrides.titleOverrides).toEqual({});
    expect(overrides.blurbOverrides).toEqual({});
    expect(getPowerPillLabel('deviance', CANONICAL_RULESET)).toBeUndefined();
    expect(getPowerPillLabel('know-how', CANONICAL_RULESET)).toBeUndefined();
  });

  it('maps v8 Kit 1 (Double-Crown) Deviance->Sanctuary, Luck D3K3, and Command target-picks', () => {
    const kit1 = RULESET_PRESETS.find((r) => r.id === 'v8-kit1-double-crown')!;
    const overrides = getCardFacePowerOverrides(kit1);

    expect(overrides.titleOverrides).toEqual({ deviance: 'SANCTUARY' });
    expect(overrides.blurbOverrides).toEqual({
      deviance: 'shield ring + foes',
      luck: 'draw 3, keep 3',
      command: 'other picks forks',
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

  it('maps custom ruleset tweaks (remove-and-draw, draw2-keep3, positional command, gusto steps)', () => {
    const custom = createRuleset({
      knowHowMode: 'remove-and-draw',
      luckMode: 'draw2-keep3',
      commandMode: 'positional-only',
      gustoSteps: 4,
    });
    const overrides = getCardFacePowerOverrides(custom);

    expect(overrides.titleOverrides).toEqual({});
    expect(overrides.blurbOverrides).toEqual({
      'know-how': 'remove & draw 1',
      luck: 'draw 2, keep 3',
      command: 'move other (safe)',
      gusto: 'move 4 steps',
    });
    expect(getActivePowerCopy('gusto', custom).blurb).toBe('Move +4 steps');
    expect(getActivePowerCopy('command', custom).blurb).toContain('no hazard penalties');
  });
});
