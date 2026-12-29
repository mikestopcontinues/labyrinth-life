import * as v from 'valibot';
import {
  AXIS_BY_SWEEP_KEY,
  AXIS_CATALOG,
  AXIS_OPTION_ALIASES,
  AXIS_OPTION_VALUES,
  AXIS_OPTION_WIRE_PATCHES,
  SWEEP_AXIS_OPTION_VALUES,
  type SweepAxisKey,
} from './generated/axisCatalog';
import type { AxisId, AxisOptionSpec, AxisSpec } from './generated/types';

export {
  AXIS_BY_SWEEP_KEY,
  AXIS_CATALOG,
  AXIS_OPTION_ALIASES,
  AXIS_OPTION_VALUES,
  AXIS_OPTION_WIRE_PATCHES,
  SWEEP_AXIS_OPTION_VALUES,
  type SweepAxisKey,
};

export const COMPACT_AXIS_SHORT_KEYS = [
  'bd',
  'to',
  'pu',
  'fh',
  'hz',
  'hm',
  'vr',
  'gs',
  'de',
  'lk',
  'cm',
  'ss',
  'sm',
  'kh',
  'ms',
  'tp',
  'mk',
  'sh',
  'gr',
  'cr',
  'fa',
  'ch',
  'll',
] as const;

export type CompactAxisShortKey = (typeof COMPACT_AXIS_SHORT_KEYS)[number];

export const AXIS_BY_ID: Readonly<Record<string, AxisSpec>> = Object.fromEntries(
  AXIS_CATALOG.axes.map((axis) => [axis.id, axis]),
);

export const AXIS_BY_SHORT_KEY: Readonly<Record<string, AxisSpec>> = Object.fromEntries(
  AXIS_CATALOG.axes.map((axis) => [axis.shortKey, axis]),
);

const AXIS_BY_SWEEP_KEY_LOOKUP: Readonly<Record<string, AxisSpec>> = Object.fromEntries(
  AXIS_CATALOG.axes.map((axis) => [axis.sweepKey, axis]),
);

export const OPTIONAL_SWEEP_AXIS_KEYS: readonly string[] = AXIS_CATALOG.axes
  .filter((axis) => axis.optionalInSweep)
  .map((axis) => axis.sweepKey);

function ownLookup<V>(record: Readonly<Record<string, V>>, key: string): V | undefined {
  return Object.hasOwn(record, key) ? record[key] : undefined;
}

/**
 * Resolves an `AxisSpec` by canonical kebab-case `id`, 2-char `shortKey`, or snake_case `sweepKey`.
 */
export function resolveAxisSpec(axisKey: string): AxisSpec | undefined {
  return (
    ownLookup(AXIS_BY_ID, axisKey) ??
    ownLookup(AXIS_BY_SWEEP_KEY_LOOKUP, axisKey) ??
    ownLookup(AXIS_BY_SHORT_KEY, axisKey)
  );
}

/**
 * Normalizes a canonical option value or documented alias (e.g. `phys0` -> `physical-only`,
 * `open2` -> `open-2`, `earliest-tie` -> `on`) via the Rust-generated alias table.
 */
export function normalizeAxisOption(axisKey: string, raw: string): string | undefined {
  const axis = resolveAxisSpec(axisKey);
  if (!axis) return undefined;
  return ownLookup(AXIS_OPTION_ALIASES[axis.id], raw);
}

/**
 * Resolves the canonical `AxisOptionSpec` for a value or alias on the given axis.
 */
export function getAxisOption(axisKey: string, raw: string): AxisOptionSpec | undefined {
  const axis = resolveAxisSpec(axisKey);
  if (!axis) return undefined;
  const canonical = ownLookup(AXIS_OPTION_ALIASES[axis.id], raw);
  if (canonical === undefined) return undefined;
  return axis.options.find((opt) => opt.value === canonical);
}

/**
 * Normalizes an optional axis value or falls back to the Rust-canonical `rulesDefault`.
 */
