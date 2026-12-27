import { useSearchParams } from '@solidjs/router';
import {
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  onSettled,
  untrack,
  type Accessor,
} from 'solid-js';
import * as v from 'valibot';
import { saveRoleExplorerBrowserState } from '~/lib/client/api';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import {
  buildRoleDimensionDropdownOptions,
  buildRoleExportPayload,
  ROLE_EXPLORER_STORAGE_KEY,
  RoleStorageSchema,
  type BaselineScorePoint,
  type DimensionFilters,
  type FilterKey,
  type RoleItem,
  type SortKey,
  type useRoleStudioWorkingSet,
} from '~/lib/client/roleStudioState';
import {
  computeLiveRepeatedStems,
  deriveLiveRoleTier,
  normalizeOntologySlug,
  type LiveRepeatedStemsResult,
  type RoleDimensionKey,
} from '~/lib/domain/roleHealth';
import { paths } from '~/router';
import {
  buildRoleBaselineSnapshot,
  buildRoleExplorerUrlPatch,
  computeBaselineRankMap,
  computeBaselineSummary,
  computeBottom15Ids,
  computeLiveDeckScoreSummary,
  computeLiveScorePoint,
  computeRoleFilterCounts,
  EMPTY_REPEATED_STEMS,
  extractDimFiltersFromRecord,
  isRoleSortStale,
  resolveHydratedRoleExplorerPatch,
  selectFilteredAndSortedRoles,
  sortQueuedRolesWeakest,
} from './roleExplorerSelectors';

export const ROLE_CARD_PAGE_SIZE = 24;

export interface UseRoleExplorerStateOptions {
  readonly ws: ReturnType<typeof useRoleStudioWorkingSet>;
  readonly exportOpen: Accessor<boolean>;
  readonly onHydrated: () => void;
  readonly onClearEvalError: (roleId: string) => void;
}

