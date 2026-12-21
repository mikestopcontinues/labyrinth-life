import * as Collapsible from '@kobalte/core/collapsible';
import * as Dialog from '@kobalte/core/dialog';
import { revalidate, useSearchParams } from '@solidjs/router';
import {
  ArrowUpDown,
  BookOpen,
  Check,
  ChevronRight,
  Copy,
  Download,
  LoaderCircle,
  Search,
  Sparkles,
  X,
} from '@lucide/solid';
import {
  createDeferred,
  createEffect,
  createMemo,
  createSignal,
  For,
  Match,
  onCleanup,
  onSettled,
  Show,
  Switch,
  untrack,
} from 'solid-js';
import * as v from 'valibot';
import { cx } from '~/lib/client/cx';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getRoleStudioQuery } from '~/lib/client/queries';
import { CARD_N_CORRIDOR_COLOR, CardSvg } from '@labyrinth-life/ui';
import { MetricGuideSheet } from '~/lib/components/MetricGuideSheet';
import { parseRecordArray, parseRecordObject } from '~/lib/domain/narrow';
import { POWER_HUES } from '~/lib/domain/ruleset';
import { evaluateAndAddCustomRole, saveRoleExplorerBrowserState } from '~/lib/server/rpc';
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

interface WritersRoomSummary {
  queuedCardsProcessed?: number;
  full120ObjectiveBefore?: number;
  full120ObjectiveAfter?: number;
  full120ObjectiveLift?: number;
  klDivergencePenaltyBefore?: number;
  klDivergencePenaltyAfter?: number;
  stemCollisionPenaltyBefore?: number;
  stemCollisionPenaltyAfter?: number;
  inhabitableHumanWinnersOutOf32?: number;
  meanOriginalComposite100?: number;
  meanTopFinalistComposite100?: number;
  meanLift100?: number;
  minFinalistClearanceMm?: number;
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

interface SetBreakdown {
  totalObjective100: number;
  meanContextualUtility100: number;
  klPenaltyTotal: number;
  klByAxis: Record<string, number>;
  collisionPenaltyTotal: number;
  duplicateStems?: { stem: string; count: number }[];
  empiricalDistributions?: Record<string, Record<string, number>>;
}

interface NextWaveFrontierRow {
  cardId: string;
  powers: [string, string];
  flatName: string;
  marginalDeckContributionBeforePts: number;
  marginalDeckContributionAfterPts: number;
  shiftPts: number;
  reasonForShift: string;
}

interface SetGradientStudy {
  priors?: Record<string, Record<string, number>>;
  initialBreakdown?: SetBreakdown;
  optimizedBreakdown?: SetBreakdown;
  inducedNextWaveFrontierTop15?: NextWaveFrontierRow[];
}

interface WorkingBaselineNonHumanRow {
  cardId: string;
  powers: [string, string];
  flatName: string;
  ontology: string;
  agency10: number;
  workingSetFit100: number;
  workingWeakestRank: number;
}

interface WorkingBaselineModifiedRow {
  cardId: string;
  powers: [string, string];
  canonicalFlatName: string;
  workingFlatName: string;
  ontology: string;
  workingSetFit100: number;
  workingWeakestRank: number;
}

interface WorkingBaselineAudit {
  studyId?: string;
  generatedAt?: string;
  canonicalObjectiveBefore?: SetBreakdown;
  workingBaselineObjective?: SetBreakdown;
  objectiveLiftPts?: number;
  modifiedCards?: WorkingBaselineModifiedRow[];
  sentientMythicAndNonHumanRolesInBaseline?: WorkingBaselineNonHumanRow[];
}

type FilterKey =
  | 'all'
  | 'writers_room'
  | 'queued'
  | 'bottom15'
  | 'mythic_nonhuman'
  | 'pop_mythic'
  | 'votes4'
  | 'votes3'
  | 'newly_surfaced'
  | 'vindicated'
  | 'top_classic';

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
  consensus_iterate: 'Consensus iterate',
};

const ONTOLOGY_BADGE: Record<string, { label: string; tone: 'select' | 'caution' | 'neutral' }> = {
  sentient_mythic_or_anthropomorphic_agent: { label: 'Sentient Mythic', tone: 'select' },
  low_agency_creature: { label: 'Creature', tone: 'caution' },
  inanimate_object_or_abstract: { label: 'Inanimate', tone: 'caution' },
  human_vocational_aspirational: { label: 'Human · Vocational', tone: 'neutral' },
  human_relational_persona: { label: 'Human · Relational', tone: 'neutral' },
};

const isNonHumanOntology = (ontology?: string): boolean =>
  ontology === 'sentient_mythic_or_anthropomorphic_agent' ||
  ontology === 'low_agency_creature' ||
  ontology === 'inanimate_object_or_abstract';

const STORAGE_KEY = 'lllab-role-explorer-state-v1';

const FilterKeySchema = v.picklist([
  'all',
  'writers_room',
  'queued',
  'bottom15',
  'mythic_nonhuman',
  'pop_mythic',
  'votes4',
  'votes3',
  'newly_surfaced',
  'vindicated',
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
  filter: v.optional(FilterKeySchema),
  sort: v.optional(SortKeySchema),
  query: v.optional(v.string()),
  viewMode: v.optional(v.picklist(['grid', 'table', 'gradient'])),
  chosenOption: v.optional(v.record(v.string(), v.number())),
  chosenFlatName: v.optional(v.record(v.string(), v.string())),
  customPrint: v.optional(v.record(v.string(), v.string())),
  queuedMap: v.optional(v.record(v.string(), v.boolean())),
});

