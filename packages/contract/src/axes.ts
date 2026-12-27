import * as v from 'valibot';
import { AXIS_CATALOG } from './generated/axisCatalog';
import type { AxisId, AxisSpec } from './generated/types';

export { AXIS_CATALOG };

export const AXIS_BY_ID: Readonly<Record<string, AxisSpec>> = Object.fromEntries(
  AXIS_CATALOG.axes.map((axis) => [axis.id, axis]),
);

export const AXIS_BY_SHORT_KEY: Readonly<Record<string, AxisSpec>> = Object.fromEntries(
  AXIS_CATALOG.axes.map((axis) => [axis.shortKey, axis]),
);

export type CompactRulesetDiff = {
  readonly kit: string;
  readonly overrides: Readonly<Partial<Record<AxisId, string>>>;
};

const kitSchema = v.pipe(
  v.string(),
  v.trim(),
  v.minLength(1),
  v.maxLength(48),
  v.regex(/^[a-z0-9-]+$/i),
);

/**
 * Encodes a preset kit + sparse axis overrides into compact, human-readable URL query params
 * (e.g. `?kit=pm9&ch=midlife-50`), omitting any override that equals the axis default.
 */
export function encodeCompactRulesetParams(diff: CompactRulesetDiff): URLSearchParams {
  const params = new URLSearchParams();
  params.set('kit', diff.kit);
  for (const axis of AXIS_CATALOG.axes) {
    const val = diff.overrides[axis.id];
    if (val !== undefined && val !== axis.defaultValue) {
      const valid = axis.options.some((opt) => opt.value === val);
      if (valid) {
        params.set(axis.shortKey, val);
      }
    }
  }
  return params;
}

/**
 * Decodes and Valibot-validates compact URL query params (`?kit=pm9&ch=midlife-50`),
 * dropping unknown keys or out-of-domain values cleanly without throwing.
 */
export function decodeCompactRulesetParams(
  params: URLSearchParams,
  defaultKit = 'kit1',
): CompactRulesetDiff {
  const kitParsed = v.safeParse(kitSchema, params.get('kit') ?? defaultKit);
  const kit = kitParsed.success ? kitParsed.output : defaultKit;
  const overrides: Partial<Record<AxisId, string>> = {};

  for (const [key, val] of params.entries()) {
    if (key === 'kit') continue;
    const axis = AXIS_BY_SHORT_KEY[key] ?? AXIS_BY_ID[key];
    if (!axis) continue;
    if (axis.options.some((opt) => opt.value === val)) {
      overrides[axis.id] = val;
    }
  }

  return { kit, overrides };
}
