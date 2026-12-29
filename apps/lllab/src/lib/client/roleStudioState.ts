import { createEffect, createMemo, createSignal, onSettled, type Accessor } from 'solid-js';
import * as v from 'valibot';
import { evaluateRoleDeckHealth, type RoleStudioPayload } from '~/lib/client/api';
import { readStorage } from '~/lib/client/persisted';
import type {
  DeckHealthAudit,
  RoleItem,
  SetGradientStudy,
  WritersRoomCard,
  WritersRoomOption,
} from '~/lib/domain/apiSchemas';
import { nullRecord, ownLookup } from '~/lib/domain/narrow';
import {
  formatCardCount,
  humanCategory,
  normalizeOntologySlug,
  ROLE_DIMENSIONS,
  type LiveDimensionDistributions,
  type RoleDeckHealthPayload,
  type RoleDimensionKey,
} from '~/lib/domain/roleHealth';
import type { BadgeTone } from '~/ui';

export type { DeckHealthAudit, RoleItem, SetGradientStudy, WritersRoomCard, WritersRoomOption };

export type FilterKey = 'all' | 'bottom15' | 'queued' | 'edited' | 'unedited' | 'top_classic';

export type DimensionFilters = Partial<Record<RoleDimensionKey, string>>;

export type SortKey = 'weakest' | 'strongest' | 'grok_low' | 'fable_low' | 'punch_low' | 'id';

export interface BaselineScorePoint {
  comp: number;
  grok: number;
  fable: number;
  punch: number;
}

export const ROLE_EXPLORER_STORAGE_KEY = 'lllab-role-explorer-state-v1';

export const TIER_LABEL: Readonly<Record<string, string>> = {
  top_classic: 'Top classic',
  solid_keeper: 'Solid keeper',
  borderline_polish: 'Borderline',
  consensus_iterate: 'Needs rewrite',
};

const EMPTY_DISTRIBUTIONS: LiveDimensionDistributions = {
  shares: {
    ontology: {},
    worldLayer: {},
    register: {},
    comedicDevice: {},
    humanDomain: {},
  },
  counts: {
    ontology: {},
    worldLayer: {},
    register: {},
    comedicDevice: {},
    humanDomain: {},
  },
};

const ONTOLOGY_BADGE: Readonly<
  Record<string, { readonly label: string; readonly tone: 'select' | 'caution' | 'neutral' }>
> = {
  mythic_creature_or_oddity: { label: 'Oddity', tone: 'select' },
  human_vocational_aspirational: { label: 'Jobs & ambitions', tone: 'neutral' },
  human_relational_persona: { label: 'Relationships & social', tone: 'neutral' },
};

export const FilterKeySchema = v.picklist([
  'all',
  'bottom15',
  'queued',
  'edited',
  'unedited',
  'top_classic',
]);

export const SortKeySchema = v.picklist([
  'weakest',
  'strongest',
  'grok_low',
  'fable_low',
  'punch_low',
  'id',
]);

export const RoleStorageSchema = v.object({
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
  viewMode: v.optional(v.picklist(['grid', 'table'])),
  chosenOption: v.optional(v.record(v.string(), v.number())),
  chosenFlatName: v.optional(v.record(v.string(), v.string())),
  customPrint: v.optional(v.record(v.string(), v.string())),
  queuedMap: v.optional(v.record(v.string(), v.boolean())),
});

const SavedRoleEditsSchema = v.object({
  chosenOption: v.optional(v.record(v.string(), v.number())),
  chosenFlatName: v.optional(v.record(v.string(), v.string())),
  customPrint: v.optional(v.record(v.string(), v.string())),
});

export type StoredRoleEdits = v.InferOutput<typeof SavedRoleEditsSchema>;

export const normalizeFlatName = (value: string): string => value.trim().toLowerCase();

export function formatSlug(slug?: string): string {
  if (!slug) return '';
  return slug
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .replaceAll('_', ' ')
    .toLowerCase();
}

export function ontologyBadgeTone(ontology: string | undefined): BadgeTone {
  const tone = ontology ? ownLookup(ONTOLOGY_BADGE, ontology)?.tone : undefined;
  if (tone === 'select') return 'accent';
  if (tone === 'caution') return 'caution';
  return 'neutral';
}

export function ontologyBadgeLabel(ontology: string | undefined): string {
  return (
    (ontology ? ownLookup(ONTOLOGY_BADGE, ontology)?.label : undefined) ?? formatSlug(ontology)
  );
}

