import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import {
  confidenceBarsFilled,
  formatOptionDelta,
  formatOptionPerfAria,
  formatOptionPerfTooltip,
  MultiOptionPerfMapSchema,
  type OptionFamilyPerf,
  type OptionPerfEntry,
  optionPerfTone,
  SoloOptionPerfMapSchema,
} from './optionPerfSchemas';

function mkEntry(overrides: Partial<OptionPerfEntry> = {}): OptionPerfEntry {
  return {
    value: 'hijack3',
    meanScore: 82.4,
    deltaVsMean: 0.9,
    deltaVsLeader: 0.0,
    deltaSe: 0.08,
    pBest: 0.98,
    confidence: 'high',
    measuredCount: 4200,
    highFidelityCount: 640,
    bestObserved: 88.3,
    ...overrides,
  };
}

function mkFamily(overrides: Partial<OptionFamilyPerf> = {}): OptionFamilyPerf {
  const leader = mkEntry();
  return {
    axis: 'command',
    metricLabel: 'Combined',
    leaderValue: 'hijack3',
    spread: 1.8,
    totalMeasured: 12000,
    options: { hijack3: leader },
    ...overrides,
  };
}

describe('optionPerfSchemas', () => {
  it('validates multi and solo option performance payloads strictly', () => {
    const fam = mkFamily();
    expect(v.parse(MultiOptionPerfMapSchema, { command: fam })).toEqual({ command: fam });
    expect(v.parse(SoloOptionPerfMapSchema, { 'shadow-hunt': { torches: fam } })).toEqual({
      'shadow-hunt': { torches: fam },
    });
  });

  it('formats signed deltas with typographic minus and zero/untested handling', () => {
    expect(formatOptionDelta(mkEntry({ deltaVsMean: 1.24 }))).toBe('+1.2');
    expect(formatOptionDelta(mkEntry({ deltaVsMean: -0.76 }))).toBe('−0.8');
    expect(formatOptionDelta(mkEntry({ deltaVsMean: 0.02 }))).toBe('0.0');
    expect(formatOptionDelta(mkEntry({ deltaVsMean: -0.02 }))).toBe('0.0');
    expect(
      formatOptionDelta(mkEntry({ confidence: 'untested', deltaVsMean: null, meanScore: null })),
    ).toBe('—');
  });

  it('assigns diverging tone only when separated from family mean with non-low confidence', () => {
    expect(optionPerfTone(mkEntry({ deltaVsMean: 0.8, deltaSe: 0.1, confidence: 'high' }))).toBe(
      'pos',
    );
    expect(
      optionPerfTone(mkEntry({ deltaVsMean: -0.8, deltaSe: 0.1, confidence: 'moderate' })),
    ).toBe('neg');
    // Low confidence or tiny delta or large SE stays calm neutral
    expect(optionPerfTone(mkEntry({ deltaVsMean: 0.8, deltaSe: 0.1, confidence: 'low' }))).toBe(
      'neutral',
    );
    expect(optionPerfTone(mkEntry({ deltaVsMean: 0.1, deltaSe: 0.01, confidence: 'high' }))).toBe(
      'neutral',
    );
    expect(
      optionPerfTone(mkEntry({ deltaVsMean: 0.5, deltaSe: 0.6, confidence: 'moderate' })),
    ).toBe('neutral');
    expect(optionPerfTone(mkEntry({ deltaVsMean: 0.8, deltaSe: null, confidence: 'high' }))).toBe(
      'neutral',
    );
    expect(optionPerfTone(mkEntry({ confidence: 'untested', deltaVsMean: null }))).toBe('untested');
  });

  it('maps confidence tiers to 0..3 filled bars and descriptive tooltips/aria labels', () => {
    expect(confidenceBarsFilled('high')).toBe(3);
    expect(confidenceBarsFilled('moderate')).toBe(2);
    expect(confidenceBarsFilled('low')).toBe(1);
    expect(confidenceBarsFilled('untested')).toBe(0);

    const fam = mkFamily();
    const leaderTip = formatOptionPerfTooltip(mkEntry(), fam, false);
    expect(leaderTip).toContain('+0.9 pts vs Combined family avg');
    expect(leaderTip).toContain('Family leader');
    expect(leaderTip).toContain('98% P(best)');
    expect(leaderTip).toContain('deep');
    expect(leaderTip).toContain('best est. 88.3');

    const trailingTip = formatOptionPerfTooltip(
      mkEntry({
        value: 'canon5',
        deltaVsMean: -0.9,
        deltaVsLeader: -1.8,
        pBest: 0.02,
        confidence: 'moderate',
      }),
      fam,
      true,
    );
    expect(trailingTip).toContain('−1.8 vs leader');
    expect(trailingTip).toContain('high-fid');

    const untested = mkEntry({ confidence: 'untested', deltaVsMean: null, meanScore: null });
    expect(formatOptionPerfTooltip(untested, fam, false)).toContain('Untested');
    expect(formatOptionPerfAria(untested)).toBe('Untested');
    expect(formatOptionPerfAria(mkEntry())).toBe('+0.9 vs family average, high confidence');
  });
});
