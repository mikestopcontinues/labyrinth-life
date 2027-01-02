import { page } from '$app/state';
import { untrack } from 'svelte';
import * as v from 'valibot';
import { saveRoleExplorerBrowserState } from '~/lib/client/api';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import {
  buildRoleDimensionDropdownOptions,
  buildRoleExportPayload,
  countActiveCriticVoters,
  isRoleFlagged,
  ROLE_EXPLORER_STORAGE_KEY,
  RoleStorageSchema,
  type BaselineScorePoint,
  type DimensionFilters,
  type FilterKey,
  type RoleItem,
  type SortKey,
} from '~/lib/client/roleStudioState';
import {
  buildUpdatedSearchHref,
  parseRoleSearch,
  updateSearchParams,
} from '~/lib/client/searchParams';
import { normalizeOntologySlug, type RoleDimensionKey } from '~/lib/domain/roleHealth';
import {
  buildRoleBaselineSnapshot,
  buildRoleExplorerUrlPatch,
  computeBaselineRankMap,
  computeBaselineSummary,
  computeBottom15Ids,
  computeLiveScorePoint,
  computeRoleFilterCounts,
  isRoleSortStale,
  resolveHydratedRoleExplorerPatch,
  selectFilteredAndSortedRoles,
  sortQueuedRolesWeakest,
} from './roleExplorerSelectors';
import type { RoleStudioWorkingSet } from './useRoleStudioWorkingSet.svelte';

export const ROLE_CARD_PAGE_SIZE = 24;

export interface UseRoleExplorerStateOptions {
  readonly ws: RoleStudioWorkingSet;
  readonly getExportOpen: () => boolean;
  readonly onHydrated: () => void;
  readonly onClearEvalError: (roleId: string) => void;
}

