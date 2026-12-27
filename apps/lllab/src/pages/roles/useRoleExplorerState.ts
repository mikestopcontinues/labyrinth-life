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
  compareRolesBySortKey,
  FilterKeySchema,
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
  computeLiveDeckHealthObjective,
  computeLiveRepeatedStems,
  deriveLiveRoleTier,
  matchesRoleSearch,
  normalizeOntologySlug,
  ROLE_DIMENSIONS,
  type LiveRepeatedStemsResult,
  type RoleDimensionKey,
} from '~/lib/domain/roleHealth';
import { paths } from '~/router';

export const ROLE_CARD_PAGE_SIZE = 24;

const EMPTY_REPEATED_STEMS: LiveRepeatedStemsResult = {
  duplicateStems: [],
  cardIdsByStem: new Map(),
};

export interface UseRoleExplorerStateOptions {
  readonly ws: ReturnType<typeof useRoleStudioWorkingSet>;
  readonly exportOpen: Accessor<boolean>;
  readonly onHydrated: () => void;
  readonly onClearEvalError: (roleId: string) => void;
}

export function useRoleExplorerState(options: UseRoleExplorerStateOptions) {
  const { ws } = options;
  const [searchParams, setSearchParams] = useSearchParams(paths.roles.cards);

  const readDimParams = (): DimensionFilters => {
    const out: DimensionFilters = {};
    for (const dim of ROLE_DIMENSIONS) {
      const val = searchParams[dim]?.trim();
      if (val) {
        out[dim] = dim === 'ontology' ? (normalizeOntologySlug(val) ?? val) : val;
      }
    }
    return out;
  };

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
    if (parsed) {
      if (parsed.filter) {
        const validFilter = v.safeParse(FilterKeySchema, parsed.filter);
        setFilter(validFilter.success ? validFilter.output : 'all');
      }
      if (parsed.dimFilters) {
        const cleaned: DimensionFilters = {};
        for (const dim of ROLE_DIMENSIONS) {
          const val = parsed.dimFilters[dim];
          if (val) cleaned[dim] = dim === 'ontology' ? (normalizeOntologySlug(val) ?? val) : val;
        }
        setDimFilters(cleaned);
      }
      if (parsed.stem) setStemFilter(parsed.stem);
      if (parsed.sort) setSort(parsed.sort);
      if (typeof parsed.query === 'string') setQuery(parsed.query);
      if (parsed.queuedMap) setQueuedMap(parsed.queuedMap);
      ws.applyStoredSelections(parsed);
    }

    const urlDims = readDimParams();
    const hasFocusParam = Boolean(searchParams.focus && searchParams.focus.length > 0);
    const hasDimParam = Object.keys(urlDims).length > 0;
    const hasStemParam = Boolean(searchParams.stem && searchParams.stem.length > 0);

    if (hasDimParam) {
      setDimFilters(urlDims);
      setStemFilter(null);
      if (!searchParams.filter) setFilter('all');
    } else if (hasStemParam) {
      setStemFilter(searchParams.stem!.trim());
      setDimFilters({});
      if (!searchParams.filter) setFilter('all');
    }

    if (searchParams.filter) {
      setFilter(searchParams.filter);
      if (!hasDimParam) setDimFilters({});
      if (!hasStemParam) setStemFilter(null);
    } else if (hasFocusParam) {
      setFilter('all');
      setDimFilters({});
      setStemFilter(null);
    }
    if (searchParams.sort) setSort(searchParams.sort);
    const resolvedView =
      searchParams.view ??
      (hasFocusParam || hasDimParam || hasStemParam ? 'grid' : parsed?.viewMode);
    if (resolvedView === 'grid' || resolvedView === 'table') {
      setViewMode(resolvedView);
    }
    if (hasFocusParam) {
      setQuery(searchParams.focus!);
    }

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
      const nextFilter = state.filter === 'all' ? undefined : state.filter;
      const df = state.dimFilters;
      const nextStem = state.stem;
      const nextSort = state.sort === 'weakest' ? undefined : state.sort;
      const nextView = state.viewMode === 'grid' ? undefined : state.viewMode;
      const nextFocus = state.query.trim() || undefined;
      const cur = untrack(() => ({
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
      }));
      if (
        cur.filter !== nextFilter ||
        cur.ontology !== df.ontology ||
        cur.worldLayer !== df.worldLayer ||
        cur.register !== df.register ||
        cur.comedicDevice !== df.comedicDevice ||
        cur.humanDomain !== df.humanDomain ||
        cur.stem !== nextStem ||
        cur.sort !== nextSort ||
        cur.view !== nextView ||
        cur.focus !== nextFocus
      ) {
        setSearchParams(
          {
            filter: nextFilter,
            ontology: df.ontology,
            worldLayer: df.worldLayer,
            register: df.register,
            comedicDevice: df.comedicDevice,
            humanDomain: df.humanDomain,
            stem: nextStem,
            sort: nextSort,
            view: nextView,
            focus: nextFocus,
          },
          { replace: true, scroll: false },
        );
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
    const opt = ws.activeOption(r);
    return {
      comp: opt?.composite100 ?? r.deckComposite100,
      grok: opt?.raw10?.grok ?? r.raw10.grok,
      fable: opt?.raw10?.fable ?? r.raw10.fable,
      punch: opt?.meanPunch10 ?? r.meanPunch10,
    };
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
    const allRoles = untrack(() => ws.roles());
    const snap: Record<string, BaselineScorePoint> = {};
    const qSet = new Set<string>();
    const dimSnap: Record<string, Partial<Record<RoleDimensionKey, readonly string[]>>> = {};
    const edSet = new Set<string>();
    const tcSet = new Set<string>();
    const stemInputs: { id: string; activeText: string }[] = [];

    for (const r of allRoles) {
      snap[r.id] = untrack(() => liveScorePoint(r));
      if (untrack(() => isQueued(r))) qSet.add(r.id);
      if (untrack(() => ws.isCardEdited(r))) edSet.add(r.id);
      if (untrack(() => activeTier(r)) === 'top_classic') tcSet.add(r.id);
      const dims: Partial<Record<RoleDimensionKey, readonly string[]>> = {};
      for (const dim of ROLE_DIMENSIONS) {
        const tags = untrack(() => ws.activeDimensionTags(r, dim));
        if (tags.length > 0) dims[dim] = tags;
      }
      dimSnap[r.id] = dims;
      stemInputs.push({ id: r.id, activeText: untrack(() => ws.activeText(r)) });
    }

    const stemRes = computeLiveRepeatedStems(stemInputs);
    const stemMap = new Map<string, ReadonlySet<string>>();
    for (const [stem, ids] of stemRes.cardIdsByStem.entries()) {
      stemMap.set(stem, new Set(ids));
    }

    setBaselineSortSnapshot(snap);
    setQueuedSnapshot(qSet);
    setDimensionSnapshot(dimSnap);
    setStemIdsSnapshot(stemMap);
    setEditedSnapshot(edSet);
    setTopClassicSnapshot(tcSet);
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

  function snapshotPoint(r: RoleItem): BaselineScorePoint {
    const hit = baselineSortSnapshot()?.[r.id];
    if (hit) return hit;
    return {
      comp: r.deckComposite100,
      grok: r.raw10.grok,
      fable: r.raw10.fable,
      punch: r.meanPunch10,
    };
  }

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

  const isSortStale = createMemo(() => {
    const snap = baselineSortSnapshot();
    if (!snap) return false;
    for (const r of ws.roles()) {
      const s = snap[r.id];
      if (!s) continue;
      if (Math.abs(liveScorePoint(r).comp - s.comp) > 0.05) return true;
    }
    return false;
  });

  const baselineRankMap = createMemo(() => {
    const list = [...ws.roles()];
    list.sort((a, b) => {
      const diff = snapshotPoint(b).comp - snapshotPoint(a).comp;
      if (Math.abs(diff) > 1e-6) return diff;
      return a.deckRank - b.deckRank || a.id.localeCompare(b.id);
    });
    const map = new Map<string, number>();
    list.forEach((r, idx) => map.set(r.id, idx + 1));
    return map;
  });

  const bottom15Ids = createMemo(() => {
    const list = [...ws.roles()];
    list.sort((a, b) => {
      const diff = snapshotPoint(a).comp - snapshotPoint(b).comp;
      if (Math.abs(diff) > 1e-6) return diff;
      return b.deckRank - a.deckRank || a.id.localeCompare(b.id);
    });
    return new Set(list.slice(0, 15).map((r) => r.id));
  });

  const baselineSummary = createMemo(() => {
    const list = ws.roles();
    if (list.length === 0) return { upgradedCount: 0, meanComp: 0 };
    let upgradedCount = 0;
    let sum = 0;
    for (const r of list) {
      const opt = ws.activeOption(r);
      if (ws.isCardEdited(r)) upgradedCount += 1;
      sum += opt?.composite100 ?? r.deckComposite100;
    }
    return { upgradedCount, meanComp: sum / list.length };
  });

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

  const counts = createMemo<Record<FilterKey, number>>(() => {
    const list = ws.roles();
    const b15 = bottom15Ids();
    let queuedCount = 0;
    let editedCount = 0;
    let topClassicCount = 0;
    for (const r of list) {
      if (isQueued(r)) queuedCount += 1;
      if (ws.isCardEdited(r)) editedCount += 1;
      if (activeTier(r) === 'top_classic') topClassicCount += 1;
    }
    return {
      all: list.length,
      bottom15: b15.size,
      queued: queuedCount,
      edited: editedCount,
      unedited: list.length - editedCount,
      top_classic: topClassicCount,
    };
  });

  const liveDeckScore = createMemo(() => {
    const list = ws.roles();
    if (list.length === 0) return null;
    const stems = debouncedStems();
    const objective = computeLiveDeckHealthObjective({
      meanQuality100: baselineSummary().meanComp,
      distributions: ws.liveDistributions(),
      priors: ws.activePriors(),
      priorBands: ws.activePriorBands(),
      repeatedStems: stems.duplicateStems,
    });
    return {
      totalObjective100: objective.totalObjective100,
      modifiedCount: baselineSummary().upgradedCount,
    };
  });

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

  const filtered = createMemo(() => {
    const q = query().trim().toLowerCase();
    const f = filter();
    const dfs = dimFilters();
    const sf = stemFilter();
    const s = sort();
    const b15 = bottom15Ids();
    const qSnap = queuedSnapshot();
    const dimSnap = dimensionSnapshot();
    const edSnap = editedSnapshot();
    const tcSnap = topClassicSnapshot();
    const stemSnap = stemIdsSnapshot();
    const stemIds = sf
      ? (stemSnap?.get(sf) ??
        new Set(untrack(() => liveRepeatedStems().cardIdsByStem.get(sf) ?? [])))
      : null;

    const list = ws.roles().filter((r) => {
      if (f === 'queued' && !(qSnap ? qSnap.has(r.id) : untrack(() => isQueued(r)))) return false;
      if (f === 'bottom15' && !b15.has(r.id)) return false;
      if (f === 'edited' && !(edSnap ? edSnap.has(r.id) : untrack(() => ws.isCardEdited(r)))) {
        return false;
      }
      if (f === 'unedited' && (edSnap ? edSnap.has(r.id) : untrack(() => ws.isCardEdited(r)))) {
        return false;
      }
      if (
        f === 'top_classic' &&
        !(tcSnap ? tcSnap.has(r.id) : untrack(() => activeTier(r)) === 'top_classic')
      ) {
        return false;
      }
      for (const dim of ROLE_DIMENSIONS) {
        const wanted = dfs[dim];
        if (!wanted) continue;
        const tags = dimSnap ? dimSnap[r.id]?.[dim] : untrack(() => ws.activeDimensionTags(r, dim));
        if (!tags || !tags.includes(wanted)) return false;
      }
      if (stemIds && !stemIds.has(r.id)) return false;
      if (
        q &&
        !matchesRoleSearch(
          r,
          untrack(() => ws.activeText(r)),
          q,
        )
      )
        return false;
      return true;
    });

    const sorted = [...list];
    sorted.sort((a, b) => compareRolesBySortKey(a, b, snapshotPoint(a), snapshotPoint(b), s));
    return sorted;
  });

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
    return ws
      .roles()
      .filter((r) => isQueued(r))
      .toSorted((a, b) => liveScorePoint(a).comp - liveScorePoint(b).comp);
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
