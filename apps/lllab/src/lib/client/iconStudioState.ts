import { CANONICAL_POWER_META } from '@lablife/ui/svelte';
import * as v from 'valibot';
import type { IconCandidate, RankedIconSet } from '~/lib/domain/apiSchemas';

export type { IconCandidate, RankedIconSet };

export const ICON_STUDIO_STORAGE_KEY = 'lllab-icon-explorer-state-v1';

export const IconStorageSchema = v.object({
  activePower: v.optional(v.string()),
  activeSetId: v.optional(v.string()),
  selectedByPower: v.optional(v.record(v.string(), v.string())),
});

export type StoredIconState = v.InferOutput<typeof IconStorageSchema>;

const PRODUCTION_DEVIANCE_ICON_ID = 'deviance__carbon_baseline__00';

export function buildProductionDefaultIconIds(
  mikeWorking: Readonly<Record<string, string>>,
): Record<string, string> {
  return {
    ...mikeWorking,
    deviance: PRODUCTION_DEVIANCE_ICON_ID,
  };
}

/**
 * Resolves the `iconsByPower` selection map for a deep-linked preset set ID
 * (`LOCKED_CANONICAL`, `MIKE_WORKING`, or a ranked permutation set ID).
 * Returns `null` when the requested preset is not yet loaded or does not exist.
 */
export function resolvePresetIconsBySetId(
  setId: string,
  rankedSets: readonly RankedIconSet[],
  mikeWorking: Readonly<Record<string, string>>,
): Record<string, string> | null {
  if (setId === 'LOCKED_CANONICAL') return {};
  if (setId === 'MIKE_WORKING') {
    return Object.keys(mikeWorking).length > 0 ? { ...mikeWorking } : null;
  }
  const matched = rankedSets.find((rs) => rs.setId === setId);
  return matched ? { ...matched.iconsByPower } : null;
}

export function resolveIconSvgPath(
  power: string,
  selectedByPower: Readonly<Record<string, string>>,
  candidateById: ReadonlyMap<string, Pick<IconCandidate, 'svgPathD' | 'balancedSvgPathD'>>,
): string {
  const cid = selectedByPower[power];
  if (cid) {
    const cand = candidateById.get(cid);
    if (cand) {
      return cand.balancedSvgPathD ?? cand.svgPathD;
    }
  }
  return CANONICAL_POWER_META[power]?.iconPath ?? '';
}
