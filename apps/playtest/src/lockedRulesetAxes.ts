import {
  ALL_TUNABLE_RULESET_KEYS,
  CANONICAL_ONLINE_RULESET,
  createRuleset,
  type RulesetConfig,
  type TunableRulesetKey,
} from '@lablife/engine';

/**
 * The 5 locked multiplayer ruleset axes (`deck_exhaustion = reshuffle`,
 * `know_how_override = remove-only`, `hazards = physical-only`,
 * `power_use = optional`, `turn_order = choice`) mapped to their tunable
 * engine wire keys so Playtest hides them from Settings and prevents drift.
 */
const LOCKED_RULESET_KEYS: ReadonlySet<TunableRulesetKey> = new Set<TunableRulesetKey>([
  'deckExhaustionMode',
  'knowHowMode',
  'mismatchPoints',
  'deadEndPenalty',
  'voidPoints',
  'optionalPower',
  'turnOrderMode',
]);

export const isLockedRulesetKey = (key: TunableRulesetKey): boolean => LOCKED_RULESET_KEYS.has(key);

export const EXPOSED_TUNABLE_RULESET_KEYS: readonly TunableRulesetKey[] =
  ALL_TUNABLE_RULESET_KEYS.filter((key) => !isLockedRulesetKey(key));

/**
 * Clamps the 5 locked MP ruleset axes to their canonical selections while
 * preserving `knowHowMode: 'sanctuary'` when Know-How occupies the Sanctuary
 * slot (controlled by `sanctuary_slot`, not `know_how_override`).
 */
export const applyLockedRulesetAxes = (ruleset: RulesetConfig): RulesetConfig =>
  createRuleset({
    ...ruleset,
    id: ruleset.id,
    name: ruleset.name,
    description: ruleset.description,
    targetPointsByPlayerCount: ruleset.targetPointsByPlayerCount,
    deckExhaustionMode: 'reshuffle-then-sudden-death',
    knowHowMode: ruleset.knowHowMode === 'sanctuary' ? 'sanctuary' : 'remove-only',
    mismatchPoints: 0,
    deadEndPenalty: -1,
    voidPoints: -1,
    optionalPower: true,
    turnOrderMode: 'choice-per-turn',
  });

/**
 * Canonical Playtest baseline matching the 5 locked MP ruleset axes while
 * deferring Rust engine / `MP_ENCODER_HASH` pruning to the next retraining wave.
 */
export const PLAYTEST_CANONICAL_RULESET: RulesetConfig =
  applyLockedRulesetAxes(CANONICAL_ONLINE_RULESET);
