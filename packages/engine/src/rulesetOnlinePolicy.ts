import {
  AXIS_CATALOG,
  CANONICAL_RULESET_SPEC,
  extractRulesetAxisValues,
  type AxisId,
  type RulesetSpec,
} from '@lablife/contract';

export type RulesetAxisDiffEntry = {
  readonly axisId: AxisId;
  readonly label: string;
  readonly group: string;
  readonly currentValue: string;
  readonly baseValue: string;
};

/**
 * Diffs any `RulesetSpec` against `base` (defaulting to `CANONICAL_RULESET_SPEC`) across the
 * 14 algebraic v13 axes. In v13, illegal combinations are unrepresentable by construction.
 */
export const diffRulesetFromBase = (
  spec: RulesetSpec,
  base: RulesetSpec = CANONICAL_RULESET_SPEC,
): readonly RulesetAxisDiffEntry[] => {
  const cur = extractRulesetAxisValues(spec);
  const ref = extractRulesetAxisValues(base);
  const diffs: RulesetAxisDiffEntry[] = [];
  for (const axis of AXIS_CATALOG.axes) {
    if (cur[axis.id] !== ref[axis.id]) {
      diffs.push({
        axisId: axis.id,
        label: axis.label,
        group: axis.group,
        currentValue: cur[axis.id],
        baseValue: ref[axis.id],
      });
    }
  }
  return diffs;
};
