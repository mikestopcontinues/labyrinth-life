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

export type CompactRulesetEncodeOptions = {
  /**
   * Optional per-axis baseline values for `diff.kit`.
   * When provided, an override is omitted only when it equals the kit's baseline value.
   * When omitted, overrides are only elided against global catalog defaults for `defaultKit`
   * (`'kit1'`); for any other kit (e.g. `'pm9'`), explicit overrides are preserved even when
   * they happen to equal a global catalog default (such as `{ kit: 'pm9', overrides: { board: 'open' } }`).
   */
  readonly baselineDefaults?: Readonly<Partial<Record<AxisId, string>>>;
  readonly defaultKit?: string;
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
 * (e.g. `?kit=pm9&ch=midlife-50`), eliding overrides only when they match the kit's baseline default.
 */
export function encodeCompactRulesetParams(
  diff: CompactRulesetDiff,
  options?: CompactRulesetEncodeOptions,
): URLSearchParams {
  const params = new URLSearchParams();
  params.set('kit', diff.kit);
  const defaultKit = options?.defaultKit ?? 'kit1';
  const baselineDefaults = options?.baselineDefaults;
  for (const axis of AXIS_CATALOG.axes) {
    const val = diff.overrides[axis.id];
    if (val === undefined) continue;
    const valid = axis.options.some((opt) => opt.value === val);
    if (!valid) continue;
    const baselineDefault =
      baselineDefaults !== undefined
        ? baselineDefaults[axis.id]
        : diff.kit === defaultKit
          ? axis.defaultValue
          : undefined;
    if (baselineDefault !== undefined && val === baselineDefault) {
      continue;
    }
    params.set(axis.shortKey, val);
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
