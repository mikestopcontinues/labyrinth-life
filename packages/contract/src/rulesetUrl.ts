import {
  AXIS_BY_SHORT_KEY,
  AXIS_CATALOG,
  AXIS_OPTION_WIRE_PATCHES,
  COMPACT_AXIS_SHORT_KEYS,
  normalizeAxisOption,
  resolveAxisSpec,
  type CompactAxisShortKey,
  type SweepAxisKey,
} from './axes';
import {
  CANONICAL_RULESET_DEFAULTS,
  RULESET_FIELD_BY_KEY,
  RULESET_FIELD_CATALOG,
} from './generated/rulesetFieldCatalog';
import type { AxisId, Power, RulesetFieldSpec, RulesetTunableDefaults } from './generated/types';

export const CANONICAL_POWERS = [
  'brawn',
  'charm',
  'command',
  'creativity',
  'curiosity',
  'deviance',
  'faith',
  'greed',
  'gusto',
  'know-how',
  'logic',
  'luck',
  'lust',
  'philosophy',
  'stealth',
  'wit',
] as const satisfies readonly Power[];

const POWER_SET: ReadonlySet<string> = new Set(CANONICAL_POWERS);
const SHORT_KEY_SET: ReadonlySet<string> = new Set(COMPACT_AXIS_SHORT_KEYS);

export function isPower(raw: string): raw is Power {
  return POWER_SET.has(raw);
}

function isShortKey(raw: string): raw is CompactAxisShortKey {
  return SHORT_KEY_SET.has(raw);
}

function isSweepAxisKey(raw: string): raw is SweepAxisKey {
  return Object.hasOwn(AXIS_OPTION_WIRE_PATCHES, raw);
}

export type RulesetTunableValues = Omit<RulesetTunableDefaults, 'disabledPowers'> & {
  readonly disabledPowers: readonly Power[];
};

export type RulesetTunableKey = keyof RulesetTunableValues;
export type RulesetLike = Readonly<Partial<RulesetTunableValues>>;
export type RulesetWirePatch = Partial<RulesetTunableValues>;
export type CompactAxisQueryParams = Readonly<Partial<Record<CompactAxisShortKey, string>>>;

const STRICT_INT_RE = /^-?\d+$/;

function isTunableKey(raw: string): raw is RulesetTunableKey {
  return Object.hasOwn(CANONICAL_RULESET_DEFAULTS, raw);
}

const ALL_TUNABLE_KEYS: readonly RulesetTunableKey[] = RULESET_FIELD_CATALOG.fields
  .map((f) => f.wireKey)
  .filter(isTunableKey);

function ownFieldSpec(key: string): RulesetFieldSpec | undefined {
  return Object.hasOwn(RULESET_FIELD_BY_KEY, key)
    ? (RULESET_FIELD_BY_KEY as Readonly<Record<string, RulesetFieldSpec>>)[key]
    : undefined;
}

function getEffectiveValue<K extends RulesetTunableKey>(
  rs: RulesetLike,
  key: K,
): RulesetTunableValues[K] {
  const val = rs[key];
  return val !== undefined ? val : CANONICAL_RULESET_DEFAULTS[key];
}

function setValidatedPatchField(
  patch: RulesetWirePatch,
  key: RulesetTunableKey,
  value: unknown,
): void {
  Object.defineProperty(patch, key, {
    value,
    enumerable: true,
    writable: true,
    configurable: true,
  });
}

function valuesEqual(a: unknown, b: unknown): boolean {
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((item, idx) => item === b[idx]);
  }
  return a === b;
}

function activeSanctuarySlot(rs: RulesetLike): 'none' | 'deviance' | 'know-how' | 'luck' | null {
  const dev = getEffectiveValue(rs, 'devianceMode') === 'sanctuary';
  const kh = getEffectiveValue(rs, 'knowHowMode') === 'sanctuary';
  const lk = getEffectiveValue(rs, 'luckMode') === 'sanctuary';
  const count = Number(dev) + Number(kh) + Number(lk);
  if (count === 0) return 'none';
  if (count > 1) return null;
  if (dev) return 'deviance';
  if (kh) return 'know-how';
  return 'luck';
}