export function useRoleExplorerState(options: UseRoleExplorerStateOptions) {
  const { ws } = options;
  const [searchParams, setSearchParams] = useSearchParams(paths.roles.cards);

  const readDimParams = (): DimensionFilters => extractDimFiltersFromRecord(searchParams);

  const [filter, setFilter] = createSignal<FilterKey>(untrack(() => searchParams.filter ?? 'all'));
  const [dimFilters, setDimFilters] = createSignal<DimensionFilters>(untrack(readDimParams));
  const [stemFilter, setStemFilter] = createSignal<string | null>(
    untrack(() => searchParams.stem?.trim() || null),
  );
  const [sort, setSort] = createSignal<SortKey>(untrack(() => searchParams.sort ?? 'weakest'));
  const [query, setQuery] = createSignal(untrack(() => searchParams.focus ?? ''));
  const [viewMode, setViewMode] = createSignal<'grid' | 'table'>(
    untrack(() => searchParams.view ?? 'grid'),
  );
  const [queuedMap, setQueuedMap] = createSignal<Record<string, boolean>>({});
  const [hydratedStorage, setHydratedStorage] = createSignal(false);
  const [visibleCardCount, setVisibleCardCount] = createSignal(ROLE_CARD_PAGE_SIZE);
  const [loadMoreSentinel, setLoadMoreSentinel] = createSignal<HTMLDivElement | undefined>();
  const [baselineSortSnapshot, setBaselineSortSnapshot] = createSignal<Record<
    string,
    BaselineScorePoint
  > | null>(null);
  const [queuedSnapshot, setQueuedSnapshot] = createSignal<ReadonlySet<string> | null>(null);
  const [dimensionSnapshot, setDimensionSnapshot] = createSignal<Record<
    string,
    Partial<Record<RoleDimensionKey, readonly string[]>>
  > | null>(null);
  const [stemIdsSnapshot, setStemIdsSnapshot] = createSignal<ReadonlyMap<
    string,
    ReadonlySet<string>
  > | null>(null);
  const [editedSnapshot, setEditedSnapshot] = createSignal<ReadonlySet<string> | null>(null);
  const [topClassicSnapshot, setTopClassicSnapshot] = createSignal<ReadonlySet<string> | null>(
    null,
  );
  const [debouncedStems, setDebouncedStems] =
    createSignal<LiveRepeatedStemsResult>(EMPTY_REPEATED_STEMS);

  let pendingStorageState: Record<string, unknown> | null = null;
  let storageTimer: ReturnType<typeof setTimeout> | null = null;

  const flushPendingStorage = () => {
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

  const scheduleStorageWrite = (nextState: Record<string, unknown>) => {
    pendingStorageState = nextState;
    if (storageTimer !== null) clearTimeout(storageTimer);
    storageTimer = setTimeout(flushPendingStorage, 250);
  };

  onCleanup(flushPendingStorage);

  onSettled(() => {
    const parsed = readStorage(ROLE_EXPLORER_STORAGE_KEY, v.nullable(RoleStorageSchema), null);
    if (parsed) ws.applyStoredSelections(parsed);

    const hydrated = resolveHydratedRoleExplorerPatch(parsed, searchParams);
    if (hydrated.filter !== undefined) setFilter(hydrated.filter);
    if (hydrated.dimFilters !== undefined) setDimFilters(hydrated.dimFilters);
    if (hydrated.stemFilter !== undefined) setStemFilter(hydrated.stemFilter);
    if (hydrated.sort !== undefined) setSort(hydrated.sort);
    if (hydrated.query !== undefined) setQuery(hydrated.query);
    if (hydrated.viewMode !== undefined) setViewMode(hydrated.viewMode);
    if (hydrated.queuedMap !== undefined) setQueuedMap(hydrated.queuedMap);

    setHydratedStorage(true);
    options.onHydrated();

    window.addEventListener('pagehide', flushPendingStorage);
    window.addEventListener('beforeunload', flushPendingStorage);
    return () => {
      window.removeEventListener('pagehide', flushPendingStorage);
      window.removeEventListener('beforeunload', flushPendingStorage);
      flushPendingStorage();
    };
  });

  createEffect(
    () => ({
      h: hydratedStorage(),
      filter: filter(),
      dimFilters: dimFilters(),
      stem: stemFilter() ?? undefined,
      sort: sort(),
      query: query(),
      viewMode: viewMode(),
      chosenOption: ws.chosenOption(),
      chosenFlatName: ws.chosenFlatName(),
      customPrint: ws.customPrint(),
      queuedMap: queuedMap(),
    }),
    ({ h, ...state }) => {
      if (!h) return;
      scheduleStorageWrite(state);
      const urlPatch = buildRoleExplorerUrlPatch(
        state,
        untrack(() => ({
          filter: searchParams.filter,
          ontology: searchParams.ontology,
          worldLayer: searchParams.worldLayer,
          register: searchParams.register,
          comedicDevice: searchParams.comedicDevice,
          humanDomain: searchParams.humanDomain,
          stem: searchParams.stem,
          sort: searchParams.sort,
          view: searchParams.view,
          focus: searchParams.focus,
        })),
      );
      if (urlPatch) {
        setSearchParams(urlPatch, { replace: true, scroll: false });
      }
    },
  );

  // Mirror non-empty browser selections to disk (debounced 400ms) so work is never lost.
  createEffect(
    () => ({
      h: hydratedStorage(),
      chosenOption: ws.chosenOption(),
      chosenFlatName: ws.chosenFlatName(),
      customPrint: ws.customPrint(),
      queuedMap: queuedMap(),
    }),
    ({ h, chosenOption: co, chosenFlatName: cf, customPrint: cp, queuedMap: qm }) => {
      if (!h) return undefined;
      if (typeof navigator !== 'undefined' && navigator.webdriver) return undefined;
      const total =
        Object.keys(co).length +
        Object.keys(cf).length +
        Object.keys(cp).length +
        Object.keys(qm).length;
      if (total === 0) return undefined;
      const payload = {
        filter: untrack(() => filter()),
        sort: untrack(() => sort()),
        query: untrack(() => query()),
        viewMode: untrack(() => viewMode()),
        chosenOption: co,
        chosenFlatName: cf,
        customPrint: cp,
        queuedMap: qm,
      };
      const timer = setTimeout(() => {
        void saveRoleExplorerBrowserState(payload).catch(() => {});
      }, 400);
      return () => clearTimeout(timer);
    },
  );

  function liveScorePoint(r: RoleItem): BaselineScorePoint {
    return computeLiveScorePoint(r, ws.activeOption(r));
  }

  function activeTier(r: RoleItem): string {
    return ws.isCardEdited(r) ? deriveLiveRoleTier(liveScorePoint(r).comp) : r.tier;
  }

  function isQueued(r: RoleItem): boolean {
    const qm = queuedMap();
    if (Object.hasOwn(qm, r.id)) return Boolean(qm[r.id]);
    if (ws.isCardEdited(r)) return false;
    return r.iterateVotesOutOf4 >= 2;
  }

  function refreshBaselineSortSnapshot() {
    const snap = buildRoleBaselineSnapshot(
      untrack(() => ws.roles()),
      {
        liveScorePoint: (r) => untrack(() => liveScorePoint(r)),
        isQueued: (r) => untrack(() => isQueued(r)),
        isCardEdited: (r) => untrack(() => ws.isCardEdited(r)),
        activeTier: (r) => untrack(() => activeTier(r)),
        activeDimensionTags: (r, dim) => untrack(() => ws.activeDimensionTags(r, dim)),
        activeText: (r) => untrack(() => ws.activeText(r)),
      },
    );
    setBaselineSortSnapshot(snap.sortSnapshot);
    setQueuedSnapshot(snap.queuedIds);
    setDimensionSnapshot(snap.dimensionsById);
    setStemIdsSnapshot(snap.stemIdsByStem);
    setEditedSnapshot(snap.editedIds);
    setTopClassicSnapshot(snap.topClassicIds);
  }

  createEffect(
    () => ({ h: hydratedStorage(), hasRoles: ws.roles().length > 0 }),
    ({ h, hasRoles }) => {
      if (!h || !hasRoles) return;
      if (untrack(() => baselineSortSnapshot()) === null) {
        refreshBaselineSortSnapshot();
      }
    },
  );

  function handleFilterChange(next: FilterKey) {
    refreshBaselineSortSnapshot();
    setFilter(next);
  }

  function handleDimensionFilterChange(dim: RoleDimensionKey, val: string) {
    refreshBaselineSortSnapshot();
    setDimFilters((prev) => {
      const next = { ...prev };
      if (!val || val === 'all') {
        delete next[dim];
      } else {
        next[dim] = dim === 'ontology' ? (normalizeOntologySlug(val) ?? val) : val;
      }
      return next;
    });
  }

  function clearStemFilter() {
    refreshBaselineSortSnapshot();
    setStemFilter(null);
  }

  function resetAllFilters() {
    refreshBaselineSortSnapshot();
    setFilter('all');
    setDimFilters({});
    setStemFilter(null);
    setQuery('');
  }

  function handleSortChange(next: SortKey) {
    refreshBaselineSortSnapshot();
    setSort(next);
  }

  function openCardInGrid(cardId: string) {
    refreshBaselineSortSnapshot();
    setFilter('all');
    setDimFilters({});
    setStemFilter(null);
    setQuery(cardId);
    setViewMode('grid');
  }

  function updateCustomText(roleId: string, val: string) {
    ws.setCustomPrint((prev) => ({ ...prev, [roleId]: val }));
    options.onClearEvalError(roleId);
  }

  function toggleQueue(role: RoleItem) {
    setQueuedMap((prev) => ({ ...prev, [role.id]: !isQueued(role) }));
  }

  const isSortStale = createMemo(() =>
    isRoleSortStale(ws.roles(), baselineSortSnapshot(), liveScorePoint),
  );

  const baselineRankMap = createMemo(() =>
    computeBaselineRankMap(ws.roles(), baselineSortSnapshot()),
  );

  const bottom15Ids = createMemo(() => computeBottom15Ids(ws.roles(), baselineSortSnapshot()));

  const baselineSummary = createMemo(() =>
    computeBaselineSummary(
      ws.roles(),
      (r) => ws.activeOption(r),
      (r) => ws.isCardEdited(r),
    ),
  );

  const liveStemInputs = createMemo(() =>
    ws.roles().map((r) => ({ id: r.id, activeText: ws.activeText(r) })),
  );

  let hasComputedInitialStems = false;
  createEffect(
    () => liveStemInputs(),
    (inputs) => {
      if (inputs.length === 0) {
        setDebouncedStems(EMPTY_REPEATED_STEMS);
        return undefined;
      }
      if (!hasComputedInitialStems) {
        hasComputedInitialStems = true;
        setDebouncedStems(computeLiveRepeatedStems(inputs));
        return undefined;
      }
      const timer = setTimeout(() => {
        setDebouncedStems(computeLiveRepeatedStems(inputs));
      }, 200);
      return () => clearTimeout(timer);
    },
  );

  const liveRepeatedStems = createMemo(() =>
    stemFilter() === null ? EMPTY_REPEATED_STEMS : debouncedStems(),
  );

  const counts = createMemo<Record<FilterKey, number>>(() =>
    computeRoleFilterCounts(
      ws.roles(),
      bottom15Ids(),
      isQueued,
      (r) => ws.isCardEdited(r),
      activeTier,
    ),
  );

  const liveDeckScore = createMemo(() =>
    computeLiveDeckScoreSummary({
      rolesCount: ws.roles().length,
      baselineSummary: baselineSummary(),
      distributions: ws.liveDistributions(),
      priors: ws.activePriors(),
      priorBands: ws.activePriorBands(),
      stems: debouncedStems(),
    }),
  );

  const dimensionDropdownOptions = createMemo(() =>
    buildRoleDimensionDropdownOptions(ws.liveDistributions().counts, ws.activePriors()),
  );

  const hasActiveFilters = createMemo(
    () =>
      filter() !== 'all' ||
      Object.keys(dimFilters()).length > 0 ||
      stemFilter() !== null ||
      query().trim().length > 0,
  );

  const filtered = createMemo(() =>
    selectFilteredAndSortedRoles({
      roles: ws.roles(),
      query: query(),
      filter: filter(),
      dimFilters: dimFilters(),
      stemFilter: stemFilter(),
      sort: sort(),
      bottom15Ids: bottom15Ids(),
      baselineSortSnapshot: baselineSortSnapshot(),
      queuedSnapshot: queuedSnapshot(),
      dimensionSnapshot: dimensionSnapshot(),
      editedSnapshot: editedSnapshot(),
      topClassicSnapshot: topClassicSnapshot(),
      stemIdsSnapshot: stemIdsSnapshot(),
      getLiveStemCardIds: (stem) =>
        untrack(() => liveRepeatedStems().cardIdsByStem.get(stem) ?? []),
      isQueued: (r) => untrack(() => isQueued(r)),
      isCardEdited: (r) => untrack(() => ws.isCardEdited(r)),
      activeTier: (r) => untrack(() => activeTier(r)),
      activeDimensionTags: (r, dim) => untrack(() => ws.activeDimensionTags(r, dim)),
      activeText: (r) => untrack(() => ws.activeText(r)),
    }),
  );

  const allVisibleQueued = createMemo(() => {
    const visible = filtered();
    return visible.length > 0 && visible.every((r) => isQueued(r));
  });

  function toggleQueueVisible() {
    const visible = filtered();
    if (visible.length === 0) return;
    const nextQueued = !allVisibleQueued();
    setQueuedMap((prev) => {
      const next = { ...prev };
      for (const r of visible) next[r.id] = nextQueued;
      return next;
    });
  }

  function clearQueue() {
    const all = ws.roles();
    if (all.length === 0) return;
    setQueuedMap(() => {
      const next: Record<string, boolean> = {};
      for (const r of all) next[r.id] = false;
      return next;
    });
  }

  const filteredIds = createMemo(() => filtered().map((r) => r.id));

  createEffect(
    () => ({ f: filter(), df: dimFilters(), sf: stemFilter(), s: sort(), q: query() }),
    () => {
      setVisibleCardCount(ROLE_CARD_PAGE_SIZE);
    },
  );

  const visibleCardIds = createMemo(() => filteredIds().slice(0, visibleCardCount()));

  createEffect(
    () => ({ el: loadMoreSentinel(), total: filteredIds().length, shown: visibleCardCount() }),
    ({ el, total, shown }) => {
      if (!el || shown >= total || typeof IntersectionObserver === 'undefined') return undefined;
      const io = new IntersectionObserver(
        (entries) => {
          if (entries.some((e) => e.isIntersecting)) {
            setVisibleCardCount((c) => Math.min(total, c + ROLE_CARD_PAGE_SIZE));
          }
        },
        { rootMargin: '600px' },
      );
      io.observe(el);
      return () => io.disconnect();
    },
  );

  const exportPayload = createMemo(() => {
    if (!options.exportOpen()) return '';
    return buildRoleExportPayload({
      roles: ws.roles(),
      queuedMap: queuedMap(),
      queuedCount: counts().queued,
      getActiveText: (r) => ws.activeText(r),
      getActiveOption: (r) => ws.activeOption(r),
      isQueued,
    });
  });

  function queuedRolesSortedWeakest(): readonly RoleItem[] {
    return sortQueuedRolesWeakest(ws.roles(), isQueued, liveScorePoint);
  }

  return {
    filter,
    dimFilters,
    stemFilter,
    sortKey: sort,
    query,
    setQuery,
    viewMode,
    setViewMode,
    visibleCardCount,
    setVisibleCardCount,
    setLoadMoreSentinel,
    isSortStale,
    baselineRankMap,
    baselineSummary,
    counts,
    liveDeckScore,
    dimensionDropdownOptions,
    hasActiveFilters,
    filtered,
    filteredIds,
    visibleCardIds,
    allVisibleQueued,
    exportPayload,
    activeTier,
    isQueued,
    refreshBaselineSortSnapshot,
    handleFilterChange,
    handleDimensionFilterChange,
    clearStemFilter,
    resetAllFilters,
    handleSortChange,
    openCardInGrid,
    updateCustomText,
    toggleQueue,
    toggleQueueVisible,
    clearQueue,
    queuedRolesSortedWeakest,
  };
}
