import * as v from 'valibot';
import {
  compareRolesBySortKey,
  FilterKeySchema,
  type BaselineScorePoint,
  type DimensionFilters,
  type FilterKey,
  type RoleItem,
  type RoleStorageSchema,
  type SortKey,
  type WritersRoomOption,
} from '~/lib/client/roleStudioState';
import {
  computeLiveDeckHealthObjective,
  computeLiveRepeatedStems,
  matchesRoleSearch,
  normalizeOntologySlug,
  ROLE_DIMENSIONS,
  type LiveDimensionDistributions,
  type LiveRepeatedStemsResult,
  type RoleDimensionKey,
} from '~/lib/domain/roleHealth';
import type { CategoryCredibleBand } from '~/lib/components/DeckHealthView';

export const EMPTY_REPEATED_STEMS: LiveRepeatedStemsResult = {
  duplicateStems: [],
  cardIdsByStem: new Map(),
};

export interface RoleBaselineSnapshot {
  readonly sortSnapshot: Record<string, BaselineScorePoint>;
  readonly queuedIds: ReadonlySet<string>;
  readonly dimensionsById: Record<string, Partial<Record<RoleDimensionKey, readonly string[]>>>;
  readonly stemIdsByStem: ReadonlyMap<string, ReadonlySet<string>>;
  readonly editedIds: ReadonlySet<string>;
  readonly topClassicIds: ReadonlySet<string>;
}

export function extractDimFiltersFromRecord(
  params: Partial<Record<RoleDimensionKey, string | undefined>>,
): DimensionFilters {
  const out: DimensionFilters = {};
  for (const dim of ROLE_DIMENSIONS) {
    const val = params[dim]?.trim();
    if (val) {
      out[dim] = dim === 'ontology' ? (normalizeOntologySlug(val) ?? val) : val;
    }
  }
  return out;
}

export function computeLiveScorePoint(
  role: RoleItem,
  opt: WritersRoomOption | null | undefined,
): BaselineScorePoint {
  return {
    comp: opt?.composite100 ?? role.deckComposite100,
    grok: opt?.raw10?.grok ?? role.raw10.grok,
    fable: opt?.raw10?.fable ?? role.raw10.fable,
    punch: opt?.meanPunch10 ?? role.meanPunch10,
  };
}

export function resolveSnapshotPoint(
  role: RoleItem,
  snapshot: Readonly<Record<string, BaselineScorePoint>> | null,
): BaselineScorePoint {
  const hit = snapshot?.[role.id];
  if (hit) return hit;
  return {
    comp: role.deckComposite100,
    grok: role.raw10.grok,
    fable: role.raw10.fable,
    punch: role.meanPunch10,
  };
}

export function buildRoleBaselineSnapshot(
  allRoles: readonly RoleItem[],
  getters: {
    readonly liveScorePoint: (r: RoleItem) => BaselineScorePoint;
    readonly isQueued: (r: RoleItem) => boolean;
    readonly isCardEdited: (r: RoleItem) => boolean;
    readonly activeTier: (r: RoleItem) => string;
    readonly activeDimensionTags: (r: RoleItem, dim: RoleDimensionKey) => readonly string[];
    readonly activeText: (r: RoleItem) => string;
  },
): RoleBaselineSnapshot {
  const sortSnapshot: Record<string, BaselineScorePoint> = {};
  const queuedIds = new Set<string>();
  const dimensionsById: Record<string, Partial<Record<RoleDimensionKey, readonly string[]>>> = {};
  const editedIds = new Set<string>();
  const topClassicIds = new Set<string>();
  const stemInputs: { id: string; activeText: string }[] = [];

  for (const r of allRoles) {
    sortSnapshot[r.id] = getters.liveScorePoint(r);
    if (getters.isQueued(r)) queuedIds.add(r.id);
    if (getters.isCardEdited(r)) editedIds.add(r.id);
    if (getters.activeTier(r) === 'top_classic') topClassicIds.add(r.id);
    const dims: Partial<Record<RoleDimensionKey, readonly string[]>> = {};
    for (const dim of ROLE_DIMENSIONS) {
      const tags = getters.activeDimensionTags(r, dim);
      if (tags.length > 0) dims[dim] = tags;
    }
    dimensionsById[r.id] = dims;
    stemInputs.push({ id: r.id, activeText: getters.activeText(r) });
  }

  const stemRes = computeLiveRepeatedStems(stemInputs);
  const stemIdsByStem = new Map<string, ReadonlySet<string>>();
  for (const [stem, ids] of stemRes.cardIdsByStem.entries()) {
    stemIdsByStem.set(stem, new Set(ids));
  }

  return {
    sortSnapshot,
    queuedIds,
    dimensionsById,
    stemIdsByStem,
    editedIds,
    topClassicIds,
  };
}