function extractBoardAxis(rs: RulesetLike): string | undefined {
  const pm = getEffectiveValue(rs, 'infinitePlaymat');
  const rad = getEffectiveValue(rs, 'boardRadiusLimit');
  if (!pm) return rad === null ? 'open' : undefined;
  if (rad !== 3) return undefined;
  const rim = getEffectiveValue(rs, 'playmatRimMode');
  if (rim === 'full18-loops') return 'pm18';
  if (rim === 'half9-loops') return 'pm9';
  return undefined;
}

function extractHazardsAxis(rs: RulesetLike): string | undefined {
  const mm = getEffectiveValue(rs, 'mismatchPoints');
  const de = getEffectiveValue(rs, 'deadEndPenalty');
  const vp = getEffectiveValue(rs, 'voidPoints');
  if (mm === 0 && de === -1 && vp === -1) return 'physical-only';
  if (mm === -1 && de === -1 && vp === 0) return 'canonical';
  if (mm === -1 && de === 0 && vp === 0) return 'mismatch-only';
  if (mm === -1 && de === -1 && vp === -1) return 'all-three';
  return undefined;
}

function extractCommandAxis(rs: RulesetLike): string | undefined {
  const mode = getEffectiveValue(rs, 'commandMode');
  const steps = getEffectiveValue(rs, 'commandSteps');
  if (mode === 'canonical' && steps === 5) return 'canon5';
  if (mode === 'positional-only' && steps === 5) return 'pos5';
  if (mode === 'canonical' && steps === 3) return 'canon3';
  if (mode === 'positional-only' && steps === 3) return 'pos3';
  if (mode === 'hijack-score' && steps === 3) return 'hijack3';
  return undefined;
}

/**
 * Extracts canonical 23-axis values from any `WireRulesetConfig`-shaped object.
 * Axes whose underlying fields do not match a named axis preset (e.g. custom `commandSteps: 7`
 * or incoherent multi-Sanctuary states) are omitted so residual encoding preserves them losslessly.
 */
export function extractRulesetAxisValues(
  rs: RulesetLike,
): Readonly<Partial<Record<AxisId, string>>> {
  const out: Partial<Record<AxisId, string>> = {};

  const board = extractBoardAxis(rs);
  if (board !== undefined) out.board = board;

  const turnOrder = normalizeAxisOption('turn-order', getEffectiveValue(rs, 'turnOrderMode'));
  if (turnOrder) out['turn-order'] = turnOrder;

  out['power-use'] = getEffectiveValue(rs, 'optionalPower') ? 'optional' : 'mandatory';
  out['fresh-hex'] = getEffectiveValue(rs, 'freshHexMode');

  const hazards = extractHazardsAxis(rs);
  if (hazards !== undefined) out.hazards = hazards;

  const hazardMove = normalizeAxisOption('hazard-move', getEffectiveValue(rs, 'hazardMoveMode'));
  if (hazardMove) out['hazard-move'] = hazardMove;

  const voidRule = normalizeAxisOption('void-rule', getEffectiveValue(rs, 'voidBehavior'));
  if (voidRule) out['void-rule'] = voidRule;

  out['goal-swap'] = getEffectiveValue(rs, 'goalSwapMode');

  const deckExh = normalizeAxisOption(
    'deck-exhaustion',
    getEffectiveValue(rs, 'deckExhaustionMode'),
  );
  if (deckExh) out['deck-exhaustion'] = deckExh;

  const luck = normalizeAxisOption('luck', getEffectiveValue(rs, 'luckMode'));
  if (luck) out.luck = luck;

  const cmd = extractCommandAxis(rs);
  if (cmd !== undefined) out.command = cmd;

  const slot = activeSanctuarySlot(rs);
  if (slot !== null) {
    out['sanctuary-slot'] = slot;
    if (slot === 'none') {
      out['sanctuary-mode'] = 'none';
    } else {
      const sm = normalizeAxisOption('sanctuary-mode', getEffectiveValue(rs, 'sanctuaryMode'));
      if (sm) out['sanctuary-mode'] = sm;
    }
  }

  const kh = getEffectiveValue(rs, 'knowHowMode');
  if (kh === 'remove-only' || kh === 'remove-and-draw') {
    out['know-how-override'] = kh;
  }

  out['mid-stride'] = getEffectiveValue(rs, 'midStridePlay') ? 'on' : 'off';
  out['two-player-mode'] = getEffectiveValue(rs, 'twoPlayerMode');

  const market = normalizeAxisOption('market', getEffectiveValue(rs, 'marketMode'));
  if (market) out.market = market;

  out['side-hustle'] = getEffectiveValue(rs, 'sideHustleMode');
  out['greed-reinvention'] = getEffectiveValue(rs, 'greedReinvention') ? 'on' : 'off';
  out.creativity = getEffectiveValue(rs, 'creativityMode');
  out.faith = getEffectiveValue(rs, 'faithMode');
  out.chapters = getEffectiveValue(rs, 'chaptersMode');
  out['last-lap'] = getEffectiveValue(rs, 'lastLapFinale') ? 'on' : 'off';

  return out;
}

