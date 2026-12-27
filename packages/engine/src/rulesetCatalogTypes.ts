import type { RulesetConfig } from './types';

export type RulesetVariationGroup =
  | 'turn-setup'
  | 'movement-hazards'
  | 'powers'
  | 'scoring-endgame'
  | 'table-playmat';

export type RulesetVariationGroupMeta = {
  readonly id: RulesetVariationGroup;
  readonly label: string;
  readonly description: string;
};

export const RULESET_VARIATION_GROUPS: readonly RulesetVariationGroupMeta[] = [
  {
    id: 'turn-setup',
    label: 'Turn & Setup',
    description: 'Turn sequence, opening hand size, and card-play pacing.',
  },
  {
    id: 'movement-hazards',
    label: 'Movement & Hazards',
    description: 'Explorer steps, dead-ends, voids, goal swaps, and fresh-hex scoring.',
  },
  {
    id: 'powers',
    label: 'Powers',
    description: 'Power variants, Sanctuary protection, chains, and optional power activation.',
  },
  {
    id: 'scoring-endgame',
    label: 'Scoring & Endgame',
    description: 'Points per match/hazard, score floor, reshuffles, and deck exhaustion.',
  },
  {
    id: 'table-playmat',
    label: 'Table & Play Mat',
    description: 'Open table vs. 37-hex Play Mat, rim loops, radius limits, and maze connectivity.',
  },
];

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