export function isRoleSortStale(
  roles: readonly RoleItem[],
  snapshot: Readonly<Record<string, BaselineScorePoint>> | null,
  getLiveScorePoint: (r: RoleItem) => BaselineScorePoint,
): boolean {
  if (!snapshot) return false;
  for (const r of roles) {
    const s = snapshot[r.id];
    if (!s) continue;
    if (Math.abs(getLiveScorePoint(r).comp - s.comp) > 0.05) return true;
  }
  return false;
}

export function computeBaselineRankMap(
  roles: readonly RoleItem[],
  snapshot: Readonly<Record<string, BaselineScorePoint>> | null,
): Map<string, number> {
  const list = [...roles];
  list.sort((a, b) => {
    const diff = resolveSnapshotPoint(b, snapshot).comp - resolveSnapshotPoint(a, snapshot).comp;
    if (Math.abs(diff) > 1e-6) return diff;
    return a.deckRank - b.deckRank || a.id.localeCompare(b.id);
  });
  const map = new Map<string, number>();
  list.forEach((r, idx) => map.set(r.id, idx + 1));
  return map;
}

export function computeBottom15Ids(
  roles: readonly RoleItem[],
  snapshot: Readonly<Record<string, BaselineScorePoint>> | null,
): Set<string> {
  const list = [...roles];
  list.sort((a, b) => {
    const diff = resolveSnapshotPoint(a, snapshot).comp - resolveSnapshotPoint(b, snapshot).comp;
    if (Math.abs(diff) > 1e-6) return diff;
    return b.deckRank - a.deckRank || a.id.localeCompare(b.id);
  });
  return new Set(list.slice(0, 15).map((r) => r.id));
}

export function computeBaselineSummary(
  roles: readonly RoleItem[],
  getActiveOption: (r: RoleItem) => WritersRoomOption | null | undefined,
  isCardEdited: (r: RoleItem) => boolean,
): { upgradedCount: number; meanComp: number } {
  if (roles.length === 0) return { upgradedCount: 0, meanComp: 0 };
  let upgradedCount = 0;
  let sum = 0;
  for (const r of roles) {
    const opt = getActiveOption(r);
    if (isCardEdited(r)) upgradedCount += 1;
    sum += opt?.composite100 ?? r.deckComposite100;
  }
  return { upgradedCount, meanComp: sum / roles.length };
}

export function computeRoleFilterCounts(
  roles: readonly RoleItem[],
  bottom15Ids: ReadonlySet<string>,
  isQueued: (r: RoleItem) => boolean,
  isCardEdited: (r: RoleItem) => boolean,
  activeTier: (r: RoleItem) => string,
): Record<FilterKey, number> {
  let queuedCount = 0;
  let editedCount = 0;
  let topClassicCount = 0;
  for (const r of roles) {
    if (isQueued(r)) queuedCount += 1;
    if (isCardEdited(r)) editedCount += 1;
    if (activeTier(r) === 'top_classic') topClassicCount += 1;
  }
  return {
    all: roles.length,
    bottom15: bottom15Ids.size,
    queued: queuedCount,
    edited: editedCount,
    unedited: roles.length - editedCount,
    top_classic: topClassicCount,
  };
}

export function computeLiveDeckScoreSummary(args: {
  readonly rolesCount: number;
  readonly baselineSummary: { readonly upgradedCount: number; readonly meanComp: number };
  readonly distributions: LiveDimensionDistributions;
  readonly priors: Readonly<Record<string, Record<string, number>>>;
  readonly priorBands: Readonly<Record<string, Record<string, CategoryCredibleBand>>> | undefined;
  readonly stems: LiveRepeatedStemsResult;
}): { totalObjective100: number; modifiedCount: number } | null {
  if (args.rolesCount === 0) return null;
  const objective = computeLiveDeckHealthObjective({
    meanQuality100: args.baselineSummary.meanComp,
    distributions: args.distributions,
    priors: args.priors,
    priorBands: args.priorBands,
    repeatedStems: args.stems.duplicateStems,
  });
  return {
    totalObjective100: objective.totalObjective100,
    modifiedCount: args.baselineSummary.upgradedCount,
  };
}

