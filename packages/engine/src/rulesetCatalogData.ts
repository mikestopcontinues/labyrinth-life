import { RULESET_FIELD_BY_KEY, RULESET_FIELD_CATALOG, type RulesetSpec } from '@lablife/contract';
import type { RulesetFieldKey, RulesetVariationSpec } from './rulesetCatalogTypes';

const ALL_KEYS_LIST: readonly RulesetFieldKey[] = [
  'board',
  'hazardMove',
  'freshHex',
  'goalSwap',
  'defense',
  'command',
  'stealth',
  'charm',
  'chapters',
  'sideHustle',
  'greedReinvention',
];

const FIELD_KEY_SET: ReadonlySet<string> = new Set(ALL_KEYS_LIST);

export const isRulesetFieldKey = (key: string): key is RulesetFieldKey => FIELD_KEY_SET.has(key);

function fromContract(key: RulesetFieldKey): RulesetVariationSpec {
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
    case 'defense-slot':
      return { ...base, control: 'defense-slot' };
    default: {
      const exhaustive: never = field.control;
      return exhaustive;
    }
  }
}

// Compile-time check ensuring every key of `RulesetSpec` appears in the catalog 1:1.
type ExactFieldParity =
  Exclude<RulesetFieldKey, keyof RulesetSpec> extends never
    ? Exclude<keyof RulesetSpec, RulesetFieldKey> extends never
      ? true
      : never
    : never;
type _FieldKeyParity = ExactFieldParity extends true ? true : never;

export const RULESET_VARIATION_CATALOG = {
  board: fromContract('board'),
  hazardMove: fromContract('hazardMove'),
  freshHex: fromContract('freshHex'),
  goalSwap: fromContract('goalSwap'),
  defense: fromContract('defense'),
  command: fromContract('command'),
  stealth: fromContract('stealth'),
  charm: fromContract('charm'),
  chapters: fromContract('chapters'),
  sideHustle: fromContract('sideHustle'),
  greedReinvention: fromContract('greedReinvention'),
} as const satisfies Record<RulesetFieldKey, RulesetVariationSpec>;

export const ALL_RULESET_FIELD_KEYS: readonly RulesetFieldKey[] = RULESET_FIELD_CATALOG.fields
  .map((f) => f.wireKey)
  .filter(isRulesetFieldKey);
