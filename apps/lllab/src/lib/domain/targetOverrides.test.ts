import { describe, expect, it } from 'vitest';
import type { JointConfigDetail, JointRecord } from './schemas';
import {
  formatTargetShift,
  formatTargetVector,
  getRecordTargetOpt,
  hasActiveTargetAtBound,
  isDecoupledTargetRecord,
  monotonicDirectionLabel,
  parseTargetsParam,
  serializeTargetsParam,
  stripTrailingTargetsFromLabel,
  targetsEqual,
  toWireTargetOverrides,
} from './targetOverrides';

describe('targetOverrides URL & UI formatting helpers', () => {
  it('parses, serializes, and wire-encodes shareable ?targets= URL params cleanly', () => {
    expect(parseTargetsParam('22,20,18,16')).toEqual({ 2: 22, 3: 20, 4: 18, 5: 16 });
    expect(parseTargetsParam('22,20,18,16,15')).toEqual({ 2: 22, 3: 20, 4: 18, 5: 16 });
    expect(parseTargetsParam('bad')).toEqual({});
    expect(parseTargetsParam('2,20,18,16')).toEqual({});
    expect(parseTargetsParam(undefined)).toEqual({});
    expect(parseTargetsParam('24,20,18')).toEqual({});
    expect(parseTargetsParam('24,20,18,51')).toEqual({});
    expect(parseTargetsParam('24.5,20,18,16')).toEqual({});

    expect(serializeTargetsParam({}, [24, 20, 18, 16, 16])).toBeUndefined();
    expect(serializeTargetsParam({ 2: 22 }, [24, 20, 18, 16, 16])).toBe('22,20,18,16');
    expect(serializeTargetsParam({ 2: 22 }, null)).toBeUndefined();
    expect(serializeTargetsParam({ 2: 22 }, [24, 20])).toBeUndefined();

    expect(toWireTargetOverrides({})).toEqual({});
    expect(toWireTargetOverrides({ 2: 22, 4: 17, 6: 15 })).toEqual({ '2': 22, '4': 17 });
  });

  it('formats target shifts, monotonic direction labels, and strips trailing target suffixes from labels', () => {
    const shift = formatTargetShift([24, 20, 18, 16, 16], [21, 20, 17, 16, 16]);
    expect(shift.changed).toBe(true);
    expect(shift.compactDelta).toBe('−3/0/−1/0');

    const sameShift = formatTargetShift([24, 20, 18, 16], [24, 20, 18, 16]);
    expect(sameShift.changed).toBe(false);
    expect(sameShift.compactDelta).toBe('0/0/0/0');

    const posShift = formatTargetShift([24, 20, 18, 16], [26, 20, 17, 19]);
    expect(posShift.changed).toBe(true);
    expect(posShift.compactDelta).toBe('+2/0/−1/+3');

    expect(monotonicDirectionLabel([24, 20, 18, 16, 16])).toBe('T₂ ≥ … ≥ T₅');
    expect(monotonicDirectionLabel([14, 16, 18, 20, 20])).toBe('T₂ ≤ … ≤ T₅');
    expect(monotonicDirectionLabel([18, 18, 18, 18, 18])).toBe('flat');
    expect(monotonicDirectionLabel([18])).toBe('monotonic');
    expect(monotonicDirectionLabel([])).toBe('monotonic');

    expect(stripTrailingTargetsFromLabel('open · choice · physical-only · T* 24/20/18/16/15')).toBe(
      'open · choice · physical-only',
    );
    expect(stripTrailingTargetsFromLabel('Open · choice · physical-only · T*:26/20/17/17/17')).toBe(
      'Open · choice · physical-only',
    );
    expect(stripTrailingTargetsFromLabel('open · choice [2p24-3p20-4p18-5p16-6p15]')).toBe(
      'open · choice',
    );
  });

  it('resolves targetOpt lookup, decoupled detection, active bounds, and 4-player equality', () => {
    const opt: NonNullable<JointConfigDetail['targetOpt']> = {
      optimal: [24, 20, 18, 16, 15],
      monotonic: [24, 20, 18, 16, 15],
      atBounds: [false, false, false, false, true],
      range: [10, 30],
    };
    const recWithOpt = {
      key: 'base|0',
      bayes: { targetOpt: opt },
    } as unknown as JointRecord;
    const recOptKey = { key: 'base|opt' } as unknown as JointRecord;
    const recPlain = { key: 'base|0' } as unknown as JointRecord;

    expect(getRecordTargetOpt(null, null)).toBeNull();
    expect(getRecordTargetOpt(recWithOpt, null)).toBe(opt);
    expect(getRecordTargetOpt(recPlain, { targetOpt: opt } as JointConfigDetail)).toBe(opt);
    expect(isDecoupledTargetRecord(recWithOpt, null)).toBe(true);
    expect(isDecoupledTargetRecord(recOptKey, null)).toBe(true);
    expect(isDecoupledTargetRecord(recPlain, null)).toBe(false);
    expect(isDecoupledTargetRecord(null, null)).toBe(false);

    expect(formatTargetVector([24, 20, 18, 16, 15])).toBe('24/20/18/16');
    expect(formatTargetVector([24, 20, 18, 16, 15], '-')).toBe('24-20-18-16');

    expect(hasActiveTargetAtBound(null)).toBe(false);
    expect(hasActiveTargetAtBound(undefined)).toBe(false);
    // 5th slot (6P) is outside active 2P..5P slice
    expect(hasActiveTargetAtBound(opt)).toBe(false);
    expect(hasActiveTargetAtBound({ atBounds: [false, true, false, false, false] })).toBe(true);

    expect(targetsEqual([], [])).toBe(true);
    expect(targetsEqual([], [24])).toBe(false);
    expect(targetsEqual([24, 20, 18, 16, 15], [24, 20, 18, 16, 12])).toBe(true);
    expect(targetsEqual([24, 20, 18, 16], [24, 21, 18, 16])).toBe(false);
  });
});
