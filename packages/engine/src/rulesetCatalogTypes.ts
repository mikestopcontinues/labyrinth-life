import {
  RULESET_FIELD_CATALOG,
  type AxisGroup,
  type AxisGroupMeta,
  type RulesetSpec,
} from '@lablife/contract';

export type RulesetVariationGroup = AxisGroup;
export type RulesetVariationGroupMeta = AxisGroupMeta;

export const RULESET_VARIATION_GROUPS: readonly RulesetVariationGroupMeta[] =
  RULESET_FIELD_CATALOG.groups;

export type RulesetFieldKey = keyof RulesetSpec;

export type SelectOptionSpec<V extends string = string> = {
  readonly value: V;
  readonly label: string;
  readonly description: string;
};

export type RulesetVariationSpec =
  | {
      readonly key: RulesetFieldKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'select';
      readonly options: readonly SelectOptionSpec[];
    }
  | {
      readonly key: RulesetFieldKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'boolean';
    }
  | {
      readonly key: RulesetFieldKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'defense-slot';
    };
