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

export type SanctuarySlot = 'deviance' | 'know-how' | 'luck' | 'none';

export const SANCTUARY_SLOT_OPTIONS: readonly {
  readonly value: SanctuarySlot;
  readonly label: string;
  readonly description: string;
}[] = [
  {
    value: 'deviance',
    label: 'Deviance',
    description: 'Deviance becomes Sanctuary shield (canonical).',
  },
  {
    value: 'know-how',
    label: 'Know-How',
    description: 'Know-How becomes Sanctuary shield; Deviance keeps card-swapping.',
  },
  {
    value: 'luck',
    label: 'Luck',
    description: 'Luck becomes Sanctuary shield; Know-How stays remove-only.',
  },
  {
    value: 'none',
    label: 'None',
    description: 'No power is replaced by Sanctuary; Know-How stays remove-only.',
  },
];

export const resolveSanctuarySlot = (ruleset: RulesetConfig): SanctuarySlot => {
  if (ruleset.knowHowMode === 'sanctuary') return 'know-how';
  if (ruleset.luckMode === 'sanctuary') return 'luck';
  if (ruleset.devianceMode === 'sanctuary') return 'deviance';
  return 'none';
};

/**
 * Switches which power occupies the active `sanctuary_slot` while keeping
 * non-Sanctuary Know-How strictly locked to `'remove-only'`.
 */
export const applySanctuarySlot = (ruleset: RulesetConfig, slot: SanctuarySlot): RulesetConfig => {
  const nonSanctuaryLuck = ruleset.luckMode === 'sanctuary' ? 'draw3-keep3' : ruleset.luckMode;
  switch (slot) {
    case 'deviance':
      return applyLockedRulesetAxes({
        ...ruleset,
        devianceMode: 'sanctuary',
        knowHowMode: 'remove-only',
        luckMode: nonSanctuaryLuck,
      });
    case 'know-how':
      return applyLockedRulesetAxes({
        ...ruleset,
        devianceMode: 'swap-cards',
        knowHowMode: 'sanctuary',
        luckMode: nonSanctuaryLuck,
      });
    case 'luck':
      return applyLockedRulesetAxes({
        ...ruleset,
        devianceMode: 'swap-cards',
        knowHowMode: 'remove-only',
        luckMode: 'sanctuary',
      });
    case 'none':
      return applyLockedRulesetAxes({
        ...ruleset,
        devianceMode: 'swap-cards',
        knowHowMode: 'remove-only',
        luckMode: nonSanctuaryLuck,
      });
    default: {
      const exhaustive: never = slot;
      return exhaustive;
    }
  }
};