export function selectFilteredAndSortedRoles(args: {
  readonly roles: readonly RoleItem[];
  readonly query: string;
  readonly filter: FilterKey;
  readonly dimFilters: DimensionFilters;
  readonly stemFilter: string | null;
  readonly sort: SortKey;
  readonly bottom15Ids: ReadonlySet<string>;
  readonly baselineSortSnapshot: Readonly<Record<string, BaselineScorePoint>> | null;
  readonly queuedSnapshot: ReadonlySet<string> | null;
  readonly dimensionSnapshot: Readonly<
    Record<string, Partial<Record<RoleDimensionKey, readonly string[]>>>
  > | null;
  readonly editedSnapshot: ReadonlySet<string> | null;
  readonly topClassicSnapshot: ReadonlySet<string> | null;
  readonly stemIdsSnapshot: ReadonlyMap<string, ReadonlySet<string>> | null;
  readonly getLiveStemCardIds: (stem: string) => readonly string[];
  readonly isQueued: (r: RoleItem) => boolean;
  readonly isCardEdited: (r: RoleItem) => boolean;
  readonly activeTier: (r: RoleItem) => string;
  readonly activeDimensionTags: (r: RoleItem, dim: RoleDimensionKey) => readonly string[];
  readonly activeText: (r: RoleItem) => string;
}): RoleItem[] {
  const q = args.query.trim().toLowerCase();
  const f = args.filter;
  const dfs = args.dimFilters;
  const sf = args.stemFilter;
  const stemIds = sf
    ? (args.stemIdsSnapshot?.get(sf) ?? new Set(args.getLiveStemCardIds(sf)))
    : null;

  const list = args.roles.filter((r) => {
    if (f === 'queued' && !(args.queuedSnapshot ? args.queuedSnapshot.has(r.id) : args.isQueued(r)))
      return false;
    if (f === 'bottom15' && !args.bottom15Ids.has(r.id)) return false;
    if (
      f === 'edited' &&
      !(args.editedSnapshot ? args.editedSnapshot.has(r.id) : args.isCardEdited(r))
    ) {
      return false;
    }
    if (
      f === 'unedited' &&
      (args.editedSnapshot ? args.editedSnapshot.has(r.id) : args.isCardEdited(r))
    ) {
      return false;
    }
    if (
      f === 'top_classic' &&
      !(args.topClassicSnapshot
        ? args.topClassicSnapshot.has(r.id)
        : args.activeTier(r) === 'top_classic')
    ) {
      return false;
    }
    for (const dim of ROLE_DIMENSIONS) {
      const wanted = dfs[dim];
      if (!wanted) continue;
      const tags = args.dimensionSnapshot
        ? args.dimensionSnapshot[r.id]?.[dim]
        : args.activeDimensionTags(r, dim);
      if (!tags || !tags.includes(wanted)) return false;
    }
    if (stemIds && !stemIds.has(r.id)) return false;
    if (q && !matchesRoleSearch(r, args.activeText(r), q)) return false;
    return true;
  });

  const sorted = [...list];
  sorted.sort((a, b) =>
    compareRolesBySortKey(
      a,
      b,
      resolveSnapshotPoint(a, args.baselineSortSnapshot),
      resolveSnapshotPoint(b, args.baselineSortSnapshot),
      args.sort,
    ),
  );
  return sorted;
}

export function sortQueuedRolesWeakest(
  roles: readonly RoleItem[],
  isQueued: (r: RoleItem) => boolean,
  getLiveScorePoint: (r: RoleItem) => BaselineScorePoint,
): readonly RoleItem[] {
  return roles
    .filter((r) => isQueued(r))
    .toSorted((a, b) => getLiveScorePoint(a).comp - getLiveScorePoint(b).comp);
}

export interface RoleExplorerUrlParams {
  readonly filter?: FilterKey;
  readonly ontology?: string;
  readonly worldLayer?: string;
  readonly register?: string;
  readonly comedicDevice?: string;
  readonly humanDomain?: string;
  readonly stem?: string;
  readonly sort?: SortKey;
  readonly view?: 'grid' | 'table';
  readonly focus?: string;
}