function applyAxisWirePatch(patch: RulesetWirePatch, axisId: AxisId, optionVal: string): void {
  const axis = resolveAxisSpec(axisId);
  if (!axis || !isSweepAxisKey(axis.sweepKey)) return;
  const byOption = AXIS_OPTION_WIRE_PATCHES[axis.sweepKey];
  const wirePatch = Object.hasOwn(byOption, optionVal) ? byOption[optionVal] : undefined;
  if (!wirePatch) return;
  for (const [k, val] of Object.entries(wirePatch)) {
    if (isTunableKey(k)) {
      setValidatedPatchField(patch, k, val);
    }
  }
}

/**
 * Applies compact axis overrides onto `base`, returning the wire-field patch to merge onto `base`.
 * Properly clears previously active Sanctuary slots when `sanctuary-slot` transitions cleanly.
 */
export function applyCompactAxisOverrides(
  base: RulesetLike,
  overrides: Readonly<Partial<Record<AxisId, string>>>,
): RulesetWirePatch {
  const patch: RulesetWirePatch = {};

  const ssRaw = overrides['sanctuary-slot'];
  const ss = ssRaw !== undefined ? normalizeAxisOption('sanctuary-slot', ssRaw) : undefined;
  if (ss !== undefined) {
    // Clear any prior Sanctuary slot on `base` before applying the chosen slot.
    patch.devianceMode = 'swap-cards';
    if (getEffectiveValue(base, 'knowHowMode') === 'sanctuary') {
      patch.knowHowMode = 'remove-only';
    }
    if (getEffectiveValue(base, 'luckMode') === 'sanctuary') {
      patch.luckMode = 'draw3-keep3';
    }
    applyAxisWirePatch(patch, 'sanctuary-slot', ss);
  }

  for (const axis of AXIS_CATALOG.axes) {
    if (axis.id === 'sanctuary-slot') continue;
    const rawVal = overrides[axis.id];
    if (rawVal === undefined) continue;
    const canonical = normalizeAxisOption(axis.id, rawVal);
    if (canonical === undefined) continue;
    if (axis.id === 'luck' && ss === 'luck') continue;
    const effectiveKnowHow = patch.knowHowMode ?? getEffectiveValue(base, 'knowHowMode');
    if (axis.id === 'know-how-override' && effectiveKnowHow === 'sanctuary') continue;
    if (axis.id === 'sanctuary-mode' && ss === 'none') continue;
    if (axis.id === 'know-how-override' && canonical === 'default') {
      const effectiveDeviance =
        patch.devianceMode !== undefined
          ? patch.devianceMode
          : getEffectiveValue(base, 'devianceMode');
      patch.knowHowMode = effectiveDeviance === 'sanctuary' ? 'remove-and-draw' : 'remove-only';
      continue;
    }
    applyAxisWirePatch(patch, axis.id, canonical);
  }

  return patch;
}

