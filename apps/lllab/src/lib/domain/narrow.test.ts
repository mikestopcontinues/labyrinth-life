import { describe, expect, it } from 'vitest';
import { nullRecord, ownLookup } from './narrow';

describe('narrow helpers', () => {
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
