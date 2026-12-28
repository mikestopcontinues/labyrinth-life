import { RULESET_FIELD_CATALOG, type AxisGroup, type AxisGroupMeta } from '@lablife/contract';
import type { RulesetConfig } from './types';

export type RulesetVariationGroup = AxisGroup;
export type RulesetVariationGroupMeta = AxisGroupMeta;

export const RULESET_VARIATION_GROUPS: readonly RulesetVariationGroupMeta[] =
  RULESET_FIELD_CATALOG.groups;

export type NonTunableRulesetKey = 'id' | 'name' | 'description' | 'targetPointsByPlayerCount';
export type TunableRulesetKey = Exclude<keyof RulesetConfig, NonTunableRulesetKey>;

export type SelectOptionSpec<V extends string = string> = {
  readonly value: V;
  readonly label: string;
  readonly description: string;
};

export type RulesetVariationSpec =
  | {
      readonly key: TunableRulesetKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'select';
      readonly options: readonly SelectOptionSpec[];
    }
  | {
      readonly key: TunableRulesetKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'boolean';
    }
  | {
      readonly key: TunableRulesetKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'number';
      readonly min: number;
      readonly max: number;
      readonly step?: number;
      readonly unit?: string;
    }
  | {
      readonly key: TunableRulesetKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'nullable-number';
      readonly min: number;
      readonly max: number;
      readonly nullLabel: string;
      readonly unit?: string;
    }
  | {
      readonly key: TunableRulesetKey;
      readonly group: RulesetVariationGroup;
      readonly label: string;
      readonly description: string;
      readonly control: 'power-list';
    };
