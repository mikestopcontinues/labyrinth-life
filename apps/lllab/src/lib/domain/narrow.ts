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