export function useRoleExplorerState(options: UseRoleExplorerStateOptions) {
  const { ws } = options;

  let filter = $state<FilterKey>('all');
  let dimFilters = $state.raw<DimensionFilters>({});
  let stemFilter = $state<string | null>(null);
  let sort = $state<SortKey>('weakest');
  let query = $state('');
  let viewMode = $state<'grid' | 'table'>('grid');
  let queuedMap = $state.raw<Record<string, boolean>>({});
  let hydratedStorage = $state(false);
  let visibleCardCount = $state(ROLE_CARD_PAGE_SIZE);
  let loadMoreSentinel = $state.raw<HTMLDivElement | null>(null);
  let baselineSortSnapshot = $state.raw<Record<string, BaselineScorePoint> | null>(null);
  let queuedSnapshot = $state.raw<ReadonlySet<string> | null>(null);
  let dimensionSnapshot = $state.raw<Record<
    string,
    Partial<Record<RoleDimensionKey, readonly string[]>>
  > | null>(null);
  let stemIdsSnapshot = $state.raw<ReadonlyMap<string, ReadonlySet<string>> | null>(null);
  let editedSnapshot = $state.raw<ReadonlySet<string> | null>(null);
  let topClassicSnapshot = $state.raw<ReadonlySet<string> | null>(null);

  let pendingStorageState: Record<string, unknown> | null = null;
  let storageTimer: ReturnType<typeof setTimeout> | null = null;

  const flushPendingStorage = (): void => {
    if (storageTimer !== null) {
      clearTimeout(storageTimer);
      storageTimer = null;
    }
    if (pendingStorageState !== null) {
      const snapshot = pendingStorageState;
      pendingStorageState = null;
      writeStorage(ROLE_EXPLORER_STORAGE_KEY, snapshot);
    }
  };

  const scheduleStorageWrite = (nextState: Record<string, unknown>): void => {
    pendingStorageState = nextState;
    if (storageTimer !== null) clearTimeout(storageTimer);
    storageTimer = setTimeout(flushPendingStorage, 250);
  };

  let lastPushedSearch: string | null = null;

  function syncUrlFromState(): void {
    if (!hydratedStorage || typeof window === 'undefined') return;
    const cur = parseRoleSearch(page.url.search);
    const patch = buildRoleExplorerUrlPatch(
      {
        filter,
        dimFilters,
        stem: stemFilter ?? undefined,
        sort,
        viewMode,
        query,
      },
      cur,
    );
    if (!patch) return;
    const urlPatch = {
      filter: patch.filter,
      ontology: patch.ontology,
      worldLayer: patch.worldLayer,
      register: patch.register,
      comedicDevice: patch.comedicDevice,
      humanDomain: patch.humanDomain,
      stem: patch.stem,
      sort: patch.sort,
      view: patch.view,
      focus: patch.focus,
    };
    const nextHref = buildUpdatedSearchHref(page.url, urlPatch);
    const qIdx = nextHref.indexOf('?');
    lastPushedSearch = qIdx >= 0 ? (nextHref.slice(qIdx).split('#')[0] ?? '') : '';
    void updateSearchParams(page.url, urlPatch);
  }

  let lastSyncedSearch: string | null = null;
  $effect(() => {
    if (typeof window === 'undefined') return;
    const rawSearch = page.url.search;
    if (rawSearch === lastSyncedSearch) return;
    const isFirstHydration = lastSyncedSearch === null;
    lastSyncedSearch = rawSearch;
    if (!isFirstHydration && lastPushedSearch !== null && rawSearch === lastPushedSearch) {
      lastPushedSearch = null;
      return;
    }
    lastPushedSearch = null;
    untrack(() => {
      const searchParams = parseRoleSearch(rawSearch);
      const parsed = isFirstHydration
        ? readStorage(ROLE_EXPLORER_STORAGE_KEY, v.nullable(RoleStorageSchema), null)
        : null;
      if (parsed) ws.applyStoredSelections(parsed);

      const hydrated = resolveHydratedRoleExplorerPatch(parsed, searchParams);
      filter = hydrated.filter ?? 'all';
      dimFilters = hydrated.dimFilters ?? {};
      stemFilter = hydrated.stemFilter ?? null;
      sort = hydrated.sort ?? 'weakest';
      query = hydrated.query ?? '';
      viewMode = hydrated.viewMode ?? 'grid';
      if (isFirstHydration && hydrated.queuedMap !== undefined) {
        queuedMap = hydrated.queuedMap;
      }

      hydratedStorage = true;
      if (isFirstHydration) {
        options.onHydrated();
      } else {
        refreshBaselineSortSnapshot();
        resetPagination();
      }
    });
  });

  $effect(() => {
    if (typeof window === 'undefined') return undefined;
    window.addEventListener('pagehide', flushPendingStorage);
    window.addEventListener('beforeunload', flushPendingStorage);
    return () => {
      window.removeEventListener('pagehide', flushPendingStorage);
      window.removeEventListener('beforeunload', flushPendingStorage);
      flushPendingStorage();
    };
  });

  // Persist explorer state in localStorage (debounced 250ms).
  $effect(() => {
    if (!hydratedStorage) return;
    const state = {
      filter,
      dimFilters,
      stem: stemFilter ?? undefined,
      sort,
      query,
      viewMode,
      chosenOption: ws.chosenOption,
      chosenFlatName: ws.chosenFlatName,
      customPrint: ws.customPrint,
      queuedMap,
    };
    scheduleStorageWrite(state);
  });

  // Mirror non-empty browser selections to disk (debounced 400ms) so work is never lost.
  $effect(() => {
    const h = hydratedStorage;
    const co = ws.chosenOption;
    const cf = ws.chosenFlatName;
    const cp = ws.customPrint;
    const qm = queuedMap;
    if (!h) return undefined;
    if (typeof navigator !== 'undefined' && navigator.webdriver) return undefined;
    const total =
      Object.keys(co).length +
      Object.keys(cf).length +
      Object.keys(cp).length +
      Object.keys(qm).length;
    if (total === 0) return undefined;
    const payload = {
      filter: untrack(() => filter),
      sort: untrack(() => sort),
      query: untrack(() => query),
      viewMode: untrack(() => viewMode),
      chosenOption: co,
      chosenFlatName: cf,
      customPrint: cp,
      queuedMap: qm,
    };
    const timer = setTimeout(() => {
      void saveRoleExplorerBrowserState(payload).catch(() => {});
    }, 400);
    return () => clearTimeout(timer);
  });

  function liveScorePoint(r: RoleItem): BaselineScorePoint {
    return computeLiveScorePoint(r, ws.activeOption(r));
  }

  function activeTier(r: RoleItem): string {
    return ws.liveDeckHealth?.activeTiersByCardId[r.id] ?? r.tier;
  }

  function isQueued(r: RoleItem): boolean {
    if (Object.hasOwn(queuedMap, r.id)) return Boolean(queuedMap[r.id]);
    if (ws.isCardEdited(r)) return false;
    return isRoleFlagged(r.iterateVotesOutOf4, countActiveCriticVoters(r.raw10));
  }

  function refreshBaselineSortSnapshot(): void {
    const snap = buildRoleBaselineSnapshot(
      untrack(() => ws.roles),
      {
        liveScorePoint: (r) => untrack(() => liveScorePoint(r)),
        isQueued: (r) => untrack(() => isQueued(r)),
        isCardEdited: (r) => untrack(() => ws.isCardEdited(r)),
        activeTier: (r) => untrack(() => activeTier(r)),
        activeDimensionTags: (r, dim) => untrack(() => ws.activeDimensionTags(r, dim)),
        cardIdsByStem: untrack(() => ws.liveDeckHealth?.cardIdsByStem ?? {}),
      },
    );
    baselineSortSnapshot = snap.sortSnapshot;
    queuedSnapshot = snap.queuedIds;
    dimensionSnapshot = snap.dimensionsById;
    stemIdsSnapshot = snap.stemIdsByStem;
    editedSnapshot = snap.editedIds;
    topClassicSnapshot = snap.topClassicIds;
  }

  $effect(() => {
    if (!hydratedStorage || ws.roles.length === 0) return;
    if (untrack(() => baselineSortSnapshot) === null) {
      untrack(() => refreshBaselineSortSnapshot());
    }
  });

  function resetPagination(): void {
    visibleCardCount = ROLE_CARD_PAGE_SIZE;
  }

  function handleQueryInput(next: string): void {
    query = next;
    resetPagination();
    syncUrlFromState();
  }

  function handleFilterChange(next: FilterKey): void {
    refreshBaselineSortSnapshot();
    filter = next;
    resetPagination();
    syncUrlFromState();
  }

  function handleDimensionFilterChange(dim: RoleDimensionKey, val: string): void {
    refreshBaselineSortSnapshot();
    const next = { ...dimFilters };
    if (!val || val === 'all') {
      delete next[dim];
    } else {
      next[dim] = dim === 'ontology' ? (normalizeOntologySlug(val) ?? val) : val;
    }
    dimFilters = next;
    resetPagination();
    syncUrlFromState();
  }

  function clearStemFilter(): void {
    refreshBaselineSortSnapshot();
    stemFilter = null;
    resetPagination();
    syncUrlFromState();
  }

  function resetAllFilters(): void {
    refreshBaselineSortSnapshot();
    filter = 'all';
    dimFilters = {};
    stemFilter = null;
    query = '';
    resetPagination();
    syncUrlFromState();
  }

  function handleSortChange(next: SortKey): void {
    refreshBaselineSortSnapshot();
    sort = next;
    resetPagination();
    syncUrlFromState();
  }

  function handleViewModeChange(next: 'grid' | 'table'): void {
    viewMode = next;
    syncUrlFromState();
  }

  function openCardInGrid(cardId: string): void {
    refreshBaselineSortSnapshot();
    filter = 'all';
    dimFilters = {};
    stemFilter = null;
    query = cardId;
    viewMode = 'grid';
    resetPagination();
    syncUrlFromState();
  }

  function updateCustomText(roleId: string, val: string): void {
    ws.setCustomPrintValue(roleId, val);
    options.onClearEvalError(roleId);
  }

  function toggleQueue(role: RoleItem): void {
    queuedMap = { ...queuedMap, [role.id]: !isQueued(role) };
  }

  const isSortStale = $derived(isRoleSortStale(ws.roles, baselineSortSnapshot, liveScorePoint));
  const baselineRankMap = $derived(computeBaselineRankMap(ws.roles, baselineSortSnapshot));
  const bottom15Ids = $derived(computeBottom15Ids(ws.roles, baselineSortSnapshot));
  const baselineSummary = $derived(
    computeBaselineSummary(
      ws.roles,
      (r) => ws.activeOption(r),
      (r) => ws.isCardEdited(r),
    ),
  );
  const counts = $derived<Record<FilterKey, number>>(
    computeRoleFilterCounts(ws.roles, bottom15Ids, isQueued, (r) => ws.isCardEdited(r), activeTier),
  );
  const liveDeckScore = $derived.by(() => {
    const health = ws.liveDeckHealth;
    if (!health || ws.roles.length === 0) return null;
    return {
      totalObjective100: health.objective.totalObjective100,
      modifiedCount: health.modifiedCount,
    };
  });
  const dimensionDropdownOptions = $derived(
    buildRoleDimensionDropdownOptions(ws.liveDistributions.counts, ws.activePriors),
  );
  const hasActiveFilters = $derived(
    filter !== 'all' ||
      Object.keys(dimFilters).length > 0 ||
      stemFilter !== null ||
      query.trim().length > 0,
  );
  const filtered = $derived(
    selectFilteredAndSortedRoles({
      roles: ws.roles,
      query,
      filter,
      dimFilters,
      stemFilter,
      sort,
      bottom15Ids,
      baselineSortSnapshot,
      queuedSnapshot,
      dimensionSnapshot,
      editedSnapshot,
      topClassicSnapshot,
      stemIdsSnapshot,
      getLiveStemCardIds: (stem) => untrack(() => ws.liveDeckHealth?.cardIdsByStem[stem] ?? []),
      isQueued: (r) => untrack(() => isQueued(r)),
      isCardEdited: (r) => untrack(() => ws.isCardEdited(r)),
      activeTier: (r) => untrack(() => activeTier(r)),
      activeDimensionTags: (r, dim) => untrack(() => ws.activeDimensionTags(r, dim)),
      activeText: (r) => untrack(() => ws.activeText(r)),
    }),
  );
  const allVisibleQueued = $derived(filtered.length > 0 && filtered.every((r) => isQueued(r)));

  function toggleQueueVisible(): void {
    if (filtered.length === 0) return;
    const nextQueued = !allVisibleQueued;
    const next = { ...queuedMap };
    for (const r of filtered) next[r.id] = nextQueued;
    queuedMap = next;
  }

  function clearQueue(): void {
    if (ws.roles.length === 0) return;
    const next: Record<string, boolean> = {};
    for (const r of ws.roles) next[r.id] = false;
    queuedMap = next;
    if (filter === 'queued') {
      queuedSnapshot = new Set();
    }
  }

  const filteredIds = $derived(filtered.map((r) => r.id));
  const visibleCardIds = $derived(filteredIds.slice(0, visibleCardCount));

  $effect(() => {
    const el = loadMoreSentinel;
    const total = filteredIds.length;
    const shown = visibleCardCount;
    if (!el || shown >= total || typeof IntersectionObserver === 'undefined') return undefined;
    const io = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          visibleCardCount = Math.min(total, visibleCardCount + ROLE_CARD_PAGE_SIZE);
        }
      },
      { rootMargin: '600px' },
    );
    io.observe(el);
    return () => io.disconnect();
  });

  const exportPayload = $derived.by(() => {
    if (!options.getExportOpen()) return '';
    return buildRoleExportPayload({
      roles: ws.roles,
      queuedMap,
      queuedCount: counts.queued,
      getActiveText: (r) => ws.activeText(r),
      getActiveOption: (r) => ws.activeOption(r),
      isQueued,
    });
  });

  function queuedRolesSortedWeakest(): readonly RoleItem[] {
    return sortQueuedRolesWeakest(ws.roles, isQueued, liveScorePoint);
  }

  return {
    get filter() {
      return filter;
    },
    get dimFilters() {
      return dimFilters;
    },
    get stemFilter() {
      return stemFilter;
    },
    get sortKey() {
      return sort;
    },
    get query() {
      return query;
    },
    get viewMode() {
      return viewMode;
    },
    get visibleCardCount() {
      return visibleCardCount;
    },
    get isSortStale() {
      return isSortStale;
    },
    get baselineRankMap() {
      return baselineRankMap;
    },
    get baselineSummary() {
      return baselineSummary;
    },
    get counts() {
      return counts;
    },
    get liveDeckScore() {
      return liveDeckScore;
    },
    get dimensionDropdownOptions() {
      return dimensionDropdownOptions;
    },
    get hasActiveFilters() {
      return hasActiveFilters;
    },
    get filtered() {
      return filtered;
    },
    get filteredIds() {
      return filteredIds;
    },
    get visibleCardIds() {
      return visibleCardIds;
    },
    get allVisibleQueued() {
      return allVisibleQueued;
    },
    get exportPayload() {
      return exportPayload;
    },
    setVisibleCardCount(next: number) {
      visibleCardCount = next;
    },
    setLoadMoreSentinel(el: HTMLDivElement | null) {
      loadMoreSentinel = el;
    },
    activeTier,
    isQueued,
    refreshBaselineSortSnapshot,
    handleQueryInput,
    handleFilterChange,
    handleDimensionFilterChange,
    clearStemFilter,
    resetAllFilters,
    handleSortChange,
    handleViewModeChange,
    openCardInGrid,
    updateCustomText,
    toggleQueue,
    toggleQueueVisible,
    clearQueue,
    queuedRolesSortedWeakest,
  };
}
