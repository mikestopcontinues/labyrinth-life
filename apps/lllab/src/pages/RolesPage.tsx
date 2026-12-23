import * as Dialog from '@kobalte/core/dialog';
import { revalidate, useSearchParams } from '@solidjs/router';
import {
  ArrowUpDown,
  BookOpen,
  Check,
  Copy,
  Download,
  LoaderCircle,
  Search,
  Sparkles,
  Star,
  X,
} from '@lucide/solid';
import {
  createDeferred,
  createEffect,
  createMemo,
  createSignal,
  For,
  Match,
  onSettled,
  Show,
  Switch,
  untrack,
} from 'solid-js';
import * as v from 'valibot';
import { cx } from '~/lib/client/cx';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getRoleStudioQuery } from '~/lib/client/queries';
import {
  DeckHealthView,
  type CategoryCredibleBand,
  type DeckHealthAudit,
  type DeckHealthBottomRow,
  type DeckHealthBreakdown,
  type DeckHealthNonHumanRow,
} from '~/lib/components/DeckHealthView';
import { CARD_N_CORRIDOR_COLOR, CardSvg } from '@labyrinth-life/ui';
import { MetricGuideSheet } from '~/lib/components/MetricGuideSheet';
import { RoleCalibrationStudies } from '~/lib/components/RoleCalibrationStudies';
import {
  isActiveJobStatus,
  type EvaluateCustomRoleJob,
  type RoleJob,
  type RoleJobsSnapshot,
} from '~/lib/domain/jobs';
import { parseRecordArray, parseRecordObject } from '~/lib/domain/narrow';
import {
  computeLiveDeckHealthObjective,
  computeLiveDimensionDistributions,
  computeLiveRepeatedStems,
  deriveLiveRoleTier,
  DIMENSION_META,
  humanCategory,
  isNonHumanOntologySlug,
  matchesRoleSearch,
  normalizeOntologySlug,
  ROLE_DIMENSIONS,
  selectVisibleRoleOptions,
  type LiveRepeatedStemsResult,
  type RoleDimensionKey,
} from '~/lib/domain/roleHealth';
import { POWER_HUES } from '~/lib/domain/ruleset';
import {
  cancelRoleJob,
  enqueueEvaluateCustomRole,
  enqueueGenerateRoleIdeas,
  listRoleJobs,
  saveRoleExplorerBrowserState,
} from '~/lib/server/rpc';
import { paths } from '~/router';
import styles from './RolesPage.module.css';

interface ModelScores {
  grok: number;
  fable: number;
  astra: number;
  carbon: number;
  decision2: number;
}

interface RoleItem {
  deckRank: number;
  id: string;
  blindCode: string;
  powers: [string, string];
  flatName: string;
  printName: string;
  tier: string;
  minClearanceMm: number;
  wasInInitial18Clinic: boolean;
  iterateVotesOutOf4: number;
  iterateVoters: string[];
  deckComposite100: number;
  meanRaw10: number;
  meanPunch10: number;
  meanAppeal10: number;
  raw10: ModelScores;
  punch10: ModelScores;
  appeal10: ModelScores;
  notes: {
    grok?: string;
    fable?: string;
    astra?: string;
    carbon?: string;
  };
  ontology?: string;
  worldLayer?: string;
  register?: string;
  humanDomain?: string;
  comedicDevice?: string;
  inhabitableAgency10?: number;
  cahShock10?: number;
}

interface WritersRoomOption {
  optionNumber: number;
  isOriginal: boolean;
  isCoordinateAscentOptimal?: boolean;
  mechanism?: string;
  authorModel?: string;
  flatName: string;
  printName: string;
  minClearanceMm?: number;
  ontology?: string;
  worldLayer?: string;
  register?: string;
  humanDomain?: string;
  comedicDevice?: string;
  inhabitableAgency10?: number;
  cahShock10?: number;
  tournamentWinRate?: number;
  composite100?: number;
  deltaVsOriginal100?: number;
  marginalDeckGainPts?: number;
  meanPunch10?: number;
  meanAppeal10?: number;
  raw10?: Partial<ModelScores>;
  notes?: {
    grok?: string;
    fable?: string;
    astra?: string;
    carbon?: string;
  };
  punchNote?: string;
  isPriorSuggestion?: boolean;
  isUserCustom?: boolean;
  priorSource?: string;
  priorSourceLabel?: string;
  legacyComposite100?: number;
  scoreShiftVsLegacyPts?: number;
}

interface WritersRoomCard {
  id: string;
  deckRank: number;
  recommendedOptionNumber?: number;
  bestNewComposite100?: number;
  bestDeltaVsOriginal100?: number;
  options: WritersRoomOption[];
  priorOptions?: WritersRoomOption[];
}

interface SetGradientStudy {
  priors?: Record<string, Record<string, number>>;
  priorBands?: Record<string, Record<string, CategoryCredibleBand>>;
  initialBreakdown?: DeckHealthBreakdown;
  optimizedBreakdown?: DeckHealthBreakdown;
}

type FilterKey = 'all' | 'bottom15' | 'queued' | 'edited' | 'unedited' | 'top_classic';

type DimensionFilters = Partial<Record<RoleDimensionKey, string>>;

type SortKey = 'weakest' | 'strongest' | 'grok_low' | 'fable_low' | 'punch_low' | 'id';

interface BaselineScorePoint {
  comp: number;
  grok: number;
  fable: number;
  punch: number;
}

const TIER_LABEL: Record<string, string> = {
  top_classic: 'Top classic',
  solid_keeper: 'Solid keeper',
  borderline_polish: 'Borderline',
  consensus_iterate: 'Needs rewrite',
};

const ONTOLOGY_BADGE: Record<string, { label: string; tone: 'select' | 'caution' | 'neutral' }> = {
  mythic_creature_or_oddity: { label: 'Oddity', tone: 'select' },
  human_vocational_aspirational: { label: 'Jobs & ambitions', tone: 'neutral' },
  human_relational_persona: { label: 'Relationships & social', tone: 'neutral' },
};

const isNonHumanOntology = isNonHumanOntologySlug;

const STORAGE_KEY = 'lllab-role-explorer-state-v1';
const APPLIED_JOBS_KEY = 'lllab-applied-role-jobs-v1';
const AppliedJobsSchema = v.array(v.string());
const ROLE_CARD_PAGE_SIZE = 24;
const EMPTY_REPEATED_STEMS: LiveRepeatedStemsResult = {
  duplicateStems: [],
  cardIdsByStem: new Map(),
};

const FilterKeySchema = v.picklist([
  'all',
  'bottom15',
  'queued',
  'edited',
  'unedited',
  'top_classic',
]);

const SortKeySchema = v.picklist([
  'weakest',
  'strongest',
  'grok_low',
  'fable_low',
  'punch_low',
  'id',
]);

const RoleStorageSchema = v.object({
  filter: v.optional(v.string()),
  dimFilters: v.optional(
    v.object({
      ontology: v.optional(v.string()),
      worldLayer: v.optional(v.string()),
      register: v.optional(v.string()),
      comedicDevice: v.optional(v.string()),
      humanDomain: v.optional(v.string()),
    }),
  ),
  stem: v.optional(v.string()),
  sort: v.optional(SortKeySchema),
  query: v.optional(v.string()),
  viewMode: v.optional(v.picklist(['grid', 'table', 'gradient'])),
  chosenOption: v.optional(v.record(v.string(), v.number())),
  chosenFlatName: v.optional(v.record(v.string(), v.string())),
  customPrint: v.optional(v.record(v.string(), v.string())),
  queuedMap: v.optional(v.record(v.string(), v.boolean())),
});

const SUBSET_OPTIONS: readonly { key: FilterKey; label: string }[] = [
  { key: 'all', label: 'Subset: All roles' },
  { key: 'bottom15', label: 'Weakest 15' },
  { key: 'queued', label: 'Queued' },
  { key: 'edited', label: 'Edited' },
  { key: 'unedited', label: 'Unedited' },
  { key: 'top_classic', label: 'Top Classics' },
];

function formatSlug(slug?: string): string {
  if (!slug) return '';
  return slug
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .replaceAll('_', ' ')
    .toLowerCase();
}

const normalizeFlatName = (value: string): string => value.trim().toLowerCase();