export function resolveActiveRoleOption(
  roleId: string,
  entry: WritersRoomCard | undefined,
  chosenOption: Readonly<Record<string, number>>,
  chosenFlatName: Readonly<Record<string, string>>,
): WritersRoomOption | null {
  if (!entry) return null;
  const allOpts = [...entry.options, ...(entry.priorOptions ?? [])];
  if (allOpts.length === 0) return null;
  const flat = ownLookup(chosenFlatName, roleId);
  if (flat) {
    const target = normalizeFlatName(flat);
    const byName = allOpts.find((o) => normalizeFlatName(o.flatName) === target);
    if (byName) return byName;
  }
  const optNum = ownLookup(chosenOption, roleId);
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

export function resolveActiveRoleText(
  role: Pick<RoleItem, 'id' | 'printName'>,
  activeOpt: WritersRoomOption | null,
  customPrint: Readonly<Record<string, string>>,
): string {
  const custom = ownLookup(customPrint, role.id);
  if (custom !== undefined) {
    return custom;
  }
  if (activeOpt && !activeOpt.isOriginal) return activeOpt.printName;
  return role.printName;
}

function resolveActiveDimensionValue(
  role: RoleItem,
  activeOpt: WritersRoomOption | null,
  dim: RoleDimensionKey,
): string | undefined {
  const val = activeOpt?.[dim] ?? role[dim];
  return dim === 'ontology' ? normalizeOntologySlug(val) : val;
}

function resolveActiveSecondaryDimensionValue(
  role: RoleItem,
  activeOpt: WritersRoomOption | null,
  dim: RoleDimensionKey,
): string | undefined {
  if (dim !== 'ontology' && dim !== 'worldLayer' && dim !== 'humanDomain') return undefined;
  const secField =
    dim === 'ontology'
      ? 'ontologySecondary'
      : dim === 'worldLayer'
        ? 'worldLayerSecondary'
        : 'humanDomainSecondary';
  const raw = activeOpt
    ? Object.hasOwn(activeOpt, secField)
      ? activeOpt[secField]
      : activeOpt.isOriginal
        ? role[secField]
        : null
    : role[secField];
  if (!raw) return undefined;
  return dim === 'ontology' ? normalizeOntologySlug(raw) : raw;
}

export function resolveActiveDimensionTags(
  role: RoleItem,
  activeOpt: WritersRoomOption | null,
  dim: RoleDimensionKey,
): readonly string[] {
  const primary = resolveActiveDimensionValue(role, activeOpt, dim);
  const secondary = resolveActiveSecondaryDimensionValue(role, activeOpt, dim);
  if (primary && secondary && secondary !== primary) return [primary, secondary];
  if (primary) return [primary];
  if (secondary) return [secondary];
  return [];
}

/**
 * Consistent edited-card check shared across RolesPage and RoleHealthPage:
 * a card counts as edited if a non-original option is selected OR a custom print
 * draft differs from the card's original print copy after trimming whitespace.
 */
export function resolveIsRoleCardEdited(
  role: Pick<RoleItem, 'id' | 'printName'>,
  activeOpt: WritersRoomOption | null,
  customPrint: Readonly<Record<string, string>>,
): boolean {
  if (
    Object.hasOwn(customPrint, role.id) &&
    customPrint[role.id] !== undefined &&
    customPrint[role.id]!.trim() !== role.printName.trim()
  ) {
    return true;
  }
  return Boolean(activeOpt && !activeOpt.isOriginal);
}

export interface UseRoleStudioWorkingSetOptions {
  readonly hydrateOnMount?: boolean;
}

export function useRoleStudioWorkingSet(
  data: Accessor<RoleStudioPayload>,
  options: UseRoleStudioWorkingSetOptions = {},
) {
  const [chosenOption, setChosenOption] = createSignal<Record<string, number>>({});
  const [chosenFlatName, setChosenFlatName] = createSignal<Record<string, string>>({});
  const [customPrint, setCustomPrint] = createSignal<Record<string, string>>({});
  const [editedDeckHealth, setEditedDeckHealth] = createSignal<RoleDeckHealthPayload | null>(null);

  function applyStoredSelections(parsed: StoredRoleEdits | null | undefined) {
    if (!parsed) return;
    if (parsed.chosenOption) setChosenOption(parsed.chosenOption);
    if (parsed.chosenFlatName) setChosenFlatName(parsed.chosenFlatName);
    if (parsed.customPrint) setCustomPrint(parsed.customPrint);
  }

  if (options.hydrateOnMount) {
    onSettled(() => {
      const parsed = readStorage(ROLE_EXPLORER_STORAGE_KEY, v.nullable(SavedRoleEditsSchema), null);
      applyStoredSelections(parsed);
    });
  }

  const roles = createMemo<readonly RoleItem[]>(() => data().audit?.ranked120 ?? []);
  const roleById = createMemo(() => new Map(roles().map((r) => [r.id, r])));
  const writersRoomMap = createMemo(() => {
    const cards = data().writersRoom?.cards ?? [];
    return new Map(cards.map((c) => [c.id, c]));
  });
  const priorClinicMap = createMemo(() => {
    const cards = data().writersRoom?.priorClinicCards ?? [];
    return new Map(cards.map((c) => [c.id, c]));
  });
  const setGradient = createMemo<SetGradientStudy | null>(
    () => data().setGradient ?? data().writersRoom?.setOptimization ?? null,
  );
  const workingBaselineAudit = createMemo<DeckHealthAudit | null>(
    () => data().workingBaselineAudit,
  );

  function cardOptionsEntry(cardId: string): WritersRoomCard | undefined {
    return writersRoomMap().get(cardId) ?? priorClinicMap().get(cardId);
  }

  function activeOption(r: RoleItem): WritersRoomOption | null {
    return resolveActiveRoleOption(r.id, cardOptionsEntry(r.id), chosenOption(), chosenFlatName());
  }

  function activeText(r: RoleItem): string {
    return resolveActiveRoleText(r, activeOption(r), customPrint());
  }

  function activeDimensionValue(r: RoleItem, dim: RoleDimensionKey): string | undefined {
    return resolveActiveDimensionValue(r, activeOption(r), dim);
  }

  function activeSecondaryDimensionValue(r: RoleItem, dim: RoleDimensionKey): string | undefined {
    return resolveActiveSecondaryDimensionValue(r, activeOption(r), dim);
  }

  function activeDimensionTags(r: RoleItem, dim: RoleDimensionKey): readonly string[] {
    return resolveActiveDimensionTags(r, activeOption(r), dim);
  }

  function isCardEdited(r: RoleItem): boolean {
    return resolveIsRoleCardEdited(r, activeOption(r), customPrint());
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

  function applyEvaluatedOption(
    cardId: string,
    customText: string,
    savedOpt: { readonly optionNumber: number; readonly flatName: string },
  ) {
    const currentDraft = ownLookup(customPrint(), cardId);
    const draftMatchesJob =
      currentDraft === undefined ||
      currentDraft.trim().toLowerCase() === customText.trim().toLowerCase();
    if (!draftMatchesJob) return;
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

  const activePriors = createMemo(
    () => workingBaselineAudit()?.priors ?? setGradient()?.priors ?? {},
  );
  const activePriorBands = createMemo(
    () => workingBaselineAudit()?.priorBands ?? setGradient()?.priorBands,
  );

  const hasRoleEdits = createMemo(
    () =>
      Object.keys(chosenOption()).length > 0 ||
      Object.keys(chosenFlatName()).length > 0 ||
      Object.keys(customPrint()).length > 0,
  );

  let healthReqSeq = 0;
  createEffect(
    () => ({
      hasRoles: roles().length > 0,
      hasEdits: hasRoleEdits(),
      writersRoomMtime: data()?.writersRoomMtime ?? null,
      co: chosenOption(),
      cf: chosenFlatName(),
      cp: customPrint(),
    }),
    ({ hasRoles, hasEdits, co, cf, cp }) => {
      if (!hasRoles || !hasEdits) {
        healthReqSeq += 1;
        setEditedDeckHealth(null);
        return undefined;
      }
      if (typeof window === 'undefined') return undefined;
      const seq = ++healthReqSeq;
      const timer = setTimeout(() => {
        void evaluateRoleDeckHealth({
          chosenOption: co,
          chosenFlatName: cf,
          customPrint: cp,
        })
          .then((res) => {
            if (seq === healthReqSeq) {
              setEditedDeckHealth(res);
            }
          })
          .catch(() => {
            // Keep prior health snapshot if daemon recompute fails transiently.
          });
      }, 150);
      return () => clearTimeout(timer);
    },
  );

  const liveDeckHealth = createMemo<RoleDeckHealthPayload | null>(() =>
    hasRoleEdits() ? (editedDeckHealth() ?? data().initialDeckHealth) : data().initialDeckHealth,
  );

  const liveDistributions = createMemo<LiveDimensionDistributions>(
    () => liveDeckHealth()?.distributions ?? EMPTY_DISTRIBUTIONS,
  );

  return {
    roles,
    roleById,
    writersRoomMap,
    priorClinicMap,
    setGradient,
    workingBaselineAudit,
    chosenOption,
    setChosenOption,
    chosenFlatName,
    setChosenFlatName,
    customPrint,
    setCustomPrint,
    applyStoredSelections,
    selectOption,
    applyEvaluatedOption,
    cardOptionsEntry,
    activeOption,
    activeText,
    activeDimensionValue,
    activeSecondaryDimensionValue,
    activeDimensionTags,
    isCardEdited,
    activePriors,
    activePriorBands,
    liveDeckHealth,
    liveDistributions,
  };
}

export function compareRolesBySortKey(
  a: RoleItem,
  b: RoleItem,
  sa: BaselineScorePoint,
  sb: BaselineScorePoint,
  sortKey: SortKey,
): number {
  switch (sortKey) {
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
      const exhaustive: never = sortKey;
      return exhaustive;
    }
  }
}

export function buildRoleDimensionDropdownOptions(
  distCounts: Partial<Record<RoleDimensionKey, Record<string, number>>>,
  priors: Record<string, Record<string, number>>,
): Record<RoleDimensionKey, readonly { value: string; label: string; count: string }[]> {
  const out: Record<RoleDimensionKey, readonly { value: string; label: string; count: string }[]> =
    {
      ontology: [],
      worldLayer: [],
      register: [],
      comedicDevice: [],
      humanDomain: [],
    };
  for (const dim of ROLE_DIMENSIONS) {
    const countsMap = distCounts[dim] ?? {};
    const priorRaw = ownLookup(priors, dim) ?? {};
    const priorNorm = nullRecord<number>();
    for (const [k, val] of Object.entries(priorRaw)) {
      const key = dim === 'ontology' ? (normalizeOntologySlug(k) ?? k) : k;
      priorNorm[key] = (ownLookup(priorNorm, key) ?? 0) + val;
    }
    const keys = new Set([...Object.keys(countsMap), ...Object.keys(priorNorm)]);
    out[dim] = [...keys]
      .map((val) => ({
        value: val,
        label: humanCategory(val),
        rawCount: ownLookup(countsMap, val) ?? 0,
        target: ownLookup(priorNorm, val) ?? 0,
      }))
      .toSorted(
        (a, b) => b.target - a.target || b.rawCount - a.rawCount || a.label.localeCompare(b.label),
      )
      .map(({ value, label, rawCount }) => ({
        value,
        label,
        count: formatCardCount(rawCount),
      }));
  }
  return out;
}

export function buildRoleExportPayload(args: {
  readonly roles: readonly RoleItem[];
  readonly queuedMap: Readonly<Record<string, boolean>>;
  readonly queuedCount: number;
  readonly getActiveText: (role: RoleItem) => string;
  readonly getActiveOption: (role: RoleItem) => WritersRoomOption | null;
  readonly isQueued: (role: RoleItem) => boolean;
}): string {
  const { roles, queuedMap, queuedCount, getActiveText, getActiveOption, isQueued } = args;
  const modified = roles
    .filter((r) => {
      const edited = getActiveText(r) !== r.printName;
      const opt = getActiveOption(r);
      return edited || Boolean(opt && !opt.isOriginal) || Object.hasOwn(queuedMap, r.id);
    })
    .map((r) => {
      const opt = getActiveOption(r);
      return {
        id: r.id,
        deckRank: r.deckRank,
        powers: r.powers,
        originalPrintName: r.printName,
        selectedOptionNumber: opt?.optionNumber ?? 1,
        selectedPrintName: getActiveText(r),
        ...(opt?.isPriorSuggestion
          ? { isPriorSuggestion: true, priorSourceLabel: opt.priorSourceLabel }
          : {}),
        ...(opt?.isUserCustom ? { isUserCustom: true } : {}),
        queuedForPunchUp: isQueued(r),
      };
    });
  return JSON.stringify(
    {
      exportedAt: new Date().toISOString(),
      totalRoles: roles.length,
      queuedCount,
      modifiedCount: modified.length,
      changes: modified,
    },
    null,
    2,
  );
}