function serializeWireToken(val: unknown): string {
  if (val === null) return 'null';
  if (Array.isArray(val)) return val.join('+');
  if (typeof val === 'string' || typeof val === 'number' || typeof val === 'boolean') {
    return String(val);
  }
  return '';
}

function parseStrictIntInRange(raw: string, min: number, max: number): number | null {
  if (!STRICT_INT_RE.test(raw)) return null;
  const n = Number(raw);
  if (!Number.isSafeInteger(n) || n < min || n > max) return null;
  return n;
}

function parseWireFieldToken(
  spec: RulesetFieldSpec,
  raw: string,
): { readonly ok: true; readonly value: unknown } | { readonly ok: false } {
  const ctrl = spec.control;
  switch (ctrl.control) {
    case 'boolean':
      if (raw === '1' || raw === 'true') return { ok: true, value: true };
      if (raw === '0' || raw === 'false') return { ok: true, value: false };
      return { ok: false };
    case 'number': {
      const n = parseStrictIntInRange(raw, ctrl.min, ctrl.max);
      return n === null ? { ok: false } : { ok: true, value: n };
    }
    case 'nullable-number': {
      if (raw === 'null') return { ok: true, value: null };
      const n = parseStrictIntInRange(raw, ctrl.min, ctrl.max);
      return n === null ? { ok: false } : { ok: true, value: n };
    }
    case 'select': {
      const match = ctrl.options.find((opt) => opt.value === raw);
      return match ? { ok: true, value: match.value } : { ok: false };
    }
    case 'power-list': {
      if (raw === '' || raw === 'none') return { ok: true, value: [] };
      const parts = raw.split('+').filter(Boolean);
      const out: Power[] = [];
      for (const part of parts) {
        if (!isPower(part)) return { ok: false };
        if (!out.includes(part)) out.push(part);
      }
      return { ok: true, value: out };
    }
    default: {
      const exhaustive: never = ctrl;
      return exhaustive;
    }
  }
}

export type EncodedRulesetUrlDiff = {
  readonly axisParams: CompactAxisQueryParams;
  readonly extraParam?: string;
};

/**
 * Encodes `ruleset` relative to `base` using compact 2-char `@lablife/contract` axis query params
 * (`bd`, `to`, `pu`, `mk`, `ms`, `ch`, ...) and emitting `extraParam` (`rx`) ONLY for residual
 * low-level fields outside the 23 axes (e.g. `disabledPowers`, `overdriveMode`, `matchPoints`).
 */