export function resolveAxisOptionOrDefault(axisKey: SweepAxisKey, raw: string | undefined): string {
  const axis = AXIS_BY_SWEEP_KEY[axisKey];
  if (!raw) return axis.rulesDefault;
  return ownLookup(AXIS_OPTION_ALIASES[axis.id], raw) ?? axis.rulesDefault;
}

export type CompactRulesetDiff = {
  readonly kit: string;
  readonly overrides: Readonly<Partial<Record<AxisId, string>>>;
  readonly target?: number;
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
  /** When `true`, omits the `kit` query param when `diff.kit === defaultKit`. */
  readonly omitDefaultKit?: boolean;
};

const kitSchema = v.pipe(
  v.string(),
  v.trim(),
  v.minLength(1),
  v.maxLength(48),
  v.regex(/^[a-z0-9-]+$/i),
);

const STRICT_INT_RE = /^-?\d+$/;

function parseTargetPoints(raw: string | null): number | undefined {
  if (raw === null) return undefined;
  const trimmed = raw.trim();
  if (!STRICT_INT_RE.test(trimmed)) return undefined;
  const n = Number(trimmed);
  return Number.isSafeInteger(n) && n >= 3 && n <= 100 ? n : undefined;
}

/**
 * Encodes a preset kit + sparse axis overrides (+ optional `target`) into compact, human-readable
 * URL query params (e.g. `?kit=pm9&ch=midlife-50&target=20`), normalizing aliases and eliding
 * overrides only when they match the kit's baseline default.
 */
export function encodeCompactRulesetParams(
  diff: CompactRulesetDiff,
  options?: CompactRulesetEncodeOptions,
): URLSearchParams {
  const params = new URLSearchParams();
  const defaultKit = options?.defaultKit ?? 'kit1';
  if (!options?.omitDefaultKit || diff.kit !== defaultKit) {
    params.set('kit', diff.kit);
  }
  const baselineDefaults = options?.baselineDefaults;
  for (const axis of AXIS_CATALOG.axes) {
    const rawVal = diff.overrides[axis.id];
    if (rawVal === undefined) continue;
    const val = normalizeAxisOption(axis.id, rawVal);
    if (val === undefined) continue;
    const rawBaseline =
      baselineDefaults !== undefined
        ? baselineDefaults[axis.id]
        : diff.kit === defaultKit
          ? axis.defaultValue
          : undefined;
    const baselineDefault =
      rawBaseline !== undefined
        ? (normalizeAxisOption(axis.id, rawBaseline) ?? rawBaseline)
        : undefined;
    if (baselineDefault !== undefined && val === baselineDefault) {
      continue;
    }
    params.set(axis.shortKey, val);
  }
  if (
    diff.target !== undefined &&
    Number.isSafeInteger(diff.target) &&
    diff.target >= 3 &&
    diff.target <= 100
  ) {
    params.set('target', String(diff.target));
  }
  return params;
}

/**
 * Decodes and Valibot-validates compact URL query params (`?kit=pm9&ch=midlife-50&target=20`),
 * normalizing legacy aliases cleanly and dropping unknown keys or out-of-domain values without throwing.
 */
export function decodeCompactRulesetParams(
  params: URLSearchParams,
  defaultKit = 'kit1',
): CompactRulesetDiff {
  const kitParsed = v.safeParse(kitSchema, params.get('kit') ?? defaultKit);
  const kit = kitParsed.success ? kitParsed.output : defaultKit;
  const overrides: Partial<Record<AxisId, string>> = {};

  for (const [key, val] of params.entries()) {
    if (key === 'kit' || key === 'target') continue;
    const axis = resolveAxisSpec(key);
    if (!axis) continue;
    const canonical = normalizeAxisOption(axis.id, val);
    if (canonical !== undefined) {
      overrides[axis.id] = canonical;
    }
  }

  const target = parseTargetPoints(params.get('target'));
  return target !== undefined ? { kit, overrides, target } : { kit, overrides };
}
