import { CANONICAL_ONLINE_RULESET, CANONICAL_RULESET } from './ruleset';
import { ALL_TUNABLE_RULESET_KEYS, RULESET_VARIATION_CATALOG } from './rulesetCatalogData';
import type { RulesetVariationGroup, TunableRulesetKey } from './rulesetCatalogTypes';
import type { RulesetConfig } from './types';

export type VariationOnlineGate = {
  readonly enabled: boolean;
  readonly disabledReason?: string;
  readonly disabledOptions?: Readonly<Record<string, string>>;
};

export type OnlineRulesetPolicy = Readonly<Partial<Record<TunableRulesetKey, VariationOnlineGate>>>;

/**
 * Central enable/disable gate controlling which engine variations are live in the online app.
 * Flip any entry here to expose or retire a variation without diverging from the engine schema.
 */
export const ONLINE_RULESET_POLICY: OnlineRulesetPolicy = {
  maxChainDepth: {
    enabled: false,
    disabledReason: 'Retired in favor of the canonical Repeats-Vanish power chain rule.',
  },
  powerChainMode: {
    enabled: true,
    disabledOptions: {
      'max-depth': 'Hard chain depth caps are retired online.',
    },
  },
  sabotageCooldownTurns: {
    enabled: false,
    disabledReason: 'Retired during v8 balance calibration; superseded by Sanctuary shields.',
  },
  boardModifyScope: {
    enabled: false,
    disabledReason: 'Retired during v8 calibration; full-board targeting is canonical.',
  },
  placementScope: {
    enabled: false,
    disabledReason: 'Retired during v8 calibration; standard maze placement is canonical.',
  },
  placementOverflowMode: {
    enabled: true,
    disabledOptions: {
      stack: 'Skyscraper stacking is retired online in favor of replace-to-discard.',
    },
  },
  avatarSinglePowerGoal: {
    enabled: false,
    disabledReason: 'Experimental Avatar mode is currently disabled for online play.',
  },
  avatarAbilityCharges: {
    enabled: false,
    disabledReason: 'Experimental Avatar abilities are currently disabled for online play.',
  },
};

export const isVariationEnabledOnline = (
  key: TunableRulesetKey,
  policy: OnlineRulesetPolicy = ONLINE_RULESET_POLICY,
): boolean => policy[key]?.enabled !== false;

export const getVariationDisabledReason = (
  key: TunableRulesetKey,
  policy: OnlineRulesetPolicy = ONLINE_RULESET_POLICY,
): string | undefined => (policy[key]?.enabled === false ? policy[key]?.disabledReason : undefined);

export const getOptionDisabledReason = (
  key: TunableRulesetKey,
  optionValue: string,
  policy: OnlineRulesetPolicy = ONLINE_RULESET_POLICY,
): string | undefined => {
  const gate = policy[key];
  if (!gate) return undefined;
  if (!gate.enabled) return gate.disabledReason ?? 'Disabled for online play.';
  return gate.disabledOptions?.[optionValue];
};

export const getEffectiveRulesetValue = (
  rs: RulesetConfig,
  key: TunableRulesetKey,
): RulesetConfig[TunableRulesetKey] => {
  const val = rs[key];
  if (val !== undefined) return val;
  switch (key) {
    case 'playmatRimMode':
      return 'full18-loops';
    case 'overdriveMode':
      return 'none';
    case 'devianceMode':
      return 'swap-cards';
    case 'knowHowMode':
      return 'remove-only';
    case 'sanctuaryMode':
      return 'self-or-perimeter';
    case 'luckMode':
      return 'discard-and-draw';
    case 'commandMode':
      return 'canonical';
    case 'voidBehavior':
      return 'replace-goal';
    case 'hazardMoveMode':
      return 'stop-on-hazard';
    case 'voidPoints':
      return 0;
    case 'luckDrawCount':
      return 3;
    case 'turnOrderMode':
      return 'move-then-play';
    case 'boardModifyScope':
    case 'placementScope':
      return 'any-board';
    case 'sabotageCooldownTurns':
    case 'avatarAbilityCharges':
      return 0;
    case 'avatarSinglePowerGoal':
    case 'optionalPower':
      return false;
    case 'freshHexMode':
      return 'off';
    case 'goalSwapMode':
      return 'blind-top';
    case 'greedReinvention':
    case 'lastLapFinale':
    case 'midStridePlay':
      return false;
    case 'chaptersMode':
    case 'sideHustleMode':
      return 'off';
    case 'marketMode':
      return 'blind-deck';
    case 'creativityMode':
      return 'board-only';
    case 'faithMode':
      return 'own-goal-only';
    case 'twoPlayerMode':
      return 'standard';
    default:
      return CANONICAL_RULESET[key];
  }
};

const valuesEqual = (a: unknown, b: unknown): boolean => {
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((item, idx) => item === b[idx]);
  }
  return a === b;
};

export type RulesetDiffEntry = {
  readonly key: TunableRulesetKey;
  readonly label: string;
  readonly group: RulesetVariationGroup;
  readonly currentValue: unknown;
  readonly baseValue: unknown;
};

export const diffRulesetFromBase = (
  ruleset: RulesetConfig,
  base: RulesetConfig = CANONICAL_ONLINE_RULESET,
): readonly RulesetDiffEntry[] => {
  const diffs: RulesetDiffEntry[] = [];
  for (const key of ALL_TUNABLE_RULESET_KEYS) {
    const currentValue = getEffectiveRulesetValue(ruleset, key);
    const baseValue = getEffectiveRulesetValue(base, key);
    if (!valuesEqual(currentValue, baseValue)) {
      const spec = RULESET_VARIATION_CATALOG[key];
      diffs.push({
        key,
        label: spec.label,
        group: spec.group,
        currentValue,
        baseValue,
      });
    }
  }
  return diffs;
};

export type OnlinePolicyViolation = {
  readonly key: TunableRulesetKey;
  readonly label: string;
  readonly value: unknown;
  readonly reason: string;
};

export type OnlineRulesetValidation =
  | { readonly ok: true }
  | { readonly ok: false; readonly violations: readonly OnlinePolicyViolation[] };

/**
 * Validates that a ruleset does not activate any variation or option disabled by `ONLINE_RULESET_POLICY`.
 * Disabled variations remain valid as long as they stay at their canonical baseline value.
 */
export const validateOnlineRuleset = (
  ruleset: RulesetConfig,
  policy: OnlineRulesetPolicy = ONLINE_RULESET_POLICY,
  canonicalBase: RulesetConfig = CANONICAL_ONLINE_RULESET,
): OnlineRulesetValidation => {
  const violations: OnlinePolicyViolation[] = [];

  for (const key of ALL_TUNABLE_RULESET_KEYS) {
    const gate = policy[key];
    if (!gate) continue;
    const currentValue = getEffectiveRulesetValue(ruleset, key);
    const baseValue = getEffectiveRulesetValue(canonicalBase, key);
    const spec = RULESET_VARIATION_CATALOG[key];

    if (!gate.enabled) {
      if (!valuesEqual(currentValue, baseValue)) {
        violations.push({
          key,
          label: spec.label,
          value: currentValue,
          reason: gate.disabledReason ?? `${spec.label} is not available online.`,
        });
      }
      continue;
    }

    const disabledOptReason =
      typeof currentValue === 'string' ? gate.disabledOptions?.[currentValue] : undefined;
    if (disabledOptReason) {
      violations.push({
        key,
        label: spec.label,
        value: currentValue,
        reason: disabledOptReason,
      });
    }
  }

  return violations.length === 0 ? { ok: true } : { ok: false, violations };
};
