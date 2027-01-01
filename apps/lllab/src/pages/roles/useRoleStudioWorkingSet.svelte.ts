import { untrack } from 'svelte';
import * as v from 'valibot';
import { evaluateRoleDeckHealth, type RoleStudioPayload } from '~/lib/client/api';
import { readStorage } from '~/lib/client/persisted';
import {
  normalizeFlatName,
  resolveActiveDimensionTags,
  resolveActiveRoleOption,
  resolveActiveRoleText,
  resolveIsRoleCardEdited,
  ROLE_EXPLORER_STORAGE_KEY,
  type DeckHealthAudit,
  type RoleItem,
  type SetGradientStudy,
  type StoredRoleEdits,
  type WritersRoomCard,
  type WritersRoomOption,
} from '~/lib/client/roleStudioState';
import { ownLookup } from '~/lib/domain/narrow';
import {
  normalizeOntologySlug,
  type CategoryCredibleBand,
  type LiveDimensionDistributions,
  type RoleDeckHealthPayload,
  type RoleDimensionKey,
} from '~/lib/domain/roleHealth';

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

const SavedRoleEditsSchema = v.object({
  chosenOption: v.optional(v.record(v.string(), v.number())),
  chosenFlatName: v.optional(v.record(v.string(), v.string())),
  customPrint: v.optional(v.record(v.string(), v.string())),
});

export interface RoleStudioWorkingSet {
  readonly roles: readonly RoleItem[];
  readonly roleById: ReadonlyMap<string, RoleItem>;
  readonly setGradient: SetGradientStudy | null;
  readonly workingBaselineAudit: DeckHealthAudit | null;
  readonly chosenOption: Readonly<Record<string, number>>;
  readonly chosenFlatName: Readonly<Record<string, string>>;
  readonly customPrint: Readonly<Record<string, string>>;
  readonly activePriors: Record<string, Record<string, number>>;
  readonly activePriorBands: Record<string, Record<string, CategoryCredibleBand>> | undefined;
  readonly liveDeckHealth: RoleDeckHealthPayload | null;
  readonly liveDistributions: LiveDimensionDistributions;
  applyStoredSelections(parsed: StoredRoleEdits | null | undefined): void;
  setCustomPrintValue(roleId: string, val: string): void;
  selectOption(role: RoleItem, opt: WritersRoomOption): void;
  applyEvaluatedOption(
    cardId: string,
    customText: string,
    savedOpt: { readonly optionNumber: number; readonly flatName: string },
  ): void;
  cardOptionsEntry(cardId: string): WritersRoomCard | undefined;
  activeOption(r: RoleItem): WritersRoomOption | null;
  activeText(r: RoleItem): string;
  activeDimensionValue(r: RoleItem, dim: RoleDimensionKey): string | undefined;
  activeDimensionTags(r: RoleItem, dim: RoleDimensionKey): readonly string[];
  isCardEdited(r: RoleItem): boolean;
}

export interface UseRoleStudioWorkingSetOptions {
  readonly hydrateOnMount?: boolean;
}

