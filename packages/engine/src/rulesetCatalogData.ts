import {
  CANONICAL_RULESET_DEFAULTS,
  RULESET_FIELD_BY_KEY,
  RULESET_FIELD_CATALOG,
  type RulesetTunableDefaults,
} from '@lablife/contract';
import type { RulesetVariationSpec, TunableRulesetKey } from './rulesetCatalogTypes';

// Compile-time check: every key of Rust-generated `RulesetTunableDefaults` matches `TunableRulesetKey` 1:1.
type ExactKeyParity =
  Exclude<TunableRulesetKey, keyof RulesetTunableDefaults> extends never
    ? Exclude<keyof RulesetTunableDefaults, TunableRulesetKey> extends never
      ? true
      : never
    : never;
export type _TunableKeyParity = ExactKeyParity extends true ? true : never;

const TUNABLE_KEY_SET: ReadonlySet<string> = new Set(Object.keys(CANONICAL_RULESET_DEFAULTS));

export const isTunableRulesetKey = (key: string): key is TunableRulesetKey =>
  TUNABLE_KEY_SET.has(key);

function fromContract(key: TunableRulesetKey): RulesetVariationSpec {
  const field = RULESET_FIELD_BY_KEY[key];
  const base = {
    key,
    group: field.group,
    label: field.label,
    description: field.description,
  };
  switch (field.control.control) {
    case 'select':
      return { ...base, control: 'select', options: field.control.options };
    case 'boolean':
      return { ...base, control: 'boolean' };
    case 'number':
      return {
        ...base,
        control: 'number',
        min: field.control.min,
        max: field.control.max,
        ...(field.control.step !== undefined ? { step: field.control.step } : {}),
        ...(field.control.unit !== undefined ? { unit: field.control.unit } : {}),
      };
    case 'nullable-number':
      return {
        ...base,
        control: 'nullable-number',
        min: field.control.min,
        max: field.control.max,
        nullLabel: field.control.nullLabel,
        ...(field.control.unit !== undefined ? { unit: field.control.unit } : {}),
      };
    case 'power-list':
      return { ...base, control: 'power-list' };
    default: {
      const exhaustive: never = field.control;
      return exhaustive;
    }
  }
}

/**
 * Single source of truth mapping every tunable `RulesetConfig` key to its UI presentation,
 * group, bounds, and plain-English explanations, derived directly from Rust `lablife-core`
 * via `@lablife/contract`'s `RULESET_FIELD_CATALOG`.
 */
export const RULESET_VARIATION_CATALOG = {
  turnOrderMode: fromContract('turnOrderMode'),
  initialHandSize: fromContract('initialHandSize'),
  hazardMoveMode: fromContract('hazardMoveMode'),
  voidBehavior: fromContract('voidBehavior'),
  goalSwapMode: fromContract('goalSwapMode'),
  freshHexMode: fromContract('freshHexMode'),
  reorientMustFlip: fromContract('reorientMustFlip'),
  matchPoints: fromContract('matchPoints'),
  mismatchPoints: fromContract('mismatchPoints'),
  deadEndPenalty: fromContract('deadEndPenalty'),
  voidPoints: fromContract('voidPoints'),
  allowNegativeScores: fromContract('allowNegativeScores'),
  overdriveMode: fromContract('overdriveMode'),
  deckExhaustionMode: fromContract('deckExhaustionMode'),
  voidOnEmptyDeck: fromContract('voidOnEmptyDeck'),
  deadlockMode: fromContract('deadlockMode'),
  infinitePlaymat: fromContract('infinitePlaymat'),
  playmatRimMode: fromContract('playmatRimMode'),
  optionalPower: fromContract('optionalPower'),
  devianceMode: fromContract('devianceMode'),
  knowHowMode: fromContract('knowHowMode'),
  sanctuaryMode: fromContract('sanctuaryMode'),
  luckMode: fromContract('luckMode'),
  luckDrawCount: fromContract('luckDrawCount'),
  commandMode: fromContract('commandMode'),
  commandSteps: fromContract('commandSteps'),
  commandCanWinOnOtherTurn: fromContract('commandCanWinOnOtherTurn'),
  stealthScoring: fromContract('stealthScoring'),
  stealthAllowRevisitCard: fromContract('stealthAllowRevisitCard'),
  powerChainMode: fromContract('powerChainMode'),
  maxChainDepth: fromContract('maxChainDepth'),
  greedChainLimit: fromContract('greedChainLimit'),
  disabledPowers: fromContract('disabledPowers'),
  sabotageCooldownTurns: fromContract('sabotageCooldownTurns'),
  avatarSinglePowerGoal: fromContract('avatarSinglePowerGoal'),
  avatarAbilityCharges: fromContract('avatarAbilityCharges'),
  greedReinvention: fromContract('greedReinvention'),
  chaptersMode: fromContract('chaptersMode'),
  sideHustleMode: fromContract('sideHustleMode'),
  lastLapFinale: fromContract('lastLapFinale'),
  midStridePlay: fromContract('midStridePlay'),
  marketMode: fromContract('marketMode'),
  creativityMode: fromContract('creativityMode'),
  faithMode: fromContract('faithMode'),
  twoPlayerMode: fromContract('twoPlayerMode'),
  boardRadiusLimit: fromContract('boardRadiusLimit'),
  connectivityMode: fromContract('connectivityMode'),
  placementOverflowMode: fromContract('placementOverflowMode'),
  boardModifyScope: fromContract('boardModifyScope'),
  placementScope: fromContract('placementScope'),
} as const satisfies Record<TunableRulesetKey, RulesetVariationSpec>;

export const ALL_TUNABLE_RULESET_KEYS: readonly TunableRulesetKey[] = RULESET_FIELD_CATALOG.fields
  .map((f) => f.wireKey)
  .filter(isTunableRulesetKey);