export function encodeRulesetUrlDiff(
  ruleset: RulesetLike,
  base: RulesetLike,
): EncodedRulesetUrlDiff {
  const targetAxes = extractRulesetAxisValues(ruleset);
  const baseAxes = extractRulesetAxisValues(base);
  const targetSlot = targetAxes['sanctuary-slot'];

  const emittedOverrides: Partial<Record<AxisId, string>> = {};
  const axisParams: Partial<Record<CompactAxisShortKey, string>> = {};

  for (const axis of AXIS_CATALOG.axes) {
    const val = targetAxes[axis.id];
    if (val === undefined) continue;
    if (axis.id === 'luck' && targetSlot === 'luck') continue;
    if (axis.id === 'know-how-override' && targetSlot === 'know-how') continue;
    if (axis.id === 'sanctuary-mode' && targetSlot === 'none') continue;
    if (val === baseAxes[axis.id]) continue;
    emittedOverrides[axis.id] = val;
    if (isShortKey(axis.shortKey)) {
      axisParams[axis.shortKey] = val;
    }
  }

  const afterAxesPatch = applyCompactAxisOverrides(base, emittedOverrides);
  const afterAxes: RulesetLike = { ...base, ...afterAxesPatch };

  const targetPlaymat = getEffectiveValue(ruleset, 'infinitePlaymat');
  const afterPlaymat = getEffectiveValue(afterAxes, 'infinitePlaymat');
  const targetHasSanctuary = activeSanctuarySlot(ruleset) !== 'none';
  const afterHasSanctuary = activeSanctuarySlot(afterAxes) !== 'none';

  const extras: string[] = [];
  for (const key of ALL_TUNABLE_KEYS) {
    if (key === 'playmatRimMode' && !targetPlaymat && !afterPlaymat) continue;
    if (key === 'sanctuaryMode' && !targetHasSanctuary && !afterHasSanctuary) continue;
    const cur = getEffectiveValue(ruleset, key);
    const ref = getEffectiveValue(afterAxes, key);
    if (!valuesEqual(cur, ref)) {
      extras.push(`${key}:${serializeWireToken(cur)}`);
    }
  }

  return extras.length > 0 ? { axisParams, extraParam: extras.join(',') } : { axisParams };
}

export type DecodedRulesetUrlDiff = {
  readonly patch: RulesetWirePatch;
  readonly axisOverrides: Readonly<Partial<Record<AxisId, string>>>;
  readonly invalidTokens: readonly string[];
};

/**
 * Decodes compact 2-char axis query params (`bd`, `to`, `mk`, ...) plus optional residual `rx`
 * wire overrides onto `base` without throwing, reporting any malformed tokens in `invalidTokens`.
 */
export function decodeRulesetUrlDiff(
  input: {
    readonly axisParams?: Readonly<Partial<Record<string, string | undefined>>>;
    readonly extraParam?: string | undefined;
  },
  base: RulesetLike,
): DecodedRulesetUrlDiff {
  const axisOverrides: Partial<Record<AxisId, string>> = {};
  const invalidTokens: string[] = [];

  if (input.axisParams) {
    for (const shortKey of COMPACT_AXIS_SHORT_KEYS) {
      const raw = input.axisParams[shortKey];
      if (raw === undefined) continue;
      const trimmed = raw.trim();
      if (!trimmed) {
        invalidTokens.push(`${shortKey}=`);
        continue;
      }
      const axis = AXIS_BY_SHORT_KEY[shortKey];
      if (!axis) continue;
      const canonical = normalizeAxisOption(axis.id, trimmed);
      if (canonical === undefined) {
        invalidTokens.push(`${shortKey}=${trimmed}`);
      } else {
        axisOverrides[axis.id] = canonical;
      }
    }
  }

  const patch = applyCompactAxisOverrides(base, axisOverrides);

  if (input.extraParam && input.extraParam.trim().length > 0) {
    for (const part of input.extraParam.split(',')) {
      const trimmed = part.trim();
      if (!trimmed) continue;
      const sep = trimmed.indexOf(':');
      if (sep <= 0) {
        invalidTokens.push(trimmed);
        continue;
      }
      const rawKey = trimmed.slice(0, sep).trim();
      const rawVal = trimmed.slice(sep + 1).trim();
      const spec = ownFieldSpec(rawKey);
      if (!spec || !isTunableKey(rawKey)) {
        invalidTokens.push(trimmed);
        continue;
      }
      const parsed = parseWireFieldToken(spec, rawVal);
      if (!parsed.ok) {
        invalidTokens.push(trimmed);
        continue;
      }
      setValidatedPatchField(patch, rawKey, parsed.value);
    }
  }

  return { patch, axisOverrides, invalidTokens };
}