const FILTER_CHIPS: readonly { key: FilterKey; label: string }[] = [
  { key: 'all', label: 'All 120' },
  { key: 'writers_room', label: "Writers' Room" },
  { key: 'queued', label: 'Queued' },
  { key: 'bottom15', label: 'Bottom 15' },
  { key: 'mythic_nonhuman', label: 'Mythic / Non-Human' },
  { key: 'pop_mythic', label: 'Pop-Mythic Lore' },
  { key: 'votes4', label: '4/4 Consensus' },
  { key: 'votes3', label: '3/4 Votes' },
  { key: 'newly_surfaced', label: 'Newly Surfaced' },
  { key: 'vindicated', label: 'Clinic 18 Vindicated' },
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
  const [searchParams, setSearchParams] = useSearchParams(paths.sims.roles);

  const roles = createMemo(() => parseRecordArray<RoleItem>(data().audit?.ranked120));
  const newlySurfacedIds = createMemo(
    () =>
      new Set(
        parseRecordArray<{ id: string }>(data().audit?.newlySurfacedOutsideInitial18).map(
          (x) => x.id,
        ),
      ),
  );
  const vindicatedIds = createMemo(
    () =>
      new Set(
        parseRecordArray<{ id: string }>(data().audit?.initial18VindicatedInFullDeck).map(
          (x) => x.id,
        ),
      ),
  );
  const writersRoomSummary = createMemo(() =>
    parseRecordObject<WritersRoomSummary>(data().writersRoom?.summary),
  );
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
    parseRecordObject<WorkingBaselineAudit>(data().workingBaselineAudit),
  );

  const [filter, setFilter] = createSignal<FilterKey>(untrack(() => searchParams.filter ?? 'all'));
  const [sort, setSort] = createSignal<SortKey>(untrack(() => searchParams.sort ?? 'weakest'));
  const [query, setQuery] = createSignal(untrack(() => searchParams.focus ?? ''));
  const [viewMode, setViewMode] = createSignal<'grid' | 'table' | 'gradient'>(
    untrack(() => searchParams.view ?? 'grid'),
  );
  const [guideOpen, setGuideOpen] = createSignal(false);
  const [exportOpen, setExportOpen] = createSignal(false);
  const [copied, setCopied] = createSignal(false);

  const [chosenOption, setChosenOption] = createSignal<Record<string, number>>({});
  const [chosenFlatName, setChosenFlatName] = createSignal<Record<string, string>>({});
  const [customPrint, setCustomPrint] = createSignal<Record<string, string>>({});
  const [queuedMap, setQueuedMap] = createSignal<Record<string, boolean>>({});
  const [priorFoldOpen, setPriorFoldOpen] = createSignal<Record<string, boolean>>({});
  const [evaluatingByCard, setEvaluatingByCard] = createSignal<Record<string, boolean>>({});
  const [evalErrorByCard, setEvalErrorByCard] = createSignal<Record<string, string>>({});
  const [hydratedStorage, setHydratedStorage] = createSignal(false);
  const [baselineSortSnapshot, setBaselineSortSnapshot] = createSignal<Record<
    string,
    BaselineScorePoint
  > | null>(null);

  onSettled(() => {
    const parsed = readStorage(STORAGE_KEY, v.nullable(RoleStorageSchema), null);
    if (parsed) {
      if (parsed.filter) setFilter(parsed.filter);
      if (parsed.sort) setSort(parsed.sort);
      if (typeof parsed.query === 'string') setQuery(parsed.query);
      if (parsed.queuedMap) setQueuedMap(parsed.queuedMap);
      if (parsed.chosenOption) setChosenOption(parsed.chosenOption);
      if (parsed.chosenFlatName) setChosenFlatName(parsed.chosenFlatName);
      if (parsed.customPrint) setCustomPrint(parsed.customPrint);
    }

    if (searchParams.filter) setFilter(searchParams.filter);
    if (searchParams.sort) setSort(searchParams.sort);
    const resolvedView =
      searchParams.view ??
      (parsed?.viewMode === 'gradient' && (searchParams.filter || searchParams.focus)
        ? 'grid'
        : parsed?.viewMode);
    if (resolvedView) setViewMode(resolvedView);
    if (searchParams.focus && searchParams.focus.length > 0) {
      setQuery(searchParams.focus);
    }
    setHydratedStorage(true);
  });

  createEffect(
    () => ({
      h: hydratedStorage(),
      filter: filter(),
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
      const nextSort = state.sort === 'weakest' ? undefined : state.sort;
      const nextView = state.viewMode === 'grid' ? undefined : state.viewMode;
      const nextFocus = state.query.trim() || undefined;
      const cur = untrack(() => ({
        filter: searchParams.filter,
        sort: searchParams.sort,
        view: searchParams.view,
        focus: searchParams.focus,
      }));
      if (
        cur.filter !== nextFilter ||
        cur.sort !== nextSort ||
        cur.view !== nextView ||
        cur.focus !== nextFocus
      ) {
        setSearchParams(
          { filter: nextFilter, sort: nextSort, view: nextView, focus: nextFocus },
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
      if (!h) return;
      const total =
        Object.keys(co).length +
        Object.keys(cf).length +
        Object.keys(cp).length +
        Object.keys(qm).length;
      if (total === 0) return;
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
      onCleanup(() => clearTimeout(timer));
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
    const snap: Record<string, BaselineScorePoint> = {};
    for (const r of untrack(() => roles())) {
      snap[r.id] = untrack(() => liveScorePoint(r));
    }
    setBaselineSortSnapshot(snap);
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
    if (viewMode() === 'gradient') setViewMode('grid');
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

  function isQueued(r: RoleItem): boolean {
    const qm = queuedMap();
    if (Object.hasOwn(qm, r.id)) return Boolean(qm[r.id]);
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
    setFilter('all');
    setQuery(cardId);
    setViewMode('grid');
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
    if (!text || evaluatingByCard()[role.id]) return;

    setEvaluatingByCard((prev) => ({ ...prev, [role.id]: true }));
    setEvalErrorByCard((prev) => {
      if (!Object.hasOwn(prev, role.id)) return prev;
      const next = { ...prev };
      delete next[role.id];
      return next;
    });

    try {
      const res = await evaluateAndAddCustomRole(role.id, text);
      revalidate(getRoleStudioQuery.key);
      await getRoleStudioQuery();
      setChosenOption((prev) => ({ ...prev, [role.id]: res.savedOption.optionNumber }));
      setChosenFlatName((prev) => ({
        ...prev,
        [role.id]: normalizeFlatName(res.savedOption.flatName),
      }));
      setCustomPrint((prev) => {
        if (!Object.hasOwn(prev, role.id)) return prev;
        const next = { ...prev };
        delete next[role.id];
        return next;
      });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setEvalErrorByCard((prev) => ({ ...prev, [role.id]: msg }));
    } finally {
      setEvaluatingByCard((prev) => {
        const next = { ...prev };
        delete next[role.id];
        return next;
      });
    }
  }

  function toggleQueue(role: RoleItem) {
    setQueuedMap((prev) => ({ ...prev, [role.id]: !isQueued(role) }));
  }

  const counts = createMemo<Record<FilterKey, number>>(() => {
    const list = roles();
    const wrMap = writersRoomMap();
    const ns = newlySurfacedIds();
    const vi = vindicatedIds();
    const b15 = bottom15Ids();
    return {
      all: list.length,
      writers_room: list.filter((r) => wrMap.has(r.id)).length,
      queued: list.filter((r) => isQueued(r)).length,
      bottom15: b15.size,
      mythic_nonhuman: list.filter((r) => isNonHumanOntology(r.ontology)).length,
      pop_mythic: list.filter((r) => r.worldLayer === 'diegetic_labyrinth_lore').length,
      votes4: list.filter((r) => r.iterateVotesOutOf4 === 4).length,
      votes3: list.filter((r) => r.iterateVotesOutOf4 === 3).length,
      newly_surfaced: list.filter((r) => ns.has(r.id)).length,
      vindicated: list.filter((r) => vi.has(r.id)).length,
      top_classic: list.filter((r) => r.tier === 'top_classic').length,
    };
  });

  const filtered = createMemo(() => {
    const q = query().trim().toLowerCase();
    const f = filter();
    const s = sort();
    const wrMap = writersRoomMap();
    const ns = newlySurfacedIds();
    const vi = vindicatedIds();
    const b15 = bottom15Ids();

    const list = roles().filter((r) => {
      if (f === 'writers_room' && !wrMap.has(r.id)) return false;
      if (f === 'queued' && !isQueued(r)) return false;
      if (f === 'bottom15' && !b15.has(r.id)) return false;
      if (f === 'mythic_nonhuman' && !isNonHumanOntology(r.ontology)) return false;
      if (f === 'pop_mythic' && r.worldLayer !== 'diegetic_labyrinth_lore') return false;
      if (f === 'votes4' && r.iterateVotesOutOf4 !== 4) return false;
      if (f === 'votes3' && r.iterateVotesOutOf4 !== 3) return false;
      if (f === 'newly_surfaced' && !ns.has(r.id)) return false;
      if (f === 'vindicated' && !vi.has(r.id)) return false;
      if (f === 'top_classic' && r.tier !== 'top_classic') return false;
      if (q) {
        const hay =
          `${r.id} ${r.flatName} ${r.powers.join(' ')} ${activeText(r)} ${r.ontology ?? ''} ${r.worldLayer ?? ''}`.toLowerCase();
        if (!hay.includes(q)) return false;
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
              <Show when={writersRoomMap().size > 0}>
                <span class="mark-tag mark-tag-select">
                  Writers&apos; Room ({writersRoomMap().size})
                  <Show
                    when={
                      writersRoomSummary()?.full120ObjectiveBefore !== undefined &&
                      writersRoomSummary()?.full120ObjectiveAfter !== undefined
                    }
                    fallback={
                      <Show
                        when={
                          writersRoomSummary()?.meanOriginalComposite100 !== undefined &&
                          writersRoomSummary()?.meanTopFinalistComposite100 !== undefined
                        }
                      >
                        {` · ${writersRoomSummary()!.meanOriginalComposite100!.toFixed(1)} → ${writersRoomSummary()!.meanTopFinalistComposite100!.toFixed(1)}`}
                      </Show>
                    }
                  >
                    {` · J(D) ${writersRoomSummary()!.full120ObjectiveBefore!.toFixed(1)} → ${writersRoomSummary()!.full120ObjectiveAfter!.toFixed(1)}`}
                  </Show>
                </span>
              </Show>
              <Show when={baselineSummary().upgradedCount > 0}>
                <span class="mark-tag">
                  Baseline · {baselineSummary().upgradedCount} upgraded · mean{' '}
                  {baselineSummary().meanComp.toFixed(1)}
                </span>
              </Show>
              <Show
                when={
                  workingBaselineAudit()?.canonicalObjectiveBefore &&
                  workingBaselineAudit()?.workingBaselineObjective
                }
              >
                <button
                  type="button"
                  class="mark-tag mark-tag-select"
                  onClick={() => setViewMode('gradient')}
                  title="Open Working Baseline v2 3-tier ontology & pop-mythic audit"
                >
                  Working Baseline v2 ·{' '}
                  {workingBaselineAudit()!.canonicalObjectiveBefore!.totalObjective100.toFixed(2)} →{' '}
                  {workingBaselineAudit()!.workingBaselineObjective!.totalObjective100.toFixed(2)} (
                  {(workingBaselineAudit()!.objectiveLiftPts ?? 0) >= 0 ? '+' : ''}
                  {(workingBaselineAudit()!.objectiveLiftPts ?? 0).toFixed(2)})
                </button>
              </Show>
            </div>
            <div class={styles.headActions}>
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
          <div class={styles.chipRow}>
            <For each={FILTER_CHIPS}>
              {(fc) => (
                <button
                  type="button"
                  class={cx('btn', filter() === fc.key && 'btn-active')}
                  onClick={() => handleFilterChange(fc.key)}
                >
                  <span>{fc.label}</span>
                  <span class={`mono ${styles.chipCount}`}>{counts()[fc.key]}</span>
                </button>
              )}
            </For>
          </div>

          <div class={styles.toolRow}>
            <label class={styles.searchBox}>
              <Search size={13} strokeWidth={1.8} />
              <input
                id="role-explorer-search"
                name="roleSearch"
                type="search"
                value={query()}
                onInput={(e) => setQuery(e.currentTarget.value)}
                placeholder="Search id, role copy, or power…"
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
              <option value="grok_low">Grok 4.7 lowest</option>
              <option value="fable_low">Fable 5.2 lowest</option>
              <option value="punch_low">Lowest phrasing punch</option>
              <option value="id">Canonical ID</option>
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
              <Show when={setGradient()}>
                <button
                  type="button"
                  class={cx(styles.segOpt, viewMode() === 'gradient' && styles.isOn)}
                  onClick={() => setViewMode('gradient')}
                >
                  Set Gradient
                </button>
              </Show>
            </div>

            <span class={`mono ${styles.shownMeta}`}>
              {filtered().length} / {roles().length} shown
            </span>
          </div>
        </section>

        <Switch>
          <Match when={viewMode() === 'gradient' && setGradient() ? setGradient() : false}>
            {(sg) => {
              const initB = () => sg().initialBreakdown;
              const optB = () => sg().optimizedBreakdown;
              const frontier = () => sg().inducedNextWaveFrontierTop15 ?? [];
              const klAxes = () => Object.keys(initB()?.klByAxis ?? {});
              return (
                <section class={styles.gradientStack}>
                  <Show when={workingBaselineAudit()?.workingBaselineObjective}>
                    {(wbObj) => {
                      const wbBefore = () => workingBaselineAudit()?.canonicalObjectiveBefore;
                      const nonHumans = () =>
                        workingBaselineAudit()?.sentientMythicAndNonHumanRolesInBaseline ?? [];
                      return (
                        <section class={`plate ${styles.tblScroll}`}>
                          <div class={styles.gradHead}>
                            <h2 class={styles.gradTitle}>
                              #00 · Working Baseline v2 · Pop-Mythic 3-Tier Ontology Audit (
                              {workingBaselineAudit()?.modifiedCards?.length ?? 0} modified ·{' '}
                              {wbBefore()?.totalObjective100.toFixed(2)} →{' '}
                              {wbObj().totalObjective100.toFixed(2)}, +
                              {(workingBaselineAudit()?.objectiveLiftPts ?? 0).toFixed(2)} pts)
                            </h2>
                          </div>
                          <div class={styles.gradSummary}>
                            <div class={styles.gradKpi}>
                              <span class="eyebrow">Working Baseline J(D)</span>
                              <strong class="mono">
                                {wbBefore()?.totalObjective100.toFixed(2)} →{' '}
                                {wbObj().totalObjective100.toFixed(2)}{' '}
                                <span class="delta-pos">
                                  (+{(workingBaselineAudit()?.objectiveLiftPts ?? 0).toFixed(2)})
                                </span>
                              </strong>
                            </div>
                            <div class={styles.gradKpi}>
                              <span class="eyebrow">Working KL Penalty</span>
                              <strong class="mono">
                                {wbBefore()?.klPenaltyTotal.toFixed(2)} →{' '}
                                {wbObj().klPenaltyTotal.toFixed(2)}
                              </strong>
                            </div>
                            <div class={styles.gradKpi}>
                              <span class="eyebrow">Stem Collisions</span>
                              <strong class="mono">
                                {wbBefore()?.collisionPenaltyTotal.toFixed(2)} →{' '}
                                {wbObj().collisionPenaltyTotal.toFixed(2)}
                              </strong>
                            </div>
                            <div class={styles.gradKpi}>
                              <span class="eyebrow">Non-Human Roster</span>
                              <strong class="mono">{nonHumans().length} in baseline</strong>
                            </div>
                          </div>
                          <Show when={nonHumans().length > 0}>
                            <table class="ledger">
                              <thead>
                                <tr>
                                  <th>Card</th>
                                  <th>Role</th>
                                  <th>3-Tier Ontology</th>
                                  <th>Powers</th>
                                  <th class="num">Agency</th>
                                  <th class="num">Set Fit</th>
                                  <th class="num">Rank</th>
                                </tr>
                              </thead>
                              <tbody>
                                <For each={nonHumans()}>
                                  {(nh) => {
                                    const badge = ONTOLOGY_BADGE[nh.ontology];
                                    return (
                                      <tr
                                        class={styles.rowLink}
                                        onClick={() => inspectCardFromFrontier(nh.cardId)}
                                      >
                                        <td class={`mono ${styles.nowrap}`}>
                                          <strong>{nh.cardId}</strong>
                                        </td>
                                        <td>
                                          <strong>{nh.flatName}</strong>
                                        </td>
                                        <td>
                                          <span
                                            class={cx(
                                              'mark-tag',
                                              badge?.tone === 'select' && 'mark-tag-select',
                                              badge?.tone === 'caution' && 'mark-tag-caution',
                                            )}
                                          >
                                            {badge?.label ?? formatSlug(nh.ontology)}
                                          </span>
                                        </td>
                                        <td>
                                          <span class={styles.powsInline}>
                                            <For each={nh.powers}>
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
                                        <td class="num mono">{nh.agency10.toFixed(1)}</td>
                                        <td class="num mono">
                                          <strong>{nh.workingSetFit100.toFixed(1)}</strong>
                                        </td>
                                        <td class="num mono">#{121 - nh.workingWeakestRank}</td>
                                      </tr>
                                    );
                                  }}
                                </For>
                              </tbody>
                            </table>
                          </Show>
                        </section>
                      );
                    }}
                  </Show>

                  <Show when={initB() && optB()}>
                    <div class={`plate ${styles.gradSummary}`}>
                      <div class={styles.gradKpi}>
                        <span class="eyebrow">Full-120 Objective J(D)</span>
                        <strong class="mono">
                          {initB()!.totalObjective100.toFixed(2)} →{' '}
                          {optB()!.totalObjective100.toFixed(2)}{' '}
                          <span class="delta-pos">
                            (+{(optB()!.totalObjective100 - initB()!.totalObjective100).toFixed(2)})
                          </span>
                        </strong>
                      </div>
                      <div class={styles.gradKpi}>
                        <span class="eyebrow">5-Axis KL Penalty</span>
                        <strong class="mono">
                          {initB()!.klPenaltyTotal.toFixed(2)} → {optB()!.klPenaltyTotal.toFixed(2)}{' '}
                          <span class="delta-pos">
                            (-
                            {Math.round(
                              ((initB()!.klPenaltyTotal - optB()!.klPenaltyTotal) /
                                Math.max(0.0001, initB()!.klPenaltyTotal)) *
                                100,
                            )}
                            %)
                          </span>
                        </strong>
                      </div>
                      <div class={styles.gradKpi}>
                        <span class="eyebrow">Stem Collisions</span>
                        <strong class="mono">
                          {initB()!.collisionPenaltyTotal.toFixed(2)} →{' '}
                          {optB()!.collisionPenaltyTotal.toFixed(2)}
                        </strong>
                      </div>
                      <div class={styles.gradKpi}>
                        <span class="eyebrow">Inhabitable Human Winners</span>
                        <strong class="mono">
                          {writersRoomSummary()?.inhabitableHumanWinnersOutOf32 ?? 32} /{' '}
                          {writersRoomSummary()?.queuedCardsProcessed ?? 32}
                        </strong>
                      </div>
                      <div class={styles.gradKpi}>
                        <span class="eyebrow">Min Finalist Clearance</span>
                        <strong class="mono">
                          {(writersRoomSummary()?.minFinalistClearanceMm ?? 2.34).toFixed(2)}mm
                        </strong>
                      </div>
                    </div>

                    <section class={`plate ${styles.tblScroll}`}>
                      <div class={styles.gradHead}>
                        <h2 class={styles.gradTitle}>
                          #01 · 5-Axis Portfolio Calibration (KL Divergence Before → After)
                        </h2>
                      </div>
                      <table class="ledger">
                        <thead>
                          <tr>
                            <th>Axis</th>
                            <th class="num">KL Before</th>
                            <th class="num">KL After</th>
                            <th class="num">Reduction</th>
                            <th>Top Categories (After vs Target Prior)</th>
                          </tr>
                        </thead>
                        <tbody>
                          <For each={klAxes()}>
                            {(axis) => {
                              const kl0 = () => initB()!.klByAxis[axis] ?? 0;
                              const kl1 = () => optB()!.klByAxis[axis] ?? 0;
                              const pct = () =>
                                kl0() > 0 ? Math.round(((kl0() - kl1()) / kl0()) * 100) : 0;
                              const summary = () => {
                                const distAfter = optB()!.empiricalDistributions?.[axis] ?? {};
                                const prior = sg().priors?.[axis] ?? {};
                                return Object.entries(distAfter)
                                  .toSorted((a, b) => b[1] - a[1])
                                  .slice(0, 4)
                                  .map(
                                    ([cat, share]) =>
                                      `${formatSlug(cat)} ${(share * 100).toFixed(0)}% (prior ${((prior[cat] ?? 0) * 100).toFixed(0)}%)`,
                                  )
                                  .join(' · ');
                              };
                              return (
                                <tr>
                                  <td>
                                    <strong>{formatSlug(axis)}</strong>
                                  </td>
                                  <td class="num mono">{kl0().toFixed(4)}</td>
                                  <td class="num mono">
                                    <strong>{kl1().toFixed(4)}</strong>
                                  </td>
                                  <td class="num mono">
                                    <span class="delta-pos">-{pct()}%</span>
                                  </td>
                                  <td class={`mono ${styles.catSummary}`}>{summary()}</td>
                                </tr>
                              );
                            }}
                          </For>
                        </tbody>
                      </table>
                    </section>
                  </Show>

                  <Show when={frontier().length > 0}>
                    <section class={`plate ${styles.tblScroll}`}>
                      <div class={styles.gradHead}>
                        <h2 class={styles.gradTitle}>
                          #02 · Induced Next-Wave Frontier (Top 15 Residual Cards After Wave 1)
                        </h2>
                      </div>
                      <table class="ledger">
                        <thead>
                          <tr>
                            <th class="num">#</th>
                            <th>Card</th>
                            <th>Current Role</th>
                            <th>Powers</th>
                            <th class="num">ΔJ Before</th>
                            <th class="num">ΔJ After</th>
                            <th class="num">Shift</th>
                            <th>Reason for Shift</th>
                          </tr>
                        </thead>
                        <tbody>
                          <For each={frontier()}>
                            {(row, idx) => (
                              <tr
                                class={styles.rowLink}
                                onClick={() => inspectCardFromFrontier(row.cardId)}
                              >
                                <td class="num mono">{idx() + 1}</td>
                                <td class={`mono ${styles.nowrap}`}>
                                  <strong>{row.cardId}</strong>
                                </td>
                                <td>
                                  <strong>{row.flatName}</strong>
                                </td>
                                <td>
                                  <span class={styles.powsInline}>
                                    <For each={row.powers}>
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
                                <td class="num mono">
                                  {row.marginalDeckContributionBeforePts.toFixed(1)}
                                </td>
                                <td class="num mono">
                                  <strong>{row.marginalDeckContributionAfterPts.toFixed(1)}</strong>
                                </td>
                                <td class="num mono">
                                  {row.shiftPts >= 0 ? '+' : ''}
                                  {row.shiftPts.toFixed(1)}
                                </td>
                                <td class={styles.reasonCell}>{row.reasonForShift}</td>
                              </tr>
                            )}
                          </For>
                        </tbody>
                      </table>
                    </section>
                  </Show>
                </section>
              );
            }}
          </Match>

          <Match when={viewMode() === 'table'}>
            <section class={`plate ${styles.tblScroll}`}>
              <table class="ledger">
                <thead>
                  <tr>
                    <th class="num">#</th>
                    <th>ID</th>
                    <th>Active Role Copy</th>
                    <th>Powers</th>
                    <th>Tier</th>
                    <th class="num">Comp</th>
                    <th class="num">Grok</th>
                    <th class="num">Fable</th>
                    <th class="num">Astra</th>
                    <th class="num">Carbon</th>
                    <th class="num">Dec2</th>
                    <th class="num">Punch</th>
                    <th class="num">Appeal</th>
                    <th class="num">Votes</th>
                    <th class="num">Clr</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={filtered()}>
                    {(r) => {
                      const currentOpt = () => activeOption(r);
                      return (
                        <tr>
                          <td class="num mono">{baselineRankMap().get(r.id) ?? r.deckRank}</td>
                          <td class="mono">{r.id}</td>
                          <td>
                            <strong>{activeText(r).replaceAll('\n', ' ')}</strong>
                          </td>
                          <td>
                            <span class={styles.powsInline}>
                              <For each={r.powers}>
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
                          <td class="mono">{TIER_LABEL[r.tier] ?? r.tier}</td>
                          <td class="num">
                            <strong>
                              {(currentOpt()?.composite100 ?? r.deckComposite100).toFixed(1)}
                            </strong>
                          </td>
                          <td class="num">
                            {(currentOpt()?.raw10?.grok ?? r.raw10.grok).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.raw10?.fable ?? r.raw10.fable).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.raw10?.astra ?? r.raw10.astra).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.raw10?.carbon ?? r.raw10.carbon).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.raw10?.decision2 ?? r.raw10.decision2).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.meanPunch10 ?? r.meanPunch10).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.meanAppeal10 ?? r.meanAppeal10).toFixed(1)}
                          </td>
                          <td class="num">{r.iterateVotesOutOf4}/4</td>
                          <td class="num">
                            {(currentOpt()?.minClearanceMm ?? r.minClearanceMm).toFixed(2)}mm
                          </td>
                        </tr>
                      );
                    }}
                  </For>
                </tbody>
              </table>
            </section>
          </Match>

          <Match when={viewMode() === 'grid'}>
            <div class={styles.roleGrid}>
              <For each={filtered()}>
                {(r) => {
                  const wr = () => cardOptionsEntry(r.id);
                  const allSortedOpts = createMemo(() => {
                    const entry = wr();
                    if (!entry) return [] as { opt: WritersRoomOption; displayRank: number }[];
                    const seen = new Set<number>();
                    const merged: WritersRoomOption[] = [];
                    for (const opt of [...entry.options, ...(entry.priorOptions ?? [])]) {
                      if (seen.has(opt.optionNumber)) continue;
                      seen.add(opt.optionNumber);
                      merged.push(opt);
                    }
                    merged.sort(
                      (a, b) =>
                        (b.composite100 ?? r.deckComposite100) -
                          (a.composite100 ?? r.deckComposite100) || a.optionNumber - b.optionNumber,
                    );
                    return merged.map((opt, idx) => ({ opt, displayRank: idx + 1 }));
                  });
                  const topSix = () => allSortedOpts().slice(0, 6);
                  const additional = () => allSortedOpts().slice(6);
                  const isAdditionalOpen = () => Boolean(priorFoldOpen()[r.id]);
                  const currentOpt = () => activeOption(r);
                  const selectedOpt = () => currentOpt()?.optionNumber ?? chosenOption()[r.id] ?? 1;
                  const selectedAdditionalItem = () =>
                    additional().find((item) => item.opt.optionNumber === selectedOpt()) ?? null;
                  const OptionRow = (props: {
                    item: { opt: WritersRoomOption; displayRank: number };
                    isAdditional?: boolean;
                  }) => (
                    <button
                      type="button"
                      class={cx(
                        styles.optBtn,
                        props.isAdditional && styles.optBtnPrior,
                        selectedOpt() === props.item.opt.optionNumber && styles.isSel,
                      )}
                      onClick={() => selectOption(r, props.item.opt)}
                    >
                      <span class={`mono ${styles.optNum}`}>#{props.item.displayRank}</span>
                      <span class={styles.optCopy}>
                        <span class={styles.optTitleLine}>
                          <strong>{props.item.opt.flatName}</strong>
                          <Show when={props.item.opt.isOriginal}>
                            <span class={`${styles.optOrigPill} mono`}>Original</span>
                          </Show>
                          <Show when={props.item.opt.isCoordinateAscentOptimal}>
                            <span class={`${styles.optPill} mono`}>Optimal</span>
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
                            {(props.item.opt.composite100 ?? r.deckComposite100).toFixed(1)} ·{' '}
                            {(props.item.opt.minClearanceMm ?? r.minClearanceMm).toFixed(2)}mm
                          </span>
                        </Show>
                      </span>
                    </button>
                  );
                  const liveText = () => activeText(r);
                  const queued = () => isQueued(r);
                  const activeRaw = () => {
                    const opt = currentOpt();
                    return {
                      grok: opt?.raw10?.grok ?? r.raw10.grok,
                      fable: opt?.raw10?.fable ?? r.raw10.fable,
                      astra: opt?.raw10?.astra ?? r.raw10.astra,
                      carbon: opt?.raw10?.carbon ?? r.raw10.carbon,
                      decision2: opt?.raw10?.decision2 ?? r.raw10.decision2,
                    };
                  };
                  const activePunch = () => currentOpt()?.meanPunch10 ?? r.meanPunch10;
                  const activeAppeal = () => currentOpt()?.meanAppeal10 ?? r.meanAppeal10;
                  const activeComp = () => currentOpt()?.composite100 ?? r.deckComposite100;
                  const activeClr = () => currentOpt()?.minClearanceMm ?? r.minClearanceMm;
                  const activeDelta = () => {
                    const opt = currentOpt();
                    return opt && !opt.isOriginal ? opt.deltaVsOriginal100 : undefined;
                  };
                  const activeNotes = () => currentOpt()?.notes ?? r.notes;
                  const isEvaluating = () => Boolean(evaluatingByCard()[r.id]);
                  const evalError = () => evalErrorByCard()[r.id] ?? null;
                  const hasModifiedText = () => {
                    const cp = customPrint();
                    if (!Object.hasOwn(cp, r.id) || cp[r.id] === undefined) return false;
                    const trimmed = liveText().trim();
                    if (!trimmed) return false;
                    const baselinePrint = (currentOpt()?.printName ?? r.printName).trim();
                    return trimmed !== baselinePrint;
                  };
                  const canEvaluate = () => !isEvaluating() && hasModifiedText();

                  return (
                    <article class={cx('plate', styles.roleCard, queued() && styles.isQueued)}>
                      <header class={styles.rcHead}>
                        <div class={styles.rcIdRow}>
                          <span class={`mono ${styles.rcRank}`}>
                            #{baselineRankMap().get(r.id) ?? r.deckRank}
                          </span>
                          <span class={`mono ${styles.rcId}`}>{r.id}</span>
                          <span class="mark-tag">{TIER_LABEL[r.tier] ?? r.tier}</span>
                          <Show when={isNonHumanOntology(r.ontology)}>
                            <span
                              class={cx(
                                'mark-tag',
                                ONTOLOGY_BADGE[r.ontology ?? '']?.tone === 'select' &&
                                  'mark-tag-select',
                                ONTOLOGY_BADGE[r.ontology ?? '']?.tone === 'caution' &&
                                  'mark-tag-caution',
                              )}
                            >
                              {ONTOLOGY_BADGE[r.ontology ?? '']?.label ?? formatSlug(r.ontology)}
                            </span>
                          </Show>
                          <Show when={r.worldLayer === 'diegetic_labyrinth_lore'}>
                            <span class="mark-tag">Labyrinth Lore</span>
                          </Show>
                          <Show
                            when={
                              Boolean(currentOpt() && !currentOpt()!.isOriginal) ||
                              Object.hasOwn(customPrint(), r.id)
                            }
                          >
                            <span class="mark-tag mark-tag-select">Baseline</span>
                          </Show>
                          <Show when={r.iterateVotesOutOf4 >= 2}>
                            <span class="mark-tag mark-tag-caution">
                              {r.iterateVotesOutOf4}/4 iterate
                            </span>
                          </Show>
                          <Show when={r.wasInInitial18Clinic}>
                            <span class="mark-tag mark-tag-select">clinic 18</span>
                          </Show>
                        </div>
                        <label class={styles.queueToggle}>
                          <input
                            id={`queue-${r.id}`}
                            name={`queue-${r.id}`}
                            type="checkbox"
                            checked={queued()}
                            onChange={() => toggleQueue(r)}
                          />
                          <span>Queue</span>
                        </label>
                      </header>

                      <div class={styles.rcBody}>
                        <div class={styles.rcSvgCol}>
                          <div class={styles.svgFrame}>
                            <CardSvg
                              roleText={liveText()}
                              powers={r.powers}
                              clipId={`role-${r.id}`}
                              microRoundScale={1}
                              corridorFill={CARD_N_CORRIDOR_COLOR}
                            />
                          </div>
                          <div class={`${styles.svgMeta} mono`}>
                            <span>
                              Clr <strong>{activeClr().toFixed(2)}mm</strong>
                            </span>
                            <Show when={r.inhabitableAgency10 !== undefined}>
                              <span>
                                Agy <strong>{r.inhabitableAgency10!.toFixed(1)}</strong>
                              </span>
                            </Show>
                            <span>
                              Comp <strong>{activeComp().toFixed(1)}</strong>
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
                            <div>
                              <span class="eyebrow">Dec2</span>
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

                          <Show when={allSortedOpts().length > 0}>
                            <div class={styles.optPicker}>
                              <span class="eyebrow">
                                {additional().length > 0
                                  ? 'Role Suggestions · Top 6 by Rating'
                                  : 'Role Suggestions'}
                              </span>
                              <div class={styles.optList}>
                                <For each={topSix()}>{(item) => <OptionRow item={item} />}</For>
                              </div>

                              <Show when={additional().length > 0}>
                                <Collapsible.Root
                                  class={styles.priorFold}
                                  open={isAdditionalOpen()}
                                  onOpenChange={(open) =>
                                    setPriorFoldOpen((prev) => ({ ...prev, [r.id]: open }))
                                  }
                                >
                                  <Collapsible.Trigger class={styles.priorTrigger}>
                                    <ChevronRight
                                      size={12}
                                      strokeWidth={1.9}
                                      class={styles.priorChevron}
                                    />
                                    <span>Additional Suggestions ({additional().length})</span>
                                  </Collapsible.Trigger>
                                  <Collapsible.Content class={styles.priorContent}>
                                    <div class={styles.optList}>
                                      <For each={additional()}>
                                        {(item) => <OptionRow item={item} isAdditional />}
                                      </For>
                                    </div>
                                  </Collapsible.Content>
                                </Collapsible.Root>

                                <Show when={!isAdditionalOpen() ? selectedAdditionalItem() : null}>
                                  {(pinned) => (
                                    <div class={styles.pinnedAdditional}>
                                      <OptionRow item={pinned()} />
                                    </div>
                                  )}
                                </Show>
                              </Show>
                            </div>
                          </Show>

                          <div class={styles.editorBox}>
                            <div class={styles.editorHead}>
                              <label for={`copy-${r.id}`} class="eyebrow">
                                Live Card_N Role Hex copy (\n for line breaks)
                              </label>
                              <button
                                type="button"
                                class={cx('btn', styles.evalBtn, canEvaluate() && 'btn-active')}
                                disabled={!canEvaluate()}
                                title="Evaluate across all 5 models and save to this card (Cmd/Ctrl+Enter)"
                                onClick={() => void handleEvaluateCustom(r)}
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
                                  <LoaderCircle size={11} strokeWidth={2} class={styles.spinIcon} />
                                  <span>Evaluating 5 models…</span>
                                </Show>
                              </button>
                            </div>
                            <textarea
                              id={`copy-${r.id}`}
                              name={`copy-${r.id}`}
                              rows={Math.max(1, liveText().split('\n').length)}
                              disabled={isEvaluating()}
                              value={liveText()}
                              onInput={(e) => updateCustomText(r.id, e.currentTarget.value)}
                              onKeyDown={(e) => {
                                if (
                                  (e.metaKey || e.ctrlKey) &&
                                  e.key === 'Enter' &&
                                  canEvaluate()
                                ) {
                                  e.preventDefault();
                                  void handleEvaluateCustom(r);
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
                      </div>
                    </article>
                  );
                }}
              </For>
            </div>
          </Match>
        </Switch>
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
