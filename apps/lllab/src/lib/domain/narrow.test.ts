import { describe, expect, it } from 'vitest';
import {
  formatScalar,
  isRecord,
  nullRecord,
  ownLookup,
  parseNumberRecord,
  parseRecordArray,
  parseRecordObject,
  parseStringRecord,
} from './narrow';

describe('narrow helpers', () => {
  it('checks plain records and narrows record arrays, objects, number/string records, and scalars', () => {
    expect(isRecord({ a: 1 })).toBe(true);
    expect(isRecord(null)).toBe(false);
    expect(isRecord([])).toBe(false);
    expect(isRecord('str')).toBe(false);

    expect(parseRecordArray<{ id: number }>([{ id: 1 }, { id: 2 }])).toEqual([
      { id: 1 },
      { id: 2 },
    ]);
    expect(parseRecordArray('not-an-array')).toEqual([]);

    expect(parseRecordObject<{ ok: boolean }>({ ok: true })).toEqual({ ok: true });
    expect(parseRecordObject('bad', { fallback: 1 })).toEqual({ fallback: 1 });
    expect(parseRecordObject('bad')).toBeNull();

    expect(parseNumberRecord({ a: 1, b: 2.5 })).toEqual({ a: 1, b: 2.5 });
    expect(parseNumberRecord({ a: 'nope' })).toEqual({});

    expect(parseStringRecord({ a: 'x', b: 'y' })).toEqual({ a: 'x', b: 'y' });
    expect(parseStringRecord({ a: 1 })).toEqual({});

    expect(formatScalar('hello', 'fb')).toBe('hello');
    expect(formatScalar(42, 'fb')).toBe('42');
    expect(formatScalar(false, 'fb')).toBe('false');
    expect(formatScalar(null, 'fb')).toBe('fb');
    expect(formatScalar({}, 'fb')).toBe('fb');
  });

  it('guards ownLookup and nullRecord against Object.prototype keys', () => {
    const rec: Record<string, number> = { ok: 42 };
    expect(ownLookup(rec, 'ok')).toBe(42);
    expect(ownLookup(rec, 'constructor')).toBeUndefined();
    expect(ownLookup(rec, 'toString')).toBeUndefined();
    expect(ownLookup(rec, '__proto__')).toBeUndefined();
    expect(ownLookup(null, 'ok')).toBeUndefined();
    expect(ownLookup(undefined, 'ok')).toBeUndefined();

    const map = nullRecord<number>();
    expect(map['constructor']).toBeUndefined();
    map['constructor'] = (ownLookup(map, 'constructor') ?? 0) + 1;
    map['toString'] = (ownLookup(map, 'toString') ?? 0) + 2;
    expect(map['constructor']).toBe(1);
    expect(map['toString']).toBe(2);
  });
});
