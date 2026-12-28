import { CANONICAL_POWER_META, HUE_PAIRED_ORDER } from '@lablife/ui';
import {
  createEffect,
  createMemo,
  createSignal,
  untrack,
  type Accessor,
  type Setter,
} from 'solid-js';
import * as v from 'valibot';
import { fetchIconCandidatesForPower, type IconStudioPayload } from '~/lib/client/api';
import { parseRecordArray, parseStringRecord } from '~/lib/domain/narrow';

export interface IconCandidate {
  id: string;
  power: string;
  title?: string;
  svgPathD: string;
  balancedSvgPathD?: string;
  totalScore100: number;
  rankWithinPower: number;
}

export interface RankedIconSet {
  setId: string;
  name: string;
  strategyTag: string;
  description: string;
  rank: number;
  iconsByPower: Record<string, string>;
  totalSetScore100?: number;
  maxPairwiseRotationalIou?: number;
}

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

export interface UseIconCandidateStoreOptions {
  readonly permutations: Accessor<IconStudioPayload['permutations']>;
  readonly selectedByPower: Accessor<Record<string, string>>;
  readonly setSelectedByPower?: Setter<Record<string, string>>;
  readonly initialized: Accessor<boolean>;
  readonly activePower?: Accessor<string>;
  readonly pruneStale?: boolean;
}

export function useIconCandidateStore(options: UseIconCandidateStoreOptions) {
  const [extraByPower, setExtraByPower] = createSignal<Record<string, readonly IconCandidate[]>>(
    {},
  );
  const inFlightPowers = new Set<string>();
  const attemptedPowers = new Set<string>();

  const loadedPowers = createMemo(() => {
    const raw = options.permutations()?.loadedPowers;
    const set = new Set<string>();
    if (Array.isArray(raw)) {
      for (const p of raw) {
        if (typeof p === 'string') set.add(p);
      }
    }
    for (const p of Object.keys(extraByPower())) {
      set.add(p);
    }
    return set;
  });

  const candidates = createMemo(() => {
    const base = parseRecordArray<IconCandidate>(options.permutations()?.candidates);
    const extraLists = Object.values(extraByPower());
    if (extraLists.length === 0) return base;
    const byId = new Map<string, IconCandidate>();
    for (const c of base) byId.set(c.id, c);
    for (const list of extraLists) {
      for (const c of list) byId.set(c.id, c);
    }
    return [...byId.values()];
  });

  const candidateById = createMemo(() => new Map(candidates().map((c) => [c.id, c])));

  const candidatesByPower = createMemo(() => {
    const map = new Map<string, IconCandidate[]>();
    for (const p of HUE_PAIRED_ORDER) map.set(p, []);
    for (const c of candidates()) {
      const list = map.get(c.power);
      if (list) list.push(c);
    }
    for (const list of map.values()) {
      list.sort((a, b) => a.rankWithinPower - b.rankWithinPower);
    }
    return map;
  });

  const rankedSets = createMemo(() =>
    parseRecordArray<RankedIconSet>(options.permutations()?.rankedSets),
  );
  const mikeWorking = createMemo(() =>
    parseStringRecord(options.permutations()?.mikeWorkingSelection),
  );
  const productionDefaultIds = createMemo(() => buildProductionDefaultIconIds(mikeWorking()));

  function pruneStalePowerSelection(power: string, validIds: ReadonlySet<string>) {
    if (!options.pruneStale || !options.setSelectedByPower) return;
    options.setSelectedByPower((prev) => {
      const cid = prev[power];
      if (!cid || validIds.has(cid)) return prev;
      const next = { ...prev };
      delete next[power];
      return next;
    });
  }

  function ensurePowerLoaded(power: string) {
    if (!HUE_PAIRED_ORDER.includes(power)) return;
    if (
      untrack(() => loadedPowers().has(power)) ||
      inFlightPowers.has(power) ||
      attemptedPowers.has(power)
    ) {
      return;
    }
    inFlightPowers.add(power);
    attemptedPowers.add(power);
    void fetchIconCandidatesForPower(power)
      .then((res) => {
        const list = parseRecordArray<IconCandidate>(res.candidates);
        setExtraByPower((prev) => ({ ...prev, [power]: list }));
        if (options.pruneStale) {
          pruneStalePowerSelection(power, new Set(list.map((c) => c.id)));
        }
      })
      .catch(() => {
        // Leave in attemptedPowers so transient failures do not spin an infinite refetch loop.
      })
      .finally(() => {
        inFlightPowers.delete(power);
      });
  }

  createEffect(
    () => ({
      init: options.initialized(),
      activePower: options.activePower ? options.activePower() : null,
      sel: options.selectedByPower(),
      byId: candidateById(),
      loaded: loadedPowers(),
    }),
    ({ init, activePower, sel, byId, loaded }) => {
      if (!init) return;
      if (activePower) {
        ensurePowerLoaded(activePower);
      }
      const stalePowers: string[] = [];
      for (const [pow, cid] of Object.entries(sel)) {
        if (!cid || byId.has(cid)) continue;
        if (loaded.has(pow)) {
          if (options.pruneStale) stalePowers.push(pow);
        } else {
          ensurePowerLoaded(pow);
        }
      }
      if (options.pruneStale && stalePowers.length > 0 && options.setSelectedByPower) {
        options.setSelectedByPower((prev) => {
          const next = { ...prev };
          let changed = false;
          for (const pow of stalePowers) {
            const cid = prev[pow];
            if (cid && !byId.has(cid)) {
              delete next[pow];
              changed = true;
            }
          }
          return changed ? next : prev;
        });
      }
    },
  );

  function resolveIconPath(power: string): string {
    return resolveIconSvgPath(power, options.selectedByPower(), candidateById());
  }

  const iconOverrides = createMemo(() => {
    const sel = options.selectedByPower();
    const byId = candidateById();
    const out: Record<string, string> = {};
    for (const p of HUE_PAIRED_ORDER) {
      out[p] = resolveIconSvgPath(p, sel, byId);
    }
    return out;
  });

  return {
    loadedPowers,
    candidates,
    candidateById,
    candidatesByPower,
    rankedSets,
    mikeWorking,
    productionDefaultIds,
    ensurePowerLoaded,
    resolveIconPath,
    iconOverrides,
  };
}
