import * as v from 'valibot';

export function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

export function parseRecordArray<T>(raw: unknown): T[] {
  const schema = v.array(v.custom<T>(isRecord));
  const res = v.safeParse(schema, raw);
  return res.success ? res.output : [];
}

export function parseRecordObject<T extends object>(
  raw: unknown,
  fallback: T | null = null,
): T | null {
  const schema = v.custom<T>(isRecord);
  const res = v.safeParse(schema, raw);
  return res.success ? res.output : fallback;
}

export function parseNumberRecord(raw: unknown): Record<string, number> {
  const res = v.safeParse(v.record(v.string(), v.number()), raw);
  return res.success ? res.output : {};
}

export function parseStringRecord(raw: unknown): Record<string, string> {
  const res = v.safeParse(v.record(v.string(), v.string()), raw);
  return res.success ? res.output : {};
}

export function formatScalar(raw: unknown, fallback: string): string {
  if (typeof raw === 'string') return raw;
  if (typeof raw === 'number' || typeof raw === 'boolean') return String(raw);
  return fallback;
}

/**
 * Prototype-safe own-property lookup on a plain string-keyed record.
 * Prevents inherited keys like `"constructor"`, `"toString"`, or `"__proto__"` from resolving.
 */
export function ownLookup<V>(
  record: Readonly<Record<string, V>> | null | undefined,
  key: string,
): V | undefined {
  if (!record) return undefined;
  return Object.hasOwn(record, key) ? record[key] : undefined;
}

/**
 * Creates a null-prototype dictionary safe for arbitrary string frequency/tally keys
 * (`"constructor"`, `"toString"`, `"__proto__"`, etc.).
 */
export function nullRecord<V>(): Record<string, V> {
  const out: Record<string, V> = {};
  Object.setPrototypeOf(out, null);
  return out;
}
