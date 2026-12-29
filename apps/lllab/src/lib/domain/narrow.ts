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
