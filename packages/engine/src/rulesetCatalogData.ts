import type { RulesetVariationSpec, TunableRulesetKey } from './rulesetCatalogTypes';
import { CORE_RULESET_VARIATION_SPECS } from './rulesetCoreSpecs';
import { POWER_RULESET_VARIATION_SPECS } from './rulesetPowerSpecs';
import { WAVE_AND_TABLE_VARIATION_SPECS } from './rulesetWaveSpecs';

/**
 * Single source of truth mapping every tunable `RulesetConfig` key to its UI presentation,
 * group, bounds, and plain-English explanations.
 *
 * Exhaustively typed over `TunableRulesetKey` so adding any new variation to the engine
 * without declaring its catalog metadata fails TypeScript type-checking immediately.
 */
export const RULESET_VARIATION_CATALOG = {
  ...CORE_RULESET_VARIATION_SPECS,
  ...POWER_RULESET_VARIATION_SPECS,
  ...WAVE_AND_TABLE_VARIATION_SPECS,
} as const satisfies Record<TunableRulesetKey, RulesetVariationSpec>;

export const isTunableRulesetKey = (key: string): key is TunableRulesetKey =>
  Object.prototype.hasOwnProperty.call(RULESET_VARIATION_CATALOG, key);

export const ALL_TUNABLE_RULESET_KEYS: readonly TunableRulesetKey[] =
  Object.keys(RULESET_VARIATION_CATALOG).filter(isTunableRulesetKey);
