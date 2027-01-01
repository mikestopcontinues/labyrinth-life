import type { WireSoloAction, WireSoloState } from '@lablife/contract';
import {
  coordKey,
  DEFAULT_SOLO_MODEL_SLOT,
  hasSoloModelSlot,
  loadSoloModelSlot,
  SOLO_MODE_PRESETS,
  SoloSessionClient,
  tilePosEqual,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type HexCoord,
  type SoloPresetId,
  type TilePos,
} from '@lablife/engine';
import { untrack } from 'svelte';
import * as v from 'valibot';
import { toEdgeIdx } from '../search';
import {
  buildSoloBoardEntities,
  buildSoloHudSummary,
  computeSoloPlacementCoords,
  computeSoloTargetableKeys,
  computeSoloTileHighlights,
  toSoloBoardViewState,
  toSoloHandPlayerView,
  toSoloHistoryViewState,
} from './soloAdapters';
import {
  computeSoloDeviancePairs,
  findSoloDevianceMatch,
  formatSoloHintLabel,
  getSoloPhilosophySlots,
} from './soloPowerHelpers';
import {
  computeSoloBoardCardRots,
  computeSoloPlacementPreviews,
  resolveSoloStagedOverlay,
} from './soloStaging';
import { cycleRotation, preserveOrFirstRotation } from './stagingHelpers';

const modelsListSchema = v.object({
  models: v.optional(v.array(v.object({ id: v.optional(v.string()) }))),
});

let inFlightSoloModelLoad: Promise<boolean> | null = null;

const tryLoadSoloModelBytes = async (): Promise<boolean> => {
  try {
    const listRes = await fetch('/api/models');
    if (!listRes.ok) return false;
    const parsed = v.safeParse(modelsListSchema, await listRes.json());
    if (!parsed.success) return false;
    const listed = parsed.output.models?.some((m) => m.id === DEFAULT_SOLO_MODEL_SLOT) ?? false;
    if (!listed) return false;
    const binRes = await fetch(`/api/models/${DEFAULT_SOLO_MODEL_SLOT}`);
    if (!binRes.ok) return false;
    const bytes = new Uint8Array(await binRes.arrayBuffer());
    try {
      loadSoloModelSlot(DEFAULT_SOLO_MODEL_SLOT, bytes);
      return hasSoloModelSlot(DEFAULT_SOLO_MODEL_SLOT);
    } catch (loadErr: unknown) {
      console.warn(
        `Failed to load solo model '${DEFAULT_SOLO_MODEL_SLOT}', falling back to ismcts32:`,
        loadErr,
      );
      return false;
    }
  } catch {
    return false;
  }
};

const ensureSoloModelLoaded = (): Promise<boolean> => {
  if (hasSoloModelSlot(DEFAULT_SOLO_MODEL_SLOT)) return Promise.resolve(true);
  if (inFlightSoloModelLoad !== null) return inFlightSoloModelLoad;
  const loadPromise = tryLoadSoloModelBytes().finally(() => {
    if (inFlightSoloModelLoad === loadPromise) {
      inFlightSoloModelLoad = null;
    }
  });
  inFlightSoloModelLoad = loadPromise;
  return loadPromise;
};

export interface UseSoloSessionOptions {
  readonly presetId: () => SoloPresetId;
  readonly seed: () => string;
}