export interface HydratedRoleExplorerPatch {
  readonly filter?: FilterKey;
  readonly dimFilters?: DimensionFilters;
  readonly stemFilter?: string | null;
  readonly sort?: SortKey;
  readonly query?: string;
  readonly viewMode?: 'grid' | 'table';
  readonly queuedMap?: Record<string, boolean>;
}

export function resolveHydratedRoleExplorerPatch(
  parsed: v.InferOutput<typeof RoleStorageSchema> | null,
  searchParams: RoleExplorerUrlParams,
): HydratedRoleExplorerPatch {
  let filter: FilterKey | undefined;
  let dimFilters: DimensionFilters | undefined;
  let stemFilter: string | null | undefined;
  let sort: SortKey | undefined;
  let query: string | undefined;
  let queuedMap: Record<string, boolean> | undefined;

  if (parsed) {
    if (parsed.filter) {
      const validFilter = v.safeParse(FilterKeySchema, parsed.filter);
      filter = validFilter.success ? validFilter.output : 'all';
    }
    if (parsed.dimFilters) {
      dimFilters = extractDimFiltersFromRecord(parsed.dimFilters);
    }
    if (parsed.stem) stemFilter = parsed.stem;
    if (parsed.sort) sort = parsed.sort;
    if (typeof parsed.query === 'string') query = parsed.query;
    if (parsed.queuedMap) queuedMap = parsed.queuedMap;
  }

  const urlDims = extractDimFiltersFromRecord(searchParams);
  const hasFocusParam = Boolean(searchParams.focus && searchParams.focus.length > 0);
  const hasDimParam = Object.keys(urlDims).length > 0;
  const hasStemParam = Boolean(searchParams.stem && searchParams.stem.length > 0);

  if (hasDimParam) {
    dimFilters = urlDims;
    stemFilter = null;
    if (!searchParams.filter) filter = 'all';
  } else if (hasStemParam) {
    stemFilter = searchParams.stem!.trim();
    dimFilters = {};
    if (!searchParams.filter) filter = 'all';
  }

  if (searchParams.filter) {
    filter = searchParams.filter;
    if (!hasDimParam) dimFilters = {};
    if (!hasStemParam) stemFilter = null;
  } else if (hasFocusParam) {
    filter = 'all';
    dimFilters = {};
    stemFilter = null;
  }
  if (searchParams.sort) sort = searchParams.sort;
  const resolvedView =
    searchParams.view ?? (hasFocusParam || hasDimParam || hasStemParam ? 'grid' : parsed?.viewMode);
  const viewMode = resolvedView === 'grid' || resolvedView === 'table' ? resolvedView : undefined;
  if (hasFocusParam) {
    query = searchParams.focus!;
  }

  return { filter, dimFilters, stemFilter, sort, query, viewMode, queuedMap };
}

export function buildRoleExplorerUrlPatch(
  state: {
    readonly filter: FilterKey;
    readonly dimFilters: DimensionFilters;
    readonly stem: string | undefined;
    readonly sort: SortKey;
    readonly viewMode: 'grid' | 'table';
    readonly query: string;
  },
  cur: RoleExplorerUrlParams,
): RoleExplorerUrlParams | null {
  const next: RoleExplorerUrlParams = {
    filter: state.filter === 'all' ? undefined : state.filter,
    ontology: state.dimFilters.ontology,
    worldLayer: state.dimFilters.worldLayer,
    register: state.dimFilters.register,
    comedicDevice: state.dimFilters.comedicDevice,
    humanDomain: state.dimFilters.humanDomain,
    stem: state.stem,
    sort: state.sort === 'weakest' ? undefined : state.sort,
    view: state.viewMode === 'grid' ? undefined : state.viewMode,
    focus: state.query.trim() || undefined,
  };
  if (
    cur.filter === next.filter &&
    cur.ontology === next.ontology &&
    cur.worldLayer === next.worldLayer &&
    cur.register === next.register &&
    cur.comedicDevice === next.comedicDevice &&
    cur.humanDomain === next.humanDomain &&
    cur.stem === next.stem &&
    cur.sort === next.sort &&
    cur.view === next.view &&
    cur.focus === next.focus
  ) {
    return null;
  }
  return next;
}