export function useRoleStudioWorkingSet(
  getData: () => RoleStudioPayload | undefined,
  options: UseRoleStudioWorkingSetOptions = {},
): RoleStudioWorkingSet {
  let chosenOption = $state.raw<Record<string, number>>({});
  let chosenFlatName = $state.raw<Record<string, string>>({});
  let customPrint = $state.raw<Record<string, string>>({});
  let editedDeckHealth = $state.raw<RoleDeckHealthPayload | null>(null);

  function applyStoredSelections(parsed: StoredRoleEdits | null | undefined): void {
    if (!parsed) return;
    if (parsed.chosenOption) chosenOption = parsed.chosenOption;
    if (parsed.chosenFlatName) chosenFlatName = parsed.chosenFlatName;
    if (parsed.customPrint) customPrint = parsed.customPrint;
  }

  let didHydrate = false;
  $effect(() => {
    if (!options.hydrateOnMount || didHydrate || typeof window === 'undefined') return;
    didHydrate = true;
    untrack(() => {
      const parsed = readStorage(ROLE_EXPLORER_STORAGE_KEY, v.nullable(SavedRoleEditsSchema), null);
      applyStoredSelections(parsed);
    });
  });

  const roles = $derived<readonly RoleItem[]>(getData()?.audit?.ranked120 ?? []);
  const roleById = $derived(new Map(roles.map((r) => [r.id, r])));
  const writersRoomMap = $derived(
    new Map((getData()?.writersRoom?.cards ?? []).map((c) => [c.id, c])),
  );
  const priorClinicMap = $derived(
    new Map((getData()?.writersRoom?.priorClinicCards ?? []).map((c) => [c.id, c])),
  );
  const setGradient = $derived<SetGradientStudy | null>(
    getData()?.setGradient ?? getData()?.writersRoom?.setOptimization ?? null,
  );
  const workingBaselineAudit = $derived<DeckHealthAudit | null>(
    getData()?.workingBaselineAudit ?? null,
  );

  function cardOptionsEntry(cardId: string): WritersRoomCard | undefined {
    return writersRoomMap.get(cardId) ?? priorClinicMap.get(cardId);
  }

  function activeOption(r: RoleItem): WritersRoomOption | null {
    return resolveActiveRoleOption(r.id, cardOptionsEntry(r.id), chosenOption, chosenFlatName);
  }

  function activeText(r: RoleItem): string {
    return resolveActiveRoleText(r, activeOption(r), customPrint);
  }

  function activeDimensionValue(r: RoleItem, dim: RoleDimensionKey): string | undefined {
    const opt = activeOption(r);
    const val = opt?.[dim] ?? r[dim];
    return dim === 'ontology' ? normalizeOntologySlug(val) : val;
  }

  function activeDimensionTags(r: RoleItem, dim: RoleDimensionKey): readonly string[] {
    return resolveActiveDimensionTags(r, activeOption(r), dim);
  }

  function isCardEdited(r: RoleItem): boolean {
    return resolveIsRoleCardEdited(r, activeOption(r), customPrint);
  }

  function setCustomPrintValue(roleId: string, val: string): void {
    customPrint = { ...customPrint, [roleId]: val };
  }

  function selectOption(role: RoleItem, opt: WritersRoomOption): void {
    chosenOption = { ...chosenOption, [role.id]: opt.optionNumber };
    chosenFlatName = { ...chosenFlatName, [role.id]: normalizeFlatName(opt.flatName) };
    if (Object.hasOwn(customPrint, role.id)) {
      const next = { ...customPrint };
      delete next[role.id];
      customPrint = next;
    }
  }

  function applyEvaluatedOption(
    cardId: string,
    customText: string,
    savedOpt: { readonly optionNumber: number; readonly flatName: string },
  ): void {
    const currentDraft = ownLookup(customPrint, cardId);
    const draftMatchesJob =
      currentDraft === undefined ||
      currentDraft.trim().toLowerCase() === customText.trim().toLowerCase();
    if (!draftMatchesJob) return;
    chosenOption = { ...chosenOption, [cardId]: savedOpt.optionNumber };
    chosenFlatName = { ...chosenFlatName, [cardId]: normalizeFlatName(savedOpt.flatName) };
    if (Object.hasOwn(customPrint, cardId)) {
      const next = { ...customPrint };
      delete next[cardId];
      customPrint = next;
    }
  }

  const activePriors = $derived<Record<string, Record<string, number>>>(
    workingBaselineAudit?.priors ?? setGradient?.priors ?? {},
  );
  const activePriorBands = $derived(workingBaselineAudit?.priorBands ?? setGradient?.priorBands);

  const hasRoleEdits = $derived(
    Object.keys(chosenOption).length > 0 ||
      Object.keys(chosenFlatName).length > 0 ||
      Object.keys(customPrint).length > 0,
  );

  let healthReqSeq = 0;
  let lastHealthMtime: number | string | null = null;
  $effect(() => {
    const hasRoles = roles.length > 0;
    const hasEdits = hasRoleEdits;
    const writersRoomMtime = getData()?.writersRoomMtime ?? null;
    const co = chosenOption;
    const cf = chosenFlatName;
    const cp = customPrint;
    if (!hasRoles || !hasEdits) {
      healthReqSeq += 1;
      lastHealthMtime = writersRoomMtime;
      untrack(() => {
        editedDeckHealth = null;
      });
      return undefined;
    }
    if (typeof window === 'undefined') return undefined;
    lastHealthMtime = writersRoomMtime;
    const seq = ++healthReqSeq;
    const timer = setTimeout(() => {
      void evaluateRoleDeckHealth({
        chosenOption: co,
        chosenFlatName: cf,
        customPrint: cp,
      })
        .then((res) => {
          if (seq === healthReqSeq && lastHealthMtime === writersRoomMtime) {
            editedDeckHealth = res;
          }
        })
        .catch(() => {
          // Keep prior health snapshot if daemon recompute fails transiently.
        });
    }, 150);
    return () => clearTimeout(timer);
  });

  const liveDeckHealth = $derived<RoleDeckHealthPayload | null>(
    hasRoleEdits
      ? (editedDeckHealth ?? getData()?.initialDeckHealth ?? null)
      : (getData()?.initialDeckHealth ?? null),
  );
  const liveDistributions = $derived<LiveDimensionDistributions>(
    liveDeckHealth?.distributions ?? EMPTY_DISTRIBUTIONS,
  );

  return {
    get roles() {
      return roles;
    },
    get roleById() {
      return roleById;
    },
    get setGradient() {
      return setGradient;
    },
    get workingBaselineAudit() {
      return workingBaselineAudit;
    },
    get chosenOption() {
      return chosenOption;
    },
    get chosenFlatName() {
      return chosenFlatName;
    },
    get customPrint() {
      return customPrint;
    },
    get activePriors() {
      return activePriors;
    },
    get activePriorBands() {
      return activePriorBands;
    },
    get liveDeckHealth() {
      return liveDeckHealth;
    },
    get liveDistributions() {
      return liveDistributions;
    },
    applyStoredSelections,
    setCustomPrintValue,
    selectOption,
    applyEvaluatedOption,
    cardOptionsEntry,
    activeOption,
    activeText,
    activeDimensionValue,
    activeDimensionTags,
    isCardEdited,
  };
}