export function useSoloSession(options: UseSoloSessionOptions) {
  let client: SoloSessionClient | null = null;
  let disposed = false;
  let hintReqSeq = 0;

  let currentSolo = $state.raw<WireSoloState | null>(null);
  let legalActions = $state.raw<readonly WireSoloAction[]>([]);
  let errorMsg = $state<string | null>(null);
  let hintLabel = $state<string | null>(null);
  let hintEngine = $state<'az' | 'ismcts32' | null>(null);
  let hintLoading = $state(false);
  let savedReplayId = $state<string | null>(null);
  let sessionEpoch = $state(0);
  let rewindEpoch = $state(0);

  let rawSelectedHandId = $state<number | null>(null);
  let rawPhilosophySlot = $state<number | null>(null);
  let selectedSlot = $state.raw<HexCoord | null>(null);
  let selectedRotation = $state<EdgeIdx>(0);
  let selectedBoardKey1 = $state<CoordKey | null>(null);
  let selectedBoardKey2 = $state<CoordKey | null>(null);
  let rotation2 = $state<EdgeIdx>(0);
  let stealthDraft = $state.raw<{ readonly pos: TilePos; readonly facing: Facing } | null>(null);

  const clearDrafts = () => {
    selectedSlot = null;
    selectedRotation = 0;
    selectedBoardKey1 = null;
    selectedBoardKey2 = null;
    rotation2 = 0;
    stealthDraft = null;
    errorMsg = null;
  };

  const syncFromClient = (c: SoloSessionClient) => {
    const stRes = c.getState();
    if (!stRes.ok) {
      errorMsg = stRes.error.message;
      return;
    }
    currentSolo = stRes.value;
    const actsRes = c.legalActions();
    legalActions = actsRes.ok ? actsRes.value : [];
  };

  const boot = (presetId: SoloPresetId, seed: string) => {
    hintReqSeq += 1;
    sessionEpoch += 1;
    hintLoading = false;
    client?.dispose();
    client = null;
    clearDrafts();
    rawSelectedHandId = null;
    rawPhilosophySlot = null;
    hintLabel = null;
    hintEngine = null;
    savedReplayId = null;
    const created = SoloSessionClient.create(presetId, seed);
    if (!created.ok) {
      currentSolo = null;
      legalActions = [];
      errorMsg = created.error.message;
      return;
    }
    client = created.value;
    syncFromClient(client);
  };

  $effect(() => {
    const presetId = options.presetId();
    const seed = options.seed();
    untrack(() => boot(presetId, seed));
  });

  $effect(() => () => {
    disposed = true;
    hintReqSeq += 1;
    client?.dispose();
    client = null;
  });

  const dispatch = (action: WireSoloAction): boolean => {
    if (!client) return false;
    hintReqSeq += 1;
    hintLoading = false;
    errorMsg = null;
    hintLabel = null;
    hintEngine = null;
    const res = client.applyAction(action);
    if (!res.ok) {
      errorMsg = res.error.message;
      return false;
    }
    clearDrafts();
    rawPhilosophySlot = null;
    savedReplayId = null;
    syncFromClient(client);
    return true;
  };

  const handleUndo = () => {
    if (!client) return;
    const count = client.actionCount();
    if (count <= 0) return;
    hintReqSeq += 1;
    hintLoading = false;
    const res = client.rewindTo(count - 1);
    if (!res.ok) {
      errorMsg = res.error.message;
      return;
    }
    clearDrafts();
    rawPhilosophySlot = null;
    savedReplayId = null;
    hintLabel = null;
    hintEngine = null;
    rewindEpoch += 1;
    syncFromClient(client);
  };

  const handleRestart = () => {
    boot(options.presetId(), options.seed());
  };

  const handleExportReplay = () => {
    if (!client) return;
    const rep = client.toReplayJson();
    if (!rep.ok) {
      errorMsg = rep.error.message;
      return;
    }
    const blob = new Blob([rep.value], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `labyrinth-solo-${options.presetId()}-${options.seed()}.json`;
    a.click();
    window.setTimeout(() => URL.revokeObjectURL(url), 1_000);
  };

  const getReplayJson = (): string => {
    if (!client) return '{}';
    const rep = client.toReplayJson();
    return rep.ok ? rep.value : '{}';
  };

  const handleRequestHint = async () => {
    if (!client || hintLoading) return;
    const st = currentSolo;
    if (!st || st.phase.kind === 'game-over') return;
    const reqId = (hintReqSeq += 1);
    const activeClient = client;
    const startActionCount = activeClient.actionCount();
    hintLoading = true;
    errorMsg = null;
    const preset = SOLO_MODE_PRESETS.find((p) => p.id === options.presetId());
    const wantsAz =
      preset?.recommendedHintEngine === 'az' || preset?.recommendedHintEngine === 'alphazero';
    try {
      if (wantsAz && !hasSoloModelSlot(DEFAULT_SOLO_MODEL_SLOT)) {
        await ensureSoloModelLoaded();
      }
      if (
        disposed ||
        reqId !== hintReqSeq ||
        client !== activeClient ||
        activeClient.actionCount() !== startActionCount ||
        currentSolo?.phase.kind === 'game-over'
      ) {
        return;
      }
      const useAz = wantsAz && hasSoloModelSlot(DEFAULT_SOLO_MODEL_SLOT);
      const engineKind = useAz ? 'az' : 'ismcts32';
      const res = activeClient.chooseHintAction(
        engineKind,
        `hint-${options.seed()}-${String(startActionCount)}`,
        useAz ? 16 : 32,
        DEFAULT_SOLO_MODEL_SLOT,
      );
      if (disposed || reqId !== hintReqSeq || client !== activeClient) return;
      if (!res.ok) {
        errorMsg = res.error.message;
        return;
      }
      hintEngine = engineKind;
      hintLabel = formatSoloHintLabel(res.value);
    } finally {
      if (!disposed && reqId === hintReqSeq) hintLoading = false;
    }
  };

  const selectedHandCardId = $derived.by<number | null>(() => {
    const st = currentSolo;
    if (!st) return null;
    const raw = rawSelectedHandId;
    if (raw !== null && st.hand.includes(raw)) return raw;
    if (
      st.phase.kind === 'play-card' ||
      st.phase.kind === 'choose-turn-order' ||
      (st.phase.kind === 'resolve-power' &&
        (st.phase.power === 'lust' || st.phase.power === 'creativity'))
    ) {
      return st.hand[0] ?? null;
    }
    return null;
  });

  const philosophySlots = $derived(getSoloPhilosophySlots(legalActions));
  const selectedPhilosophySlot = $derived.by<number>(() => {
    const raw = rawPhilosophySlot;
    if (raw !== null && philosophySlots.includes(raw)) return raw;
    return philosophySlots[0] ?? 0;
  });

  const selectedBoardCoord1 = $derived.by<HexCoord | null>(() => {
    const k = selectedBoardKey1;
    const st = currentSolo;
    return k && st?.board[k] ? st.board[k].coord : null;
  });

  const placementInfo = $derived(
    computeSoloPlacementCoords(legalActions, selectedHandCardId, selectedBoardCoord1),
  );

  const deviancePairs = $derived(
    computeSoloDeviancePairs(legalActions, selectedBoardKey1, selectedBoardKey2),
  );

  const stagedBoardCardRots = $derived(
    computeSoloBoardCardRots(currentSolo, legalActions, selectedBoardKey1, selectedHandCardId),
  );

  const targetableBoardKeys = $derived(
    computeSoloTargetableKeys(legalActions, selectedBoardKey1, selectedHandCardId),
  );

  const selectedBoardKeys = $derived.by<ReadonlySet<CoordKey>>(() => {
    const s = new Set<CoordKey>();
    if (selectedBoardKey1) s.add(selectedBoardKey1);
    if (selectedBoardKey2) s.add(selectedBoardKey2);
    return s;
  });

  const dimmedBoardKeys = $derived.by<ReadonlySet<CoordKey>>(() => {
    const s = new Set<CoordKey>();
    const st = currentSolo;
    if (!st || st.phase.kind !== 'resolve-power') return s;
    const p = st.phase.power;
    if ((p === 'logic' || p === 'creativity') && selectedBoardKey1) s.add(selectedBoardKey1);
    else if (p === 'brawn' && selectedBoardKey1 && selectedSlot) s.add(selectedBoardKey1);
    else if (p === 'deviance' && selectedBoardKey1 && selectedBoardKey2) {
      s.add(selectedBoardKey1);
      s.add(selectedBoardKey2);
    }
    return s;
  });

  const placementPreviews = $derived(
    computeSoloPlacementPreviews({
      state: currentSolo,
      selectedSlot,
      selectedHandCardId,
      selectedBoardKey1,
      selectedBoardKey2,
      selectedRotation,
      rotation2,
      deviancePairs,
    }),
  );

  const handleSelectSlot = (coord: HexCoord) => {
    selectedSlot = coord;
    const rots = placementInfo.validRotationsFor(coord);
    if (rots.length > 0) {
      selectedRotation = preserveOrFirstRotation(rots, selectedRotation);
    }
  };

  const handleSelectStealthDest = (pos: TilePos, facings: readonly Facing[]) => {
    if (facings.length === 0) return;
    const curr = stealthDraft;
    if (curr && tilePosEqual(curr.pos, pos) && facings.length > 1) {
      const idx = facings.indexOf(curr.facing);
      stealthDraft = { pos, facing: facings[(idx + 1) % facings.length] };
      return;
    }
    stealthDraft = { pos, facing: facings.includes('out') ? 'out' : facings[0] };
  };

  const handleSelectHandCard = (cardId: number) => {
    const st = currentSolo;
    if (!st) return;
    if (st.phase.kind === 'choose-luck-discard') {
      dispatch({ type: 'discard-luck-card', cardId });
      return;
    }
    if (st.phase.kind === 'resolve-power' && st.phase.power === 'philosophy') {
      const prefSlot = selectedPhilosophySlot;
      const phil =
        legalActions.find(
          (a): a is Extract<WireSoloAction, { type: 'power-philosophy' }> =>
            a.type === 'power-philosophy' && a.handCardId === cardId && a.slot === prefSlot,
        ) ??
        legalActions.find(
          (a): a is Extract<WireSoloAction, { type: 'power-philosophy' }> =>
            a.type === 'power-philosophy' && a.handCardId === cardId,
        );
      if (phil) dispatch(phil);
      return;
    }
    rawSelectedHandId = cardId;
    if (st.phase.kind === 'resolve-power' && st.phase.power === 'creativity' && selectedBoardKey1) {
      const key = selectedBoardKey1;
      const rots = legalActions
        .filter(
          (a): a is Extract<WireSoloAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && a.handCardId === cardId && coordKey(a.target) === key,
        )
        .map((a) => toEdgeIdx(a.rotation));
      if (rots.length > 0) selectedRotation = preserveOrFirstRotation(rots, selectedRotation);
      else selectedBoardKey1 = null;
      return;
    }
    selectedSlot = null;
  };

  const handleSelectBoardCard = (key: CoordKey) => {
    const st = currentSolo;
    if (!st || st.phase.kind !== 'resolve-power') return;
    const p = st.phase.power;
    const placed = st.board[key];
    if (!placed) return;
    if (p === 'know-how') {
      dispatch({ type: 'power-know-how', coord: placed.coord });
      return;
    }
    if (p === 'logic') {
      selectedBoardKey1 = key;
      const rots = legalActions
        .filter(
          (a): a is Extract<WireSoloAction, { type: 'power-logic' }> =>
            a.type === 'power-logic' && coordKey(a.coord) === key,
        )
        .map((a) => toEdgeIdx(a.rotation));
      if (rots.length > 0) selectedRotation = preserveOrFirstRotation(rots, selectedRotation);
      return;
    }
    if (p === 'brawn') {
      selectedBoardKey1 = key;
      selectedSlot = null;
      return;
    }
    if (p === 'creativity') {
      selectedBoardKey1 = key;
      const handId = selectedHandCardId;
      const rots = legalActions
        .filter(
          (a): a is Extract<WireSoloAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && coordKey(a.target) === key && a.handCardId === handId,
        )
        .map((a) => toEdgeIdx(a.rotation));
      if (rots.length > 0) selectedRotation = preserveOrFirstRotation(rots, selectedRotation);
      return;
    }
    if (p === 'deviance') {
      const k1 = selectedBoardKey1;
      if (!k1 || k1 === key) {
        selectedBoardKey1 = key;
        selectedBoardKey2 = null;
        return;
      }
      const match = findSoloDevianceMatch(legalActions, k1, key);
      if (!match) return;
      const isA = coordKey(match.coordA) === k1;
      selectedBoardKey2 = key;
      selectedRotation = toEdgeIdx(isA ? match.rotationA : match.rotationB);
      rotation2 = toEdgeIdx(isA ? match.rotationB : match.rotationA);
    }
  };

  const rotateDraft = (delta: 1 | -1) => {
    const st = currentSolo;
    if (!st) return;
    if (
      st.phase.kind === 'resolve-power' &&
      (st.phase.power === 'logic' || st.phase.power === 'creativity')
    ) {
      selectedRotation = cycleRotation(stagedBoardCardRots, selectedRotation, delta);
      return;
    }
    const slot = selectedSlot;
    const valid = slot ? placementInfo.validRotationsFor(slot) : [];
    selectedRotation = cycleRotation(valid, selectedRotation, delta);
  };

  const stagedOverlay = $derived(
    resolveSoloStagedOverlay({
      state: currentSolo,
      legalActions,
      selectedSlot,
      selectedHandCardId,
      selectedBoardKey1,
      selectedBoardKey2,
      selectedRotation,
      rotation2,
      stealthDraft,
      validSlotRotations: (c) => placementInfo.validRotationsFor(c),
      stagedBoardCardRots,
      deviancePairs,
      setSelectedRotation: (r) => {
        selectedRotation = r;
      },
      setRotation2: (r) => {
        rotation2 = r;
      },
      onSelectStealthDest: handleSelectStealthDest,
      onDispatch: dispatch,
      onCancel: clearDrafts,
    }),
  );

  const hasRotatableDraft = () => stagedOverlay?.kind === 'card' && stagedOverlay.canRotate;
  const confirmStagedDraft = () => {
    stagedOverlay?.onConfirm();
  };

  const boardViewState = $derived(currentSolo ? toSoloBoardViewState(currentSolo) : null);
  const handView = $derived(currentSolo ? toSoloHandPlayerView(currentSolo) : null);
  const historyView = $derived(currentSolo ? toSoloHistoryViewState(currentSolo) : null);
  const soloEntities = $derived(currentSolo ? buildSoloBoardEntities(currentSolo) : null);
  const hudSummary = $derived(currentSolo ? buildSoloHudSummary(currentSolo) : null);
  const tileHighlights = $derived(
    currentSolo
      ? computeSoloTileHighlights(
          currentSolo,
          legalActions,
          dispatch,
          handleSelectStealthDest,
          boardViewState,
        )
      : [],
  );

  return {
    state: () => currentSolo,
    legalActions: () => legalActions,
    errorMsg: () => errorMsg,
    hintLabel: () => hintLabel,
    hintEngine: () => hintEngine,
    hintLoading: () => hintLoading,
    savedReplayId: () => savedReplayId,
    setSavedReplayId: (id: string | null) => {
      savedReplayId = id;
    },
    sessionEpoch: () => sessionEpoch,
    rewindEpoch: () => rewindEpoch,
    selectedHandCardId: () => selectedHandCardId,
    selectedRotation: () => selectedRotation,
    philosophySlots: () => philosophySlots,
    selectedPhilosophySlot: () => selectedPhilosophySlot,
    setPhilosophySlot: (slot: number | null) => {
      rawPhilosophySlot = slot;
    },
    stealthDraft: () => stealthDraft,
    placementInfo: () => placementInfo,
    placementPreviews: () => placementPreviews,
    targetableBoardKeys: () => targetableBoardKeys,
    selectedBoardKeys: () => selectedBoardKeys,
    dimmedBoardKeys: () => dimmedBoardKeys,
    stagedOverlay: () => stagedOverlay,
    hasRotatableDraft,
    rotateDraft,
    confirmStagedDraft,
    boardViewState: () => boardViewState,
    handView: () => handView,
    historyView: () => historyView,
    soloEntities: () => soloEntities,
    hudSummary: () => hudSummary,
    tileHighlights: () => tileHighlights,
    dispatch,
    handleUndo,
    handleRestart,
    handleExportReplay,
    getReplayJson,
    handleRequestHint,
    handleSelectSlot,
    handleSelectHandCard,
    handleSelectBoardCard,
    clearDrafts,
  };
}
