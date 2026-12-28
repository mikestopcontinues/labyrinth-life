import * as v from 'valibot';
import { CANONICAL_ONLINE_RULESET, createRuleset } from './ruleset';
import { isTunableRulesetKey, RULESET_VARIATION_CATALOG } from './rulesetCatalogData';
import type { RulesetVariationSpec } from './rulesetCatalogTypes';
import { diffRulesetFromBase } from './rulesetOnlinePolicy';
import { POWER_NAMES, type PowerName, type RulesetConfig } from './types';

const powerPicklist = v.picklist(POWER_NAMES);
const STRICT_INT_RE = /^-?\d+$/;

const parseStrictIntInRange = (raw: string, min: number, max: number): number | null => {
  if (!STRICT_INT_RE.test(raw)) return null;
  const n = Number(raw);
  if (!Number.isSafeInteger(n) || n < min || n > max) return null;
  return n;
};

const serializeToken = (val: unknown): string => {
  if (val === null) return 'null';
  if (Array.isArray(val)) return val.join('+');
  if (typeof val === 'string' || typeof val === 'number' || typeof val === 'boolean') {
    return String(val);
  }
  return '';
};

const parseTokenForSpec = (
  spec: RulesetVariationSpec,
  raw: string,
): { readonly ok: true; readonly value: unknown } | { readonly ok: false } => {
  switch (spec.control) {
    case 'boolean':
      if (raw === '1' || raw === 'true') return { ok: true, value: true };
      if (raw === '0' || raw === 'false') return { ok: true, value: false };
      return { ok: false };
    case 'number': {
      const n = parseStrictIntInRange(raw, spec.min, spec.max);
      if (n === null) return { ok: false };
      return { ok: true, value: n };
    }
    case 'nullable-number': {
      if (raw === 'null') return { ok: true, value: null };
      const n = parseStrictIntInRange(raw, spec.min, spec.max);
      if (n === null) return { ok: false };
      return { ok: true, value: n };
    }
    case 'select': {
      const match = spec.options.find((opt) => opt.value === raw);
      return match ? { ok: true, value: match.value } : { ok: false };
    }
    case 'power-list': {
      if (raw === '' || raw === 'none') return { ok: true, value: [] };
      const parts = raw.split('+').filter(Boolean);
      const out: PowerName[] = [];
      for (const part of parts) {
        const parsed = v.safeParse(powerPicklist, part);
        if (!parsed.success) return { ok: false };
        if (!out.includes(parsed.output)) out.push(parsed.output);
      }
      return { ok: true, value: out };
    }
    default: {
      const exhaustive: never = spec;
      return exhaustive;
    }
  }
};

/**
 * Encodes only ruleset keys that differ from `base` into a compact, readable URL string
 * (`key:value,key:value`), returning `undefined` when identical to `base`.
 */
export const encodeRulesetOverridesParam = (
  ruleset: RulesetConfig,
  base: RulesetConfig = CANONICAL_ONLINE_RULESET,
): string | undefined => {
  const diffs = diffRulesetFromBase(ruleset, base);
  if (diffs.length === 0) return undefined;
  return diffs.map((d) => `${d.key}:${serializeToken(d.currentValue)}`).join(',');
};

/**
 * Decodes a `rules` URL query param (`key:value,...`) onto `base` without throwing.
 * Invalid tokens are reported in `invalidTokens` rather than silently dropped.
 */
export const decodeRulesetOverridesParam = (
  raw: string | undefined,
  base: RulesetConfig = CANONICAL_ONLINE_RULESET,
): {
  readonly ruleset: RulesetConfig;
  readonly invalidTokens: readonly string[];
} => {
  if (!raw || raw.trim().length === 0) {
    return { ruleset: base, invalidTokens: [] };
  }
  const patch: Record<string, unknown> = {};
  const invalidTokens: string[] = [];

  for (const part of raw.split(',')) {
    const trimmed = part.trim();
    if (!trimmed) continue;
    const sep = trimmed.indexOf(':');
    if (sep <= 0) {
      invalidTokens.push(trimmed);
      continue;
    }
    const rawKey = trimmed.slice(0, sep).trim();
    const rawVal = trimmed.slice(sep + 1).trim();
    if (!isTunableRulesetKey(rawKey)) {
      invalidTokens.push(trimmed);
      continue;
    }
    const spec = RULESET_VARIATION_CATALOG[rawKey];
    const parsed = parseTokenForSpec(spec, rawVal);
    if (!parsed.ok) {
      invalidTokens.push(trimmed);
      continue;
    }
    patch[rawKey] = parsed.value;
  }

  if (Object.keys(patch).length === 0) {
    return { ruleset: base, invalidTokens };
  }

  const merged = createRuleset({
    ...base,
    ...(patch as Partial<RulesetConfig>),
    id: base.id,
    name: base.name,
    description: base.description,
    targetPointsByPlayerCount: base.targetPointsByPlayerCount,
  });
  return { ruleset: merged, invalidTokens };
};
