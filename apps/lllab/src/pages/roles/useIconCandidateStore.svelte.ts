import { HUE_PAIRED_ORDER } from '@lablife/ui/svelte';
import { untrack } from 'svelte';
import { fetchIconCandidatesForPower, type IconStudioPayload } from '~/lib/client/api';
import {
  buildProductionDefaultIconIds,
  resolveIconSvgPath,
  type IconCandidate,
  type RankedIconSet,
} from '~/lib/client/iconStudioState';

export interface UseIconCandidateStoreOptions {
  readonly getPermutations: () => IconStudioPayload['permutations'] | undefined;
  readonly getSelectedByPower: () => Record<string, string>;
  readonly setSelectedByPower?: (next: Record<string, string>) => void;
  readonly getInitialized: () => boolean;
  readonly getActivePower?: () => string;
  readonly pruneStale?: boolean;
}

export function useIconCandidateStore(options: UseIconCandidateStoreOptions) {
  let extraByPower = $state.raw<Record<string, readonly IconCandidate[]>>({});
  const inFlightPowers = new Set<string>();
  const attemptedPowers = new Set<string>();

  const loadedPowers = $derived.by(() => {
    const raw = options.getPermutations()?.loadedPowers;
    const set = new Set<string>();
    if (Array.isArray(raw)) {
      for (const p of raw) {
        if (typeof p === 'string') set.add(p);
      }
    }
    for (const p of Object.keys(extraByPower)) {
      set.add(p);
    }
    return set;
  });

  const candidates = $derived.by(() => {
    const base = options.getPermutations()?.candidates ?? [];
    const extraLists = Object.values(extraByPower);
    if (extraLists.length === 0) return base;
    const byId = new Map<string, IconCandidate>();
    for (const c of base) byId.set(c.id, c);
    for (const list of extraLists) {
      for (const c of list) byId.set(c.id, c);
    }
    return [...byId.values()];
  });

  const candidateById = $derived(new Map(candidates.map((c) => [c.id, c])));

  const candidatesByPower = $derived.by(() => {
    const map = new Map<string, IconCandidate[]>();
    for (const p of HUE_PAIRED_ORDER) map.set(p, []);
    for (const c of candidates) {
      const list = map.get(c.power);
      if (list) list.push(c);
    }
    for (const list of map.values()) {
      list.sort((a, b) => a.rankWithinPower - b.rankWithinPower);
    }
    return map;
  });

  const rankedSets = $derived<readonly RankedIconSet[]>(
    options.getPermutations()?.rankedSets ?? [],
  );
  const mikeWorking = $derived<Readonly<Record<string, string>>>(
    options.getPermutations()?.mikeWorkingSelection ?? {},
  );
  const productionDefaultIds = $derived(buildProductionDefaultIconIds(mikeWorking));

  function pruneStalePowerSelection(power: string, validIds: ReadonlySet<string>): void {
    if (!options.pruneStale || !options.setSelectedByPower) return;
    const prev = untrack(() => options.getSelectedByPower());
    const cid = prev[power];
    if (!cid || validIds.has(cid)) return;
    const next = { ...prev };
    delete next[power];
    options.setSelectedByPower(next);
  }

  function ensurePowerLoaded(power: string): void {
    if (!HUE_PAIRED_ORDER.includes(power)) return;
    if (
      untrack(() => loadedPowers.has(power)) ||
      inFlightPowers.has(power) ||
      attemptedPowers.has(power)
    ) {
      return;
    }
    inFlightPowers.add(power);
    attemptedPowers.add(power);
    void fetchIconCandidatesForPower(power)
      .then((res) => {
        const list = res.candidates;
        extraByPower = { ...extraByPower, [power]: list };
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

  $effect(() => {
    if (!options.getInitialized()) return;
    const activePower = options.getActivePower ? options.getActivePower() : null;
    const sel = options.getSelectedByPower();
    const byId = candidateById;
    const loaded = loadedPowers;
    untrack(() => {
      if (activePower) ensurePowerLoaded(activePower);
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
        const next = { ...sel };
        let changed = false;
        for (const pow of stalePowers) {
          const cid = next[pow];
          if (cid && !byId.has(cid)) {
            delete next[pow];
            changed = true;
          }
        }
        if (changed) options.setSelectedByPower(next);
      }
    });
  });

  function resolveIconPath(power: string): string {
    return resolveIconSvgPath(power, options.getSelectedByPower(), candidateById);
  }

  const iconOverrides = $derived.by(() => {
    const sel = options.getSelectedByPower();
    const byId = candidateById;
    const out: Record<string, string> = {};
    for (const p of HUE_PAIRED_ORDER) {
      out[p] = resolveIconSvgPath(p, sel, byId);
    }
    return out;
  });

  return {
    get loadedPowers() {
      return loadedPowers;
    },
    get candidates() {
      return candidates;
    },
    get candidateById() {
      return candidateById;
    },
    get candidatesByPower() {
      return candidatesByPower;
    },
    get rankedSets() {
      return rankedSets;
    },
    get mikeWorking() {
      return mikeWorking;
    },
    get productionDefaultIds() {
      return productionDefaultIds;
    },
    get iconOverrides() {
      return iconOverrides;
    },
    ensurePowerLoaded,
    resolveIconPath,
  };
}