export default function RolesPage() {
  const data = createDeferred(() => getRoleStudioQuery());
  const [searchParams, setSearchParams] = useSearchParams(paths.audience.roles);

  const roles = createMemo(() => parseRecordArray<RoleItem>(data().audit?.ranked120));
  const roleById = createMemo(() => new Map(roles().map((r) => [r.id, r])));
  const writersRoomMap = createMemo(() => {
    const cards = parseRecordArray<WritersRoomCard>(data().writersRoom?.cards);
    return new Map(cards.map((c) => [c.id, c]));
  });
  const priorClinicMap = createMemo(() => {
    const cards = parseRecordArray<WritersRoomCard>(data().writersRoom?.priorClinicCards);
    return new Map(cards.map((c) => [c.id, c]));
  });
  const setGradient = createMemo(() =>
    parseRecordObject<SetGradientStudy>(data().setGradient ?? data().writersRoom?.setOptimization),
  );
  const workingBaselineAudit = createMemo(() =>
    parseRecordObject<DeckHealthAudit>(data().workingBaselineAudit),
  );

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
  const [viewMode, setViewMode] = createSignal<'grid' | 'table' | 'gradient'>(
    untrack(() => searchParams.view ?? 'grid'),
  );
  const [lastListView, setLastListView] = createSignal<'grid' | 'table'>(
    untrack(() => (searchParams.view === 'table' ? 'table' : 'grid')),
  );
  const [guideOpen, setGuideOpen] = createSignal(false);
  const [exportOpen, setExportOpen] = createSignal(false);
  const [copied, setCopied] = createSignal(false);
  const [jobsSnapshot, setJobsSnapshot] = createSignal<RoleJobsSnapshot | null>(null);
  const [genActionBusy, setGenActionBusy] = createSignal(false);
  const [genError, setGenError] = createSignal<string | null>(null);
  const [genNotice, setGenNotice] = createSignal<string | null>(null);

  const [chosenOption, setChosenOption] = createSignal<Record<string, number>>({});
  const [chosenFlatName, setChosenFlatName] = createSignal<Record<string, string>>({});
  const [customPrint, setCustomPrint] = createSignal<Record<string, string>>({});
  const [queuedMap, setQueuedMap] = createSignal<Record<string, boolean>>({});
  const [submittingEvalByCard, setSubmittingEvalByCard] = createSignal<Record<string, boolean>>({});
  const [evalErrorByCard, setEvalErrorByCard] = createSignal<Record<string, string>>({});
  const [hydratedStorage, setHydratedStorage] = createSignal(false);
  const [appliedJobIds, setAppliedJobIds] = createSignal<readonly string[]>([]);
  const [visibleCardCount, setVisibleCardCount] = createSignal(ROLE_CARD_PAGE_SIZE);
  const [loadMoreSentinel, setLoadMoreSentinel] = createSignal<HTMLDivElement | undefined>();
  const [baselineSortSnapshot, setBaselineSortSnapshot] = createSignal<Record<
    string,
    BaselineScorePoint
  > | null>(null);
  const [queuedSnapshot, setQueuedSnapshot] = createSignal<ReadonlySet<string> | null>(null);
  const [dimensionSnapshot, setDimensionSnapshot] = createSignal<Record<
    string,
    Partial<Record<RoleDimensionKey, string>>
  > | null>(null);
  const [stemIdsSnapshot, setStemIdsSnapshot] = createSignal<ReadonlyMap<
    string,
    ReadonlySet<string>
  > | null>(null);
  const [editedSnapshot, setEditedSnapshot] = createSignal<ReadonlySet<string> | null>(null);
  const [topClassicSnapshot, setTopClassicSnapshot] = createSignal<ReadonlySet<string> | null>(
    null,
  );

  onSettled(() => {
    const parsed = readStorage(STORAGE_KEY, v.nullable(RoleStorageSchema), null);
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
      if (parsed.chosenOption) setChosenOption(parsed.chosenOption);
      if (parsed.chosenFlatName) setChosenFlatName(parsed.chosenFlatName);
      if (parsed.customPrint) setCustomPrint(parsed.customPrint);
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
      // Explicit ?focus=... link from another page should never be hidden by a stale localStorage filter.
      setFilter('all');
      setDimFilters({});
      setStemFilter(null);
    }
    if (searchParams.sort) setSort(searchParams.sort);
    const resolvedView =
      searchParams.view ??
      (hasFocusParam || hasDimParam || hasStemParam
        ? 'grid'
        : parsed?.viewMode === 'gradient' && searchParams.filter
          ? 'grid'
          : parsed?.viewMode);
    if (resolvedView) {
      setViewMode(resolvedView);
      if (resolvedView === 'grid' || resolvedView === 'table') {
        setLastListView(resolvedView);
      }
    }
    if (hasFocusParam) {
      setQuery(searchParams.focus!);
    }
    const savedApplied = readStorage(APPLIED_JOBS_KEY, AppliedJobsSchema, []);
    if (savedApplied.length > 0) setAppliedJobIds(savedApplied);

    setHydratedStorage(true);

    void refreshJobs(true);
  });

  function markJobApplied(jobId: string) {
    setAppliedJobIds((prev) => {
      if (prev.includes(jobId)) return prev;
      const next = [...prev, jobId].slice(-120);
      writeStorage(APPLIED_JOBS_KEY, next);
      return next;
    });
  }

  async function processJobsSnapshot(snap: RoleJobsSnapshot, isInitialLoad: boolean) {
    setJobsSnapshot(snap);
    const appliedSet = new Set(untrack(appliedJobIds));
    const newlySucceededEvals: EvaluateCustomRoleJob[] = [];
    let newlySucceededGen: RoleJob | null = null;
    let newlyFailedGen: RoleJob | null = null;
    const newlyFailedEvals: EvaluateCustomRoleJob[] = [];

    for (const job of snap.jobs) {
      if (appliedSet.has(job.id)) continue;
      if (job.status === 'succeeded') {
        if (job.kind === 'evaluate_custom_role' && job.result) {
          newlySucceededEvals.push(job);
        } else if (job.kind === 'generate_role_ideas') {
          newlySucceededGen = job;
        }
      } else if (job.status === 'failed') {
        if (job.kind === 'evaluate_custom_role') {
          newlyFailedEvals.push(job);
        } else if (job.kind === 'generate_role_ideas') {
          newlyFailedGen = job;
        }
      }
    }

    if (!isInitialLoad && (newlySucceededEvals.length > 0 || newlySucceededGen)) {
      revalidate(getRoleStudioQuery.key);
      await getRoleStudioQuery();
    }

    for (const job of newlySucceededEvals) {
      markJobApplied(job.id);
      if (!job.result) continue;
      const cardId = job.payload.cardId;
      const savedOpt = job.result.savedOption;
      // Auto-select the newly evaluated option if user hasn't typed a different draft in the meantime.
      const currentDraft = untrack(() => customPrint()[cardId]);
      const draftMatchesJob =
        currentDraft === undefined ||
        currentDraft.trim().toLowerCase() === job.payload.customText.trim().toLowerCase();
      if (draftMatchesJob) {
        setChosenOption((prev) => ({ ...prev, [cardId]: savedOpt.optionNumber }));
        setChosenFlatName((prev) => ({
          ...prev,
          [cardId]: normalizeFlatName(savedOpt.flatName),
        }));
        setCustomPrint((prev) => {
          if (!Object.hasOwn(prev, cardId)) return prev;
          const next = { ...prev };
          delete next[cardId];
          return next;
        });
      }
      setEvalErrorByCard((prev) => {
        if (!Object.hasOwn(prev, cardId)) return prev;
        const next = { ...prev };
        delete next[cardId];
        return next;
      });
    }

    if (newlySucceededGen && newlySucceededGen.kind === 'generate_role_ideas') {
      markJobApplied(newlySucceededGen.id);
      if (!isInitialLoad) {
        const added = newlySucceededGen.result?.ideasAddedTotal ?? 0;
        const updated =
          newlySucceededGen.result?.cardsUpdated ?? newlySucceededGen.payload.cardIds.length;
        setGenNotice(
          `Added ${added} new idea${added === 1 ? '' : 's'} across ${updated} queued card${updated === 1 ? '' : 's'}.`,
        );
        setGenError(null);
      }
    }

    for (const job of newlyFailedEvals) {
      markJobApplied(job.id);
      if (!isInitialLoad && job.error) {
        setEvalErrorByCard((prev) => ({ ...prev, [job.payload.cardId]: job.error! }));
      }
    }

    if (newlyFailedGen) {
      markJobApplied(newlyFailedGen.id);
      if (!isInitialLoad && newlyFailedGen.error) {
        setGenError(newlyFailedGen.error);
      }
    }
  }

  async function refreshJobs(isInitialLoad = false) {
    try {
      const snap = await listRoleJobs(40);
      await processJobsSnapshot(snap, isInitialLoad);
    } catch {
      // ignore transient poll hiccups
    }
  }

  const activeJobs = createMemo(() =>
    (jobsSnapshot()?.jobs ?? []).filter((j) => isActiveJobStatus(j.status)),
  );
  const activeGenJob = createMemo(
    () => activeJobs().find((j) => j.kind === 'generate_role_ideas') ?? null,
  );
  const activeEvalJobByCard = createMemo(() => {
    const map = new Map<string, EvaluateCustomRoleJob>();
    for (const job of activeJobs()) {
      if (job.kind === 'evaluate_custom_role' && !map.has(job.payload.cardId)) {
        map.set(job.payload.cardId, job);
      }
    }
    return map;
  });

  // Track last non-health list view so jumps from Deck Health return to Cards or Table naturally.
  createEffect(
    () => viewMode(),
    (mode) => {
      if (mode === 'grid' || mode === 'table') setLastListView(mode);
    },
  );

  // Poll durable SQLite job queue every 2s while any job is queued or running, and refresh on tab focus.
  createEffect(
    () => activeJobs().length > 0,
    (hasActive) => {
      if (!hasActive) return undefined;
      let alive = true;
      const timer = setInterval(() => {
        if (!alive || document.hidden) return;
        void refreshJobs(false);
      }, 2000);
      const onVis = () => {
        if (alive && !document.hidden) void refreshJobs(false);
      };
      document.addEventListener('visibilitychange', onVis);
      return () => {
        alive = false;
        clearInterval(timer);
        document.removeEventListener('visibilitychange', onVis);
      };
    },
  );

  createEffect(
    () => ({
      h: hydratedStorage(),
      filter: filter(),
      dimFilters: dimFilters(),
      stem: stemFilter() ?? undefined,
      sort: sort(),
      query: query(),
      viewMode: viewMode(),
      chosenOption: chosenOption(),
      chosenFlatName: chosenFlatName(),
      customPrint: customPrint(),
      queuedMap: queuedMap(),
    }),
    ({ h, ...state }) => {
      if (!h) return;
      writeStorage(STORAGE_KEY, state);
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
      chosenOption: chosenOption(),
      chosenFlatName: chosenFlatName(),
      customPrint: customPrint(),
      queuedMap: queuedMap(),
    }),
    ({ h, chosenOption: co, chosenFlatName: cf, customPrint: cp, queuedMap: qm }) => {
      if (!h) return undefined;
      // Never mirror ephemeral headless/automated browser sessions (e.g. Playwright E2E) over live user selections.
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
    const opt = activeOption(r);
    return {
      comp: opt?.composite100 ?? r.deckComposite100,
      grok: opt?.raw10?.grok ?? r.raw10.grok,
      fable: opt?.raw10?.fable ?? r.raw10.fable,
      punch: opt?.meanPunch10 ?? r.meanPunch10,
    };
  }

  function refreshBaselineSortSnapshot() {
    const allRoles = untrack(() => roles());
    const snap: Record<string, BaselineScorePoint> = {};
    const qSet = new Set<string>();
    const dimSnap: Record<string, Partial<Record<RoleDimensionKey, string>>> = {};
    const edSet = new Set<string>();
    const tcSet = new Set<string>();
    const stemInputs: { id: string; activeText: string }[] = [];

    for (const r of allRoles) {
      snap[r.id] = untrack(() => liveScorePoint(r));
      if (untrack(() => isQueued(r))) qSet.add(r.id);
      if (untrack(() => isCardEdited(r))) edSet.add(r.id);
      if (untrack(() => activeTier(r)) === 'top_classic') tcSet.add(r.id);
      const dims: Partial<Record<RoleDimensionKey, string>> = {};
      for (const dim of ROLE_DIMENSIONS) {
        const val = untrack(() => activeDimensionValue(r, dim));
        if (val !== undefined) dims[dim] = val;
      }
      dimSnap[r.id] = dims;
      stemInputs.push({ id: r.id, activeText: untrack(() => activeText(r)) });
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

  // Initialize snapshot once after localStorage hydration + roles load (never mid-click).
  createEffect(
    () => ({ h: hydratedStorage(), hasRoles: roles().length > 0 }),
    ({ h, hasRoles }) => {
      if (!h || !hasRoles) return;
      if (untrack(() => baselineSortSnapshot()) === null) {
        refreshBaselineSortSnapshot();
      }
    },
  );

  function snapshotPoint(r: RoleItem): BaselineScorePoint {
    const snap = baselineSortSnapshot();
    const hit = snap?.[r.id];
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
    if (viewMode() === 'gradient') setViewMode(lastListView());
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
    if (viewMode() === 'gradient') setViewMode(lastListView());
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

  const isSortStale = createMemo(() => {
    const snap = baselineSortSnapshot();
    if (!snap) return false;
    for (const r of roles()) {
      const s = snap[r.id];
      if (!s) continue;
      const live = liveScorePoint(r);
      if (Math.abs(live.comp - s.comp) > 0.05) return true;
    }
    return false;
  });

  const baselineRankMap = createMemo(() => {
    const list = [...roles()];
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
    const list = [...roles()];
    list.sort((a, b) => {
      const diff = snapshotPoint(a).comp - snapshotPoint(b).comp;
      if (Math.abs(diff) > 1e-6) return diff;
      return b.deckRank - a.deckRank || a.id.localeCompare(b.id);
    });
    return new Set(list.slice(0, 15).map((r) => r.id));
  });

  const baselineSummary = createMemo(() => {
    const list = roles();
    if (list.length === 0) return { upgradedCount: 0, meanComp: 0 };
    let upgradedCount = 0;
    let sum = 0;
    const cp = customPrint();
    for (const r of list) {
      const opt = activeOption(r);
      if ((opt && !opt.isOriginal) || Object.hasOwn(cp, r.id)) {
        upgradedCount += 1;
      }
      sum += opt?.composite100 ?? r.deckComposite100;
    }
    return { upgradedCount, meanComp: sum / list.length };
  });

  function isCardEdited(r: RoleItem): boolean {
    const opt = activeOption(r);
    return (opt !== null && !opt.isOriginal) || Object.hasOwn(customPrint(), r.id);
  }

  function activeTier(r: RoleItem): string {
    return isCardEdited(r) ? deriveLiveRoleTier(liveScorePoint(r).comp) : r.tier;
  }

  function isQueued(r: RoleItem): boolean {
    const qm = queuedMap();
    if (Object.hasOwn(qm, r.id)) return Boolean(qm[r.id]);
    if (isCardEdited(r)) return false;
    return r.iterateVotesOutOf4 >= 2;
  }

  function cardOptionsEntry(roleId: string): WritersRoomCard | undefined {
    return writersRoomMap().get(roleId) ?? priorClinicMap().get(roleId);
  }

  function activeOption(r: RoleItem): WritersRoomOption | null {
    const entry = cardOptionsEntry(r.id);
    if (!entry) return null;
    const allOpts = [...entry.options, ...(entry.priorOptions ?? [])];
    if (allOpts.length === 0) return null;
    const flat = chosenFlatName()[r.id];
    if (flat) {
      const target = normalizeFlatName(flat);
      const byName = allOpts.find((o) => normalizeFlatName(o.flatName) === target);
      if (byName) return byName;
    }
    const optNum = chosenOption()[r.id];
    if (optNum !== undefined) {
      const byNum = allOpts.find((o) => o.optionNumber === optNum);
      if (byNum) return byNum;
    }
    return (
      allOpts.find((o) => o.isOriginal) ??
      allOpts.find((o) => o.optionNumber === 1) ??
      allOpts[0] ??
      null
    );
  }

  function activeText(r: RoleItem): string {
    const cp = customPrint();
    if (Object.hasOwn(cp, r.id) && cp[r.id] !== undefined) {
      return cp[r.id]!;
    }
    const opt = activeOption(r);
    if (opt && !opt.isOriginal) return opt.printName;
    return r.printName;
  }

  function selectOption(role: RoleItem, opt: WritersRoomOption) {
    setChosenOption((prev) => ({ ...prev, [role.id]: opt.optionNumber }));
    setChosenFlatName((prev) => ({ ...prev, [role.id]: normalizeFlatName(opt.flatName) }));
    setCustomPrint((prev) => {
      if (!Object.hasOwn(prev, role.id)) return prev;
      const next = { ...prev };
      delete next[role.id];
      return next;
    });
  }

  function inspectCardFromFrontier(cardId: string) {
    refreshBaselineSortSnapshot();
    setFilter('all');
    setDimFilters({});
    setStemFilter(null);
    setQuery(cardId);
    setViewMode('grid');
  }

  function filterDimensionFromHealth(dim: RoleDimensionKey, bucket: string) {
    refreshBaselineSortSnapshot();
    setFilter('all');
    setQuery('');
    setStemFilter(null);
    const normalized = dim === 'ontology' ? (normalizeOntologySlug(bucket) ?? bucket) : bucket;
    setDimFilters({ [dim]: normalized });
    setViewMode(lastListView());
  }

  function filterStemFromHealth(stem: string) {
    refreshBaselineSortSnapshot();
    setFilter('all');
    setQuery('');
    setDimFilters({});
    setStemFilter(stem);
    setViewMode(lastListView());
  }

  function updateCustomText(roleId: string, val: string) {
    setCustomPrint((prev) => ({ ...prev, [roleId]: val }));
    if (evalErrorByCard()[roleId]) {
      setEvalErrorByCard((prev) => {
        const next = { ...prev };
        delete next[roleId];
        return next;
      });
    }
  }

  async function handleEvaluateCustom(role: RoleItem) {
    const text = activeText(role).trim();
    if (!text || submittingEvalByCard()[role.id] || activeEvalJobByCard().has(role.id)) return;

    setSubmittingEvalByCard((prev) => ({ ...prev, [role.id]: true }));
    setEvalErrorByCard((prev) => {
      if (!Object.hasOwn(prev, role.id)) return prev;
      const next = { ...prev };
      delete next[role.id];
      return next;
    });

    try {
      await enqueueEvaluateCustomRole({ cardId: role.id, customText: text });
      await refreshJobs(false);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setEvalErrorByCard((prev) => ({ ...prev, [role.id]: msg }));
    } finally {
      setSubmittingEvalByCard((prev) => {
        const next = { ...prev };
        delete next[role.id];
        return next;
      });
    }
  }

  function toggleQueue(role: RoleItem) {
    setQueuedMap((prev) => ({ ...prev, [role.id]: !isQueued(role) }));
  }

  function activeDimensionValue(r: RoleItem, dim: RoleDimensionKey): string | undefined {
    const opt = activeOption(r);
    const val = opt?.[dim] ?? r[dim];
    return dim === 'ontology' ? normalizeOntologySlug(val) : val;
  }

  const liveDistributions = createMemo(() =>
    computeLiveDimensionDistributions(
      roles().map((r) => ({
        ontology: activeDimensionValue(r, 'ontology'),
        worldLayer: activeDimensionValue(r, 'worldLayer'),
        register: activeDimensionValue(r, 'register'),
        comedicDevice: activeDimensionValue(r, 'comedicDevice'),
        humanDomain: activeDimensionValue(r, 'humanDomain'),
      })),
    ),
  );

  // Only compute whole-word content stems when Deck Health or a repeated-stem filter is active,
  // avoiding 1,800+ regex passes per keystroke while typing custom role copy in Cards/Table view.
  const liveRepeatedStems = createMemo(() => {
    if (viewMode() !== 'gradient' && stemFilter() === null) {
      return EMPTY_REPEATED_STEMS;
    }
    return computeLiveRepeatedStems(
      roles().map((r) => ({
        id: r.id,
        activeText: activeText(r),
      })),
    );
  });

  const isGenerating = createMemo(() => activeGenJob() !== null);

  async function handleStartGenerateIdeas() {
    if (isGenerating() || genActionBusy()) return;
    const queuedRoles = roles()
      .filter((r) => isQueued(r))
      .toSorted((a, b) => liveScorePoint(a).comp - liveScorePoint(b).comp);
    if (queuedRoles.length === 0) return;

    const activeFlatNamesByCard: Record<string, string> = {};
    for (const r of roles()) {
      activeFlatNamesByCard[r.id] = activeText(r)
        .replace(/-\s*\n\s*/g, '-')
        .replace(/\s+/g, ' ')
        .trim()
        .toLowerCase();
    }

    setGenActionBusy(true);
    setGenError(null);
    setGenNotice(null);
    try {
      await enqueueGenerateRoleIdeas({
        cardIds: queuedRoles.map((r) => r.id),
        ideasPerCard: 6,
        activeFlatNamesByCard,
      });
      await refreshJobs(false);
    } catch (err) {
      setGenError(err instanceof Error ? err.message : String(err));
    } finally {
      setGenActionBusy(false);
    }
  }

  async function handleCancelJob(jobId: string) {
    if (genActionBusy()) return;
    setGenActionBusy(true);
    try {
      await cancelRoleJob(jobId);
      await refreshJobs(false);
    } catch (err) {
      setGenError(err instanceof Error ? err.message : String(err));
    } finally {
      setGenActionBusy(false);
    }
  }

  const counts = createMemo<Record<FilterKey, number>>(() => {
    const list = roles();
    const b15 = bottom15Ids();
    let queuedCount = 0;
    let editedCount = 0;
    let topClassicCount = 0;
    for (const r of list) {
      if (isQueued(r)) queuedCount += 1;
      if (isCardEdited(r)) editedCount += 1;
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

  const activePriors = createMemo(
    () => workingBaselineAudit()?.priors ?? setGradient()?.priors ?? {},
  );
  const activePriorBands = createMemo(
    () => workingBaselineAudit()?.priorBands ?? setGradient()?.priorBands,
  );

  const liveDeckHealth = createMemo(() => {
    const list = roles();
    if (list.length === 0) return null;
    const dists = liveDistributions();
    const stems = computeLiveRepeatedStems(
      list.map((r) => ({ id: r.id, activeText: activeText(r) })),
    );
    const objective = computeLiveDeckHealthObjective({
      meanQuality100: baselineSummary().meanComp,
      distributions: dists,
      priors: activePriors(),
      priorBands: activePriorBands(),
      repeatedStems: stems.duplicateStems,
    });

    const scored = list.map((r) => {
      const opt = activeOption(r);
      const score = opt?.composite100 ?? r.deckComposite100;
      const flat = activeText(r).replaceAll('\n', ' ').trim();
      const ontology = activeDimensionValue(r, 'ontology') ?? 'human_vocational_aspirational';
      const agency10 = opt?.inhabitableAgency10 ?? r.inhabitableAgency10 ?? 7.5;
      return { r, opt, score, flat, ontology, agency10 };
    });

    const asc = scored.toSorted((a, b) => a.score - b.score || b.r.deckRank - a.r.deckRank);
    const weakestRankById = new Map<string, number>();
    asc.forEach((item, idx) => weakestRankById.set(item.r.id, idx + 1));

    const bottom15Rows: DeckHealthBottomRow[] = asc.slice(0, 15).map((item, idx) => {
      const entry = cardOptionsEntry(item.r.id);
      const allOpts = entry ? [...entry.options, ...(entry.priorOptions ?? [])] : [];
      const topIdeas = allOpts
        .filter(
          (o) =>
            !o.isOriginal &&
            o.composite100 !== undefined &&
            normalizeFlatName(o.flatName) !== normalizeFlatName(item.flat),
        )
        .toSorted((a, b) => (b.composite100 ?? 0) - (a.composite100 ?? 0))
        .slice(0, 3)
        .map((o) => ({ flatName: o.flatName, score: o.composite100! }));
      return {
        weakestRank: idx + 1,
        cardId: item.r.id,
        powers: item.r.powers,
        flatName: item.flat,
        ontology: item.ontology,
        setFit100: item.score,
        topIdeas,
      };
    });

    const nonHumanRows: DeckHealthNonHumanRow[] = scored
      .filter((item) => isNonHumanOntology(item.ontology))
      .toSorted((a, b) => b.score - a.score || a.r.id.localeCompare(b.r.id))
      .map((item) => ({
        cardId: item.r.id,
        powers: item.r.powers,
        flatName: item.flat,
        ontology: item.ontology,
        agency10: item.agency10,
        workingSetFit100: item.score,
        workingWeakestRank: weakestRankById.get(item.r.id) ?? 60,
      }));

    const breakdown: DeckHealthBreakdown = {
      ...objective,
      duplicateStems: stems.duplicateStems.map((s) => ({ stem: s.stem, count: s.count })),
      empiricalDistributions: dists.shares,
    };

    return {
      objective: breakdown,
      modifiedCount: baselineSummary().upgradedCount,
      bottom15: bottom15Rows,
      nonHumans: nonHumanRows,
      repeatedStems: stems.duplicateStems,
    };
  });

  const dimensionDropdownOptions = createMemo(() => {
    const distCounts = liveDistributions().counts;
    const priors = activePriors();
    const out: Record<
      RoleDimensionKey,
      readonly { value: string; label: string; count: number }[]
    > = {
      ontology: [],
      worldLayer: [],
      register: [],
      comedicDevice: [],
      humanDomain: [],
    };
    for (const dim of ROLE_DIMENSIONS) {
      const countsMap = distCounts[dim] ?? {};
      const priorRaw = priors[dim] ?? {};
      const priorNorm: Record<string, number> = {};
      for (const [k, val] of Object.entries(priorRaw)) {
        const key = dim === 'ontology' ? (normalizeOntologySlug(k) ?? k) : k;
        priorNorm[key] = (priorNorm[key] ?? 0) + val;
      }
      const keys = new Set([...Object.keys(countsMap), ...Object.keys(priorNorm)]);
      out[dim] = [...keys]
        .map((val) => ({
          value: val,
          label: humanCategory(val),
          count: countsMap[val] ?? 0,
          target: priorNorm[val] ?? 0,
        }))
        .toSorted(
          (a, b) => b.target - a.target || b.count - a.count || a.label.localeCompare(b.label),
        )
        .map(({ value, label, count }) => ({ value, label, count }));
    }
    return out;
  });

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

    const list = roles().filter((r) => {
      if (f === 'queued' && !(qSnap ? qSnap.has(r.id) : untrack(() => isQueued(r)))) return false;
      if (f === 'bottom15' && !b15.has(r.id)) return false;
      if (f === 'edited' && !(edSnap ? edSnap.has(r.id) : untrack(() => isCardEdited(r)))) {
        return false;
      }
      if (f === 'unedited' && (edSnap ? edSnap.has(r.id) : untrack(() => isCardEdited(r)))) {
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
        const val = dimSnap ? dimSnap[r.id]?.[dim] : untrack(() => activeDimensionValue(r, dim));
        if (val !== wanted) return false;
      }
      if (stemIds && !stemIds.has(r.id)) return false;
      if (
        q &&
        !matchesRoleSearch(
          r,
          untrack(() => activeText(r)),
          q,
        )
      ) {
        return false;
      }
      return true;
    });

    const sorted = [...list];
    sorted.sort((a, b) => {
      const sa = snapshotPoint(a);
      const sb = snapshotPoint(b);
      switch (s) {
        case 'weakest':
          return sa.comp - sb.comp || b.deckRank - a.deckRank;
        case 'strongest':
          return sb.comp - sa.comp || a.deckRank - b.deckRank;
        case 'grok_low':
          return sa.grok - sb.grok || sa.comp - sb.comp;
        case 'fable_low':
          return sa.fable - sb.fable || sa.comp - sb.comp;
        case 'punch_low':
          return sa.punch - sb.punch || sa.comp - sb.comp;
        case 'id':
          return a.id.localeCompare(b.id);
        default: {
          const exhaustive: never = s;
          return exhaustive;
        }
      }
    });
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
      for (const r of visible) {
        next[r.id] = nextQueued;
      }
      return next;
    });
  }

  function clearQueue() {
    const all = roles();
    if (all.length === 0) return;
    setQueuedMap(() => {
      const next: Record<string, boolean> = {};
      for (const r of all) {
        next[r.id] = false;
      }
      return next;
    });
  }

  // Stable primitive string IDs so <For> preserves card DOM nodes, textarea focus, open folds, and scroll across data refreshes.
  const filteredIds = createMemo(() => filtered().map((r) => r.id));

  // Reset progressive card window when filter/search/sort changes.
  createEffect(
    () => ({
      f: filter(),
      df: dimFilters(),
      sf: stemFilter(),
      s: sort(),
      q: query(),
    }),
    () => {
      setVisibleCardCount(ROLE_CARD_PAGE_SIZE);
    },
  );

  const visibleCardIds = createMemo(() => filteredIds().slice(0, visibleCardCount()));

  // Automatically append +24 cards as the user scrolls near the bottom of Cards view.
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
    const list = roles();
    const qm = queuedMap();
    const modified = list
      .filter((r) => {
        const edited = activeText(r) !== r.printName;
        const opt = activeOption(r);
        return edited || Boolean(opt && !opt.isOriginal) || Object.hasOwn(qm, r.id);
      })
      .map((r) => {
        const opt = activeOption(r);
        return {
          id: r.id,
          deckRank: r.deckRank,
          powers: r.powers,
          originalPrintName: r.printName,
          selectedOptionNumber: opt?.optionNumber ?? 1,
          selectedPrintName: activeText(r),
          ...(opt?.isPriorSuggestion
            ? {
                isPriorSuggestion: true,
                priorSourceLabel: opt.priorSourceLabel,
              }
            : {}),
          ...(opt?.isUserCustom ? { isUserCustom: true } : {}),
          queuedForPunchUp: isQueued(r),
        };
      });
    return JSON.stringify(
      {
        exportedAt: new Date().toISOString(),
        totalRoles: list.length,
        queuedCount: counts().queued,
        modifiedCount: modified.length,
        changes: modified,
      },
      null,
      2,
    );
  });

  async function copyExport() {
    try {
      await navigator.clipboard.writeText(exportPayload());
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  }

  return (
    <>
      <div class={styles.roleStudio}>
        <header class={styles.pageHead}>
          <div class={styles.headTop}>
            <div class={styles.headTitleWrap}>
              <h1 class={styles.pageTitle}>Role Explorer (120)</h1>
              <Show
                when={workingBaselineAudit()?.canonicalObjectiveBefore && liveDeckHealth()}
                fallback={
                  <Show when={baselineSummary().upgradedCount > 0}>
                    <span class="mark-tag">
                      {baselineSummary().upgradedCount} edited · avg score{' '}
                      {baselineSummary().meanComp.toFixed(1)}
                    </span>
                  </Show>
                }
              >
                {(() => {
                  const beforeScore =
                    workingBaselineAudit()!.canonicalObjectiveBefore!.totalObjective100;
                  const live = liveDeckHealth()!;
                  const lift = live.objective.totalObjective100 - beforeScore;
                  return (
                    <button
                      type="button"
                      class="mark-tag mark-tag-select"
                      onClick={() => setViewMode('gradient')}
                      title="View full live Deck Health breakdown"
                    >
                      Deck Score {beforeScore.toFixed(1)} →{' '}
                      {live.objective.totalObjective100.toFixed(1)} ({lift >= 0 ? '+' : ''}
                      {lift.toFixed(1)}) · {live.modifiedCount} edited
                    </button>
                  );
                })()}
              </Show>
            </div>
            <div class={styles.headActions}>
              <a href={paths.audience.roles.rate()} class="btn">
                <Star size={13} strokeWidth={1.8} />
                <span>Rate Roles (1–5)</span>
              </a>
              <button type="button" class="btn" onClick={() => setGuideOpen(true)}>
                <BookOpen size={13} strokeWidth={1.8} />
                <span>Metric Guide</span>
              </button>
              <button type="button" class="btn btn-active" onClick={() => setExportOpen(true)}>
                <Download size={13} strokeWidth={1.8} />
                <span>Export JSON</span>
              </button>
            </div>
          </div>
        </header>

        <section class={`plate ${styles.controlsBar}`} aria-label="Role filters and sorting">
          <div class={styles.toolRow}>
            <label class={styles.searchBox}>
              <Search size={13} strokeWidth={1.8} />
              <input
                id="role-explorer-search"
                name="roleSearch"
                type="search"
                value={query()}
                onInput={(e) => {
                  setQuery(e.currentTarget.value);
                  if (viewMode() === 'gradient' && e.currentTarget.value.trim()) {
                    setViewMode(lastListView());
                  }
                }}
                placeholder="Search id, current or original role, or power…"
              />
            </label>

            <select
              id="role-sort"
              name="roleSort"
              class={styles.sel}
              aria-label="Sort roles"
              value={sort()}
              onChange={(e) => {
                const parsed = v.safeParse(SortKeySchema, e.currentTarget.value);
                if (parsed.success) handleSortChange(parsed.output);
              }}
            >
              <option value="weakest">Weakest first (#120 → #1)</option>
              <option value="strongest">Strongest first (#1 → #120)</option>
              <option value="grok_low">Lowest Grok score</option>
              <option value="fable_low">Lowest Fable score</option>
              <option value="punch_low">Lowest phrasing punch</option>
              <option value="id">Card ID</option>
            </select>

            <button
              type="button"
              class={cx('btn', styles.rerankBtn, isSortStale() && 'btn-active')}
              onClick={refreshBaselineSortSnapshot}
              title="Re-sort cards using current working baseline scores"
            >
              <ArrowUpDown size={12} strokeWidth={1.8} />
              <span>Re-rank</span>
            </button>

            <div class={styles.segToggle} role="group" aria-label="View mode">
              <button
                type="button"
                class={cx(styles.segOpt, viewMode() === 'grid' && styles.isOn)}
                onClick={() => setViewMode('grid')}
              >
                Cards
              </button>
              <button
                type="button"
                class={cx(styles.segOpt, viewMode() === 'table' && styles.isOn)}
                onClick={() => setViewMode('table')}
              >
                Table
              </button>
              <Show when={setGradient() || workingBaselineAudit()}>
                <button
                  type="button"
                  class={cx(styles.segOpt, viewMode() === 'gradient' && styles.isOn)}
                  onClick={() => setViewMode('gradient')}
                >
                  Deck Health
                </button>
              </Show>
            </div>

            <span class={`mono ${styles.shownMeta}`}>
              {filtered().length} / {roles().length} shown
            </span>
          </div>

          <Show when={viewMode() !== 'gradient'}>
            <div class={styles.filterDropdownRow}>
              <select
                id="role-filter-subset"
                name="roleSubset"
                class={cx(styles.sel, filter() !== 'all' && styles.selActive)}
                aria-label="Filter by subset"
                value={filter()}
                onChange={(e) => {
                  const parsed = v.safeParse(FilterKeySchema, e.currentTarget.value);
                  if (parsed.success) handleFilterChange(parsed.output);
                }}
              >
                <For each={SUBSET_OPTIONS}>
                  {(opt) => (
                    <option value={opt.key} selected={filter() === opt.key}>
                      {opt.label} ({counts()[opt.key]})
                    </option>
                  )}
                </For>
              </select>

              <For each={ROLE_DIMENSIONS}>
                {(dim) => {
                  const meta = DIMENSION_META[dim];
                  const val = () => dimFilters()[dim] ?? 'all';
                  return (
                    <select
                      id={`role-filter-${dim}`}
                      name={`roleFilter_${dim}`}
                      class={cx(styles.sel, val() !== 'all' && styles.selActive)}
                      aria-label={`Filter by ${meta.title}`}
                      value={val()}
                      onChange={(e) => handleDimensionFilterChange(dim, e.currentTarget.value)}
                    >
                      <option value="all" selected={val() === 'all'}>
                        {meta.title}: All
                      </option>
                      <For each={dimensionDropdownOptions()[dim]} keyed={(opt) => opt.value}>
                        {(opt) => (
                          <option value={opt().value} selected={val() === opt().value}>
                            {opt().label} ({opt().count})
                          </option>
                        )}
                      </For>
                    </select>
                  );
                }}
              </For>

              <Show when={stemFilter()}>
                {(sf) => (
                  <span class={styles.activeSlicePill}>
                    <span>
                      Repeated word: <strong class="mono">&ldquo;{sf()}&rdquo;</strong>
                    </span>
                    <button
                      type="button"
                      class={styles.activeSliceClear}
                      onClick={() => {
                        refreshBaselineSortSnapshot();
                        setStemFilter(null);
                      }}
                      aria-label={`Clear repeated word "${sf()}" filter`}
                    >
                      <X size={12} strokeWidth={2} />
                    </button>
                  </span>
                )}
              </Show>

              <Show when={hasActiveFilters()}>
                <button type="button" class="btn btn-quiet" onClick={resetAllFilters}>
                  Reset filters
                </button>
              </Show>
            </div>
          </Show>

          <Show when={viewMode() !== 'gradient'}>
            <div class={styles.queueActionsRow}>
              <button
                type="button"
                class="btn"
                disabled={filtered().length === 0}
                onClick={toggleQueueVisible}
              >
                {allVisibleQueued()
                  ? `Dequeue visible (${filtered().length})`
                  : `Queue visible (${filtered().length})`}
              </button>

              <Show when={counts().queued > 0 && !isGenerating()}>
                <button type="button" class="btn btn-quiet" onClick={clearQueue}>
                  Clear queue
                </button>
              </Show>

              <button
                type="button"
                class={cx('btn', counts().queued > 0 && !isGenerating() && 'btn-active')}
                disabled={counts().queued === 0 || isGenerating() || genActionBusy()}
                onClick={() => void handleStartGenerateIdeas()}
              >
                <Show when={isGenerating()} fallback={<Sparkles size={13} strokeWidth={1.8} />}>
                  <LoaderCircle size={13} strokeWidth={1.8} class={styles.spinIcon} />
                </Show>
                <span>
                  {isGenerating()
                    ? 'Generating Ideas…'
                    : `Generate Ideas (${counts().queued} queued)`}
                </span>
              </button>

              <Show when={!isGenerating() && genNotice()}>
                {(msg) => (
                  <div class={cx(styles.genStatusBanner, styles.genStatusSuccess)}>
                    <Check size={13} strokeWidth={2} />
                    <span>{msg()}</span>
                    <button
                      type="button"
                      class={styles.activeSliceClear}
                      onClick={() => setGenNotice(null)}
                      aria-label="Dismiss status message"
                    >
                      <X size={12} strokeWidth={2} />
                    </button>
                  </div>
                )}
              </Show>

              <Show when={!isGenerating() && genError()}>
                {(err) => (
                  <div class={cx(styles.genStatusBanner, styles.genStatusError)}>
                    <span>{err()}</span>
                    <button
                      type="button"
                      class={styles.activeSliceClear}
                      onClick={() => setGenError(null)}
                      aria-label="Dismiss error message"
                    >
                      <X size={12} strokeWidth={2} />
                    </button>
                  </div>
                )}
              </Show>

              <Show when={activeJobs().length > 0}>
                <div class={styles.jobQueueList} aria-label="Background worker jobs">
                  <For each={activeJobs()}>
                    {(job) => (
                      <div class={styles.jobQueueItem}>
                        <div class={styles.jobQueueMain}>
                          <span
                            class={cx(
                              styles.jobStatePill,
                              job.status === 'running' && styles.jobStateRunning,
                            )}
                          >
                            {job.status}
                          </span>
                          <Show when={job.status === 'running'}>
                            <LoaderCircle size={12} strokeWidth={2} class={styles.spinIcon} />
                          </Show>
                          <Show
                            when={
                              job.kind === 'generate_role_ideas' &&
                              job.progress &&
                              job.progress.totalUnits > 1
                            }
                          >
                            <span class="mono">
                              {job.progress!.completedUnits}/{job.progress!.totalUnits}
                            </span>
                          </Show>
                          <span>
                            {job.progress?.phaseLabel ??
                              (job.kind === 'evaluate_custom_role'
                                ? `Evaluate "${job.payload.customText}" on ${job.payload.cardId}`
                                : `Generate ideas for ${job.payload.cardIds.length} cards`)}
                          </span>
                        </div>
                        <button
                          type="button"
                          class="btn btn-quiet"
                          disabled={genActionBusy()}
                          onClick={() => void handleCancelJob(job.id)}
                        >
                          Cancel
                        </button>
                      </div>
                    )}
                  </For>
                </div>
              </Show>
            </div>
          </Show>
        </section>

        <Switch>
          <Match
            when={
              viewMode() === 'gradient' && (workingBaselineAudit() || setGradient())
                ? { audit: workingBaselineAudit(), sg: setGradient() }
                : false
            }
          >
            {(bundle) => (
              <DeckHealthView
                audit={bundle().audit}
                priors={bundle().audit?.priors ?? bundle().sg?.priors}
                priorBands={bundle().audit?.priorBands ?? bundle().sg?.priorBands}
                fallbackBefore={bundle().sg?.initialBreakdown}
                fallbackAfter={bundle().sg?.optimizedBreakdown}
                liveObjective={liveDeckHealth()?.objective}
                liveModifiedCount={liveDeckHealth()?.modifiedCount}
                liveBottom15={liveDeckHealth()?.bottom15}
                liveNonHumans={liveDeckHealth()?.nonHumans}
                liveRepeatedStems={
                  liveDeckHealth()?.repeatedStems ?? liveRepeatedStems().duplicateStems
                }
                liveDistributions={liveDistributions()}
                onInspectCard={inspectCardFromFrontier}
                onSearchStem={filterStemFromHealth}
                onFilterDimension={filterDimensionFromHealth}
              />
            )}
          </Match>

          <Match when={viewMode() === 'table'}>
            <section class={`plate ${styles.tblScroll}`}>
              <table class="ledger">
                <thead>
                  <tr>
                    <th class={styles.tblQueueCol}>Queue</th>
                    <th class="num">#</th>
                    <th>ID</th>
                    <th>Active Card Text</th>
                    <th>Powers</th>
                    <th>Tier</th>
                    <th class="num">Score</th>
                    <th class="num">Grok</th>
                    <th class="num">Fable</th>
                    <th class="num">Astra</th>
                    <th class="num">Carbon</th>
                    <th class="num" title="Playtest / player-appeal decision model score">
                      Playtest
                    </th>
                    <th class="num">Punch</th>
                    <th class="num">Appeal</th>
                    <th class="num" title="How many of 4 reviewers flagged this role for rewrite">
                      Flagged
                    </th>
                    <th class="num" title="Minimum text clearance from card borders">
                      Margin
                    </th>
                  </tr>
                </thead>
                <tbody>
                  <For each={filteredIds()}>
                    {(roleId) => {
                      const role = createMemo(() => roleById().get(roleId));
                      return (
                        <Show when={role()}>
                          {(r) => {
                            const currentOpt = () => activeOption(r());
                            return (
                              <tr
                                onClick={() => inspectCardFromFrontier(roleId)}
                                title={`Click to open ${r().flatName} in Cards view`}
                              >
                                <td
                                  class={styles.tblQueueCell}
                                  onClick={(e) => e.stopPropagation()}
                                >
                                  <label class={styles.tblQueueLabel}>
                                    <input
                                      type="checkbox"
                                      id={`tbl-queue-${roleId}`}
                                      name={`tbl-queue-${roleId}`}
                                      checked={isQueued(r())}
                                      onChange={() => toggleQueue(r())}
                                      aria-label={`Queue ${roleId}`}
                                    />
                                  </label>
                                </td>
                                <td class="num mono">
                                  {baselineRankMap().get(roleId) ?? r().deckRank}
                                </td>
                                <td class="mono">{roleId}</td>
                                <td>
                                  <strong>{activeText(r()).replaceAll('\n', ' ')}</strong>
                                </td>
                                <td>
                                  <span class={styles.powsInline}>
                                    <For each={r().powers}>
                                      {(p) => (
                                        <span class={styles.powCell}>
                                          <i
                                            class="power-swatch"
                                            style={{ background: POWER_HUES[p] ?? '#ccc' }}
                                          />
                                          <span class="mono">{p}</span>
                                        </span>
                                      )}
                                    </For>
                                  </span>
                                </td>
                                <td class="mono">
                                  {TIER_LABEL[activeTier(r())] ?? activeTier(r())}
                                </td>
                                <td class="num">
                                  <strong>
                                    {(currentOpt()?.composite100 ?? r().deckComposite100).toFixed(
                                      1,
                                    )}
                                  </strong>
                                </td>
                                <td class="num">
                                  {(currentOpt()?.raw10?.grok ?? r().raw10.grok).toFixed(1)}
                                </td>
                                <td class="num">
                                  {(currentOpt()?.raw10?.fable ?? r().raw10.fable).toFixed(1)}
                                </td>
                                <td class="num">
                                  {(currentOpt()?.raw10?.astra ?? r().raw10.astra).toFixed(1)}
                                </td>
                                <td class="num">
                                  {(currentOpt()?.raw10?.carbon ?? r().raw10.carbon).toFixed(1)}
                                </td>
                                <td class="num">
                                  {(currentOpt()?.raw10?.decision2 ?? r().raw10.decision2).toFixed(
                                    1,
                                  )}
                                </td>
                                <td class="num">
                                  {(currentOpt()?.meanPunch10 ?? r().meanPunch10).toFixed(1)}
                                </td>
                                <td class="num">
                                  {(currentOpt()?.meanAppeal10 ?? r().meanAppeal10).toFixed(1)}
                                </td>
                                <td class="num">{r().iterateVotesOutOf4}/4</td>
                                <td class="num">
                                  {(currentOpt()?.minClearanceMm ?? r().minClearanceMm).toFixed(2)}
                                  mm
                                </td>
                              </tr>
                            );
                          }}
                        </Show>
                      );
                    }}
                  </For>
                </tbody>
              </table>
            </section>
          </Match>

          <Match when={viewMode() === 'grid'}>
            <div class={styles.roleGrid}>
              <For each={visibleCardIds()}>
                {(roleId) => {
                  const role = createMemo(() => roleById().get(roleId));
                  return (
                    <Show when={role()}>
                      {(r) => {
                        const wr = () => cardOptionsEntry(roleId);
                        const allSortedOpts = createMemo(() => {
                          const entry = wr();
                          if (!entry)
                            return [] as { opt: WritersRoomOption; displayRank: number }[];
                          const seen = new Set<number>();
                          const merged: WritersRoomOption[] = [];
                          for (const opt of [...entry.options, ...(entry.priorOptions ?? [])]) {
                            if (seen.has(opt.optionNumber)) continue;
                            seen.add(opt.optionNumber);
                            merged.push(opt);
                          }
                          const baseComp = r().deckComposite100;
                          merged.sort(
                            (a, b) =>
                              (b.composite100 ?? baseComp) - (a.composite100 ?? baseComp) ||
                              a.optionNumber - b.optionNumber,
                          );
                          return merged.map((opt, idx) => ({ opt, displayRank: idx + 1 }));
                        });
                        const currentOpt = () => activeOption(r());
                        const selectedOpt = () =>
                          currentOpt()?.optionNumber ?? chosenOption()[roleId] ?? 1;
                        const visibleOpts = createMemo(() =>
                          selectVisibleRoleOptions(allSortedOpts(), 12, selectedOpt()),
                        );
                        const OptionRow = (props: {
                          item: { opt: WritersRoomOption; displayRank: number };
                          idx: number;
                          total: number;
                        }) => (
                          <button
                            type="button"
                            class={cx(
                              styles.optBtn,
                              selectedOpt() === props.item.opt.optionNumber && styles.isSel,
                            )}
                            onClick={() => selectOption(r(), props.item.opt)}
                          >
                            <span
                              class={`mono ${styles.optNum}`}
                              style={{
                                '--rank-pct': `${(props.total <= 1 ? 0 : (props.idx / (props.total - 1)) * 100).toFixed(1)}%`,
                              }}
                            >
                              #{props.item.displayRank}
                            </span>
                            <span class={styles.optCopy}>
                              <span class={styles.optTitleLine}>
                                <strong>{props.item.opt.flatName}</strong>
                                <Show when={props.item.opt.isOriginal}>
                                  <span class={`${styles.optOrigPill} mono`}>Original</span>
                                </Show>
                                <Show when={props.item.opt.isCoordinateAscentOptimal}>
                                  <span class={`${styles.optPill} mono`}>Top Pick</span>
                                </Show>
                                <Show when={props.item.opt.isUserCustom}>
                                  <span class={`${styles.optCustomPill} mono`}>Custom</span>
                                </Show>
                              </span>
                              <Show
                                when={props.item.opt.isOriginal}
                                fallback={
                                  <Show when={props.item.opt.composite100 !== undefined}>
                                    <span class={`${styles.optMeta} mono`}>
                                      {props.item.opt.composite100!.toFixed(1)}
                                      <Show when={props.item.opt.deltaVsOriginal100 !== undefined}>
                                        {' '}
                                        <span
                                          class={
                                            props.item.opt.deltaVsOriginal100! >= 0
                                              ? 'delta-pos'
                                              : 'delta-neg'
                                          }
                                        >
                                          ({props.item.opt.deltaVsOriginal100! >= 0 ? '+' : ''}
                                          {props.item.opt.deltaVsOriginal100!.toFixed(1)})
                                        </span>
                                      </Show>
                                      <Show when={props.item.opt.minClearanceMm !== undefined}>
                                        {` · ${props.item.opt.minClearanceMm!.toFixed(2)}mm`}
                                      </Show>
                                    </span>
                                  </Show>
                                }
                              >
                                <span class={`${styles.optMeta} mono`}>
                                  {(props.item.opt.composite100 ?? r().deckComposite100).toFixed(1)}{' '}
                                  ·{' '}
                                  {(props.item.opt.minClearanceMm ?? r().minClearanceMm).toFixed(2)}
                                  mm
                                </span>
                              </Show>
                            </span>
                          </button>
                        );
                        const liveText = () => activeText(r());
                        const queued = () => isQueued(r());
                        const activeRaw = () => {
                          const opt = currentOpt();
                          const cur = r();
                          return {
                            grok: opt?.raw10?.grok ?? cur.raw10.grok,
                            fable: opt?.raw10?.fable ?? cur.raw10.fable,
                            astra: opt?.raw10?.astra ?? cur.raw10.astra,
                            carbon: opt?.raw10?.carbon ?? cur.raw10.carbon,
                            decision2: opt?.raw10?.decision2 ?? cur.raw10.decision2,
                          };
                        };
                        const activePunch = () => currentOpt()?.meanPunch10 ?? r().meanPunch10;
                        const activeAppeal = () => currentOpt()?.meanAppeal10 ?? r().meanAppeal10;
                        const activeComp = () => currentOpt()?.composite100 ?? r().deckComposite100;
                        const activeClr = () => currentOpt()?.minClearanceMm ?? r().minClearanceMm;
                        const activeDelta = () => {
                          const opt = currentOpt();
                          return opt && !opt.isOriginal ? opt.deltaVsOriginal100 : undefined;
                        };
                        const activeNotes = () => currentOpt()?.notes ?? r().notes;
                        const activeEvalJob = () => activeEvalJobByCard().get(roleId) ?? null;
                        const isEvaluating = () =>
                          Boolean(submittingEvalByCard()[roleId]) || activeEvalJob() !== null;
                        const evalError = () => evalErrorByCard()[roleId] ?? null;
                        const hasModifiedText = () => {
                          const cp = customPrint();
                          if (!Object.hasOwn(cp, roleId) || cp[roleId] === undefined) return false;
                          const trimmed = liveText().trim();
                          if (!trimmed) return false;
                          const baselinePrint = (currentOpt()?.printName ?? r().printName).trim();
                          return trimmed !== baselinePrint;
                        };
                        const canEvaluate = () => !isEvaluating() && hasModifiedText();

                        return (
                          <article
                            class={cx('plate', styles.roleCard, queued() && styles.isQueued)}
                          >
                            <header class={styles.rcHead}>
                              <div class={styles.rcIdRow}>
                                <span class={`mono ${styles.rcRank}`}>
                                  #{baselineRankMap().get(roleId) ?? r().deckRank}
                                </span>
                                <span class={`mono ${styles.rcId}`}>{roleId}</span>
                                <span class="mark-tag">
                                  {TIER_LABEL[activeTier(r())] ?? activeTier(r())}
                                </span>
                                <Show
                                  when={isNonHumanOntology(activeDimensionValue(r(), 'ontology'))}
                                >
                                  <span
                                    class={cx(
                                      'mark-tag',
                                      ONTOLOGY_BADGE[activeDimensionValue(r(), 'ontology') ?? '']
                                        ?.tone === 'select' && 'mark-tag-select',
                                      ONTOLOGY_BADGE[activeDimensionValue(r(), 'ontology') ?? '']
                                        ?.tone === 'caution' && 'mark-tag-caution',
                                    )}
                                  >
                                    {ONTOLOGY_BADGE[activeDimensionValue(r(), 'ontology') ?? '']
                                      ?.label ?? formatSlug(activeDimensionValue(r(), 'ontology'))}
                                  </span>
                                </Show>
                                <Show
                                  when={
                                    activeDimensionValue(r(), 'worldLayer') ===
                                    'diegetic_labyrinth_lore'
                                  }
                                >
                                  <span class="mark-tag">Labyrinth Lore</span>
                                </Show>
                                <Show when={isCardEdited(r())}>
                                  <span class="mark-tag mark-tag-select">Edited</span>
                                </Show>
                                <Show when={!isCardEdited(r()) && r().iterateVotesOutOf4 >= 2}>
                                  <span class="mark-tag mark-tag-caution">
                                    {r().iterateVotesOutOf4}/4 flagged
                                  </span>
                                </Show>
                                <Show when={!isCardEdited(r()) && r().wasInInitial18Clinic}>
                                  <span class="mark-tag mark-tag-select">original 18</span>
                                </Show>
                              </div>
                              <label class={styles.queueToggle}>
                                <input
                                  id={`queue-${roleId}`}
                                  name={`queue-${roleId}`}
                                  type="checkbox"
                                  checked={queued()}
                                  onChange={() => toggleQueue(r())}
                                />
                                <span>Queue</span>
                              </label>
                            </header>

                            <div class={styles.rcBody}>
                              <div class={styles.rcSvgCol}>
                                <div class={styles.svgFrame}>
                                  <CardSvg
                                    roleText={liveText()}
                                    powers={r().powers}
                                    clipId={`role-${roleId}`}
                                    microRoundScale={1}
                                    corridorFill={CARD_N_CORRIDOR_COLOR}
                                  />
                                </div>
                                <div class={`${styles.svgMeta} mono`}>
                                  <span title="Minimum text clearance from card edges">
                                    Margin <strong>{activeClr().toFixed(2)}mm</strong>
                                  </span>
                                  <Show when={r().inhabitableAgency10 !== undefined}>
                                    <span title="How fun and natural this character is to play as (out of 10)">
                                      Playability{' '}
                                      <strong>{r().inhabitableAgency10!.toFixed(1)}</strong>
                                    </span>
                                  </Show>
                                  <span title="Overall blended role quality score (out of 100)">
                                    Score <strong>{activeComp().toFixed(1)}</strong>
                                    <Show when={activeDelta() !== undefined}>
                                      {' '}
                                      <span class={activeDelta()! >= 0 ? 'delta-pos' : 'delta-neg'}>
                                        ({activeDelta()! >= 0 ? '+' : ''}
                                        {activeDelta()!.toFixed(1)})
                                      </span>
                                    </Show>
                                  </span>
                                </div>
                              </div>

                              <div class={styles.rcInfoCol}>
                                <div class={`${styles.scoreGrid} mono`}>
                                  <div>
                                    <span class="eyebrow">Grok</span>
                                    <strong>{activeRaw().grok.toFixed(1)}</strong>
                                  </div>
                                  <div>
                                    <span class="eyebrow">Fable</span>
                                    <strong>{activeRaw().fable.toFixed(1)}</strong>
                                  </div>
                                  <div>
                                    <span class="eyebrow">Astra</span>
                                    <strong>{activeRaw().astra.toFixed(1)}</strong>
                                  </div>
                                  <div>
                                    <span class="eyebrow">Carbon</span>
                                    <strong>{activeRaw().carbon.toFixed(1)}</strong>
                                  </div>
                                  <div title="Playtest / player-appeal decision model score">
                                    <span class="eyebrow">Playtest</span>
                                    <strong>{activeRaw().decision2.toFixed(1)}</strong>
                                  </div>
                                  <div>
                                    <span class="eyebrow">Punch</span>
                                    <strong>{activePunch().toFixed(1)}</strong>
                                  </div>
                                  <div>
                                    <span class="eyebrow">Appeal</span>
                                    <strong>{activeAppeal().toFixed(1)}</strong>
                                  </div>
                                </div>

                                <div class={styles.editorBox}>
                                  <div class={styles.editorHead}>
                                    <label for={`copy-${roleId}`} class="eyebrow">
                                      Card text (press Enter for line breaks)
                                    </label>
                                    <button
                                      type="button"
                                      class={cx(
                                        'btn',
                                        styles.evalBtn,
                                        canEvaluate() && 'btn-active',
                                      )}
                                      disabled={!canEvaluate()}
                                      title="Evaluate across all 5 models and save to this card (Cmd/Ctrl+Enter)"
                                      onClick={() => void handleEvaluateCustom(r())}
                                    >
                                      <Show
                                        when={isEvaluating()}
                                        fallback={
                                          <>
                                            <Sparkles size={11} strokeWidth={1.8} />
                                            <span>Evaluate &amp; Add</span>
                                          </>
                                        }
                                      >
                                        <LoaderCircle
                                          size={11}
                                          strokeWidth={2}
                                          class={styles.spinIcon}
                                        />
                                        <span>
                                          {activeEvalJob()?.status === 'queued'
                                            ? 'Queued…'
                                            : 'Evaluating 5 models…'}
                                        </span>
                                      </Show>
                                    </button>
                                  </div>
                                  <textarea
                                    id={`copy-${roleId}`}
                                    name={`copy-${roleId}`}
                                    rows={Math.max(1, liveText().split('\n').length)}
                                    disabled={isEvaluating()}
                                    value={liveText()}
                                    onInput={(e) => updateCustomText(roleId, e.currentTarget.value)}
                                    onKeyDown={(e) => {
                                      if (
                                        (e.metaKey || e.ctrlKey) &&
                                        e.key === 'Enter' &&
                                        canEvaluate()
                                      ) {
                                        e.preventDefault();
                                        void handleEvaluateCustom(r());
                                      }
                                    }}
                                  />
                                  <Show when={evalError()}>
                                    {(err) => <p class={styles.evalError}>{err()}</p>}
                                  </Show>
                                </div>

                                <div class={styles.notesList}>
                                  <Show when={activeNotes().grok}>
                                    {(n) => (
                                      <p>
                                        <strong>Grok 4.7:</strong> {n()}
                                      </p>
                                    )}
                                  </Show>
                                  <Show when={activeNotes().fable}>
                                    {(n) => (
                                      <p>
                                        <strong>Fable 5.2:</strong> {n()}
                                      </p>
                                    )}
                                  </Show>
                                  <Show when={activeNotes().astra}>
                                    {(n) => (
                                      <p>
                                        <strong>Astra 6.3:</strong> {n()}
                                      </p>
                                    )}
                                  </Show>
                                  <Show when={activeNotes().carbon}>
                                    {(n) => (
                                      <p>
                                        <strong>Carbon:</strong> {n()}
                                      </p>
                                    )}
                                  </Show>
                                </div>
                              </div>

                              <Show when={visibleOpts().length > 0}>
                                <div class={styles.optPicker}>
                                  <span class="eyebrow">
                                    {allSortedOpts().length > visibleOpts().length
                                      ? `Role Suggestions · Top ${visibleOpts().length} of ${allSortedOpts().length} (incl. Original)`
                                      : `Role Suggestions (${visibleOpts().length})`}
                                  </span>
                                  <div
                                    class={styles.optList}
                                    style={{
                                      '--opt-rows': String(
                                        Math.max(1, Math.ceil(visibleOpts().length / 2)),
                                      ),
                                    }}
                                  >
                                    <For each={visibleOpts()}>
                                      {(item, idx) => (
                                        <OptionRow
                                          item={item}
                                          idx={idx()}
                                          total={visibleOpts().length}
                                        />
                                      )}
                                    </For>
                                  </div>
                                </div>
                              </Show>
                            </div>
                          </article>
                        );
                      }}
                    </Show>
                  );
                }}
              </For>
            </div>
            <Show when={visibleCardCount() < filteredIds().length}>
              <div ref={setLoadMoreSentinel} class={styles.loadMoreRow}>
                <button
                  type="button"
                  class="btn"
                  onClick={() =>
                    setVisibleCardCount((c) =>
                      Math.min(filteredIds().length, c + ROLE_CARD_PAGE_SIZE),
                    )
                  }
                >
                  Load more ({filteredIds().length - visibleCardCount()} remaining)
                </button>
                <button
                  type="button"
                  class="btn btn-quiet"
                  onClick={() => setVisibleCardCount(filteredIds().length)}
                >
                  Show all {filteredIds().length}
                </button>
              </div>
            </Show>
          </Match>
        </Switch>

        <RoleCalibrationStudies roleStudies={data().roleStudies} />
      </div>

      <MetricGuideSheet open={guideOpen()} onOpenChange={setGuideOpen} focusGroup="roles" />

      <Dialog.Root open={exportOpen()} onOpenChange={setExportOpen}>
        <Dialog.Portal>
          <Dialog.Overlay class="ll-overlay" />
          <Dialog.Content class="ll-dialog">
            <header class={styles.dlgHead}>
              <div>
                <span class="eyebrow">Role Explorer Export</span>
                <Dialog.Title class={styles.dlgTitle}>
                  Role edits &amp; punch-up queue JSON
                </Dialog.Title>
              </div>
              <Dialog.CloseButton class="btn btn-quiet" aria-label="Close export dialog">
                <X size={15} />
              </Dialog.CloseButton>
            </header>
            <div class={styles.dlgActions}>
              <button type="button" class="btn btn-active" onClick={() => void copyExport()}>
                <Show
                  when={copied()}
                  fallback={
                    <>
                      <Copy size={13} />
                      <span>Copy JSON</span>
                    </>
                  }
                >
                  <Check size={13} />
                  <span>Copied to clipboard</span>
                </Show>
              </button>
            </div>
            <pre class={`${styles.exportPre} mono`}>{exportPayload()}</pre>
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
    </>
  );
}
