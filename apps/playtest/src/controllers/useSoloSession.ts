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
import { createEffect, createMemo, createSignal, onCleanup } from 'solid-js';
import * as v from 'valibot';
import type { StagedHexOverlay } from '../components/HexBoard';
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
    // Gracefully fall back to ismcts32 if no solo model is served; allow retry on next Hint click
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

  const [state, setState] = createSignal<WireSoloState | null>(null);
  const [legalActions, setLegalActions] = createSignal<readonly WireSoloAction[]>([]);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [hintLabel, setHintLabel] = createSignal<string | null>(null);
  const [hintEngine, setHintEngine] = createSignal<'az' | 'ismcts32' | null>(null);
  const [hintLoading, setHintLoading] = createSignal(false);
  const [savedReplayId, setSavedReplayId] = createSignal<string | null>(null);
  const [sessionEpoch, setSessionEpoch] = createSignal(0);

  const [rawSelectedHandId, setSelectedHandId] = createSignal<number | null>(null);
  const [rawPhilosophySlot, setPhilosophySlot] = createSignal<number | null>(null);
  const [selectedSlot, setSelectedSlot] = createSignal<HexCoord | null>(null);
  const [selectedRotation, setSelectedRotation] = createSignal<EdgeIdx>(0);
  const [selectedBoardKey1, setSelectedBoardKey1] = createSignal<CoordKey | null>(null);
  const [selectedBoardKey2, setSelectedBoardKey2] = createSignal<CoordKey | null>(null);
  const [rotation2, setRotation2] = createSignal<EdgeIdx>(0);
  const [stealthDraft, setStealthDraft] = createSignal<{
    readonly pos: TilePos;
    readonly facing: Facing;
  } | null>(null);

  const clearDrafts = () => {
    setSelectedSlot(null);
    setSelectedRotation(0);
    setSelectedBoardKey1(null);
    setSelectedBoardKey2(null);
    setRotation2(0);
    setStealthDraft(null);
    setErrorMsg(null);
  };

  const syncFromClient = (c: SoloSessionClient) => {
    const stRes = c.getState();
    if (!stRes.ok) {
      setErrorMsg(stRes.error.message);
      return;
    }
    setState(stRes.value);
    const actsRes = c.legalActions();
    setLegalActions(actsRes.ok ? actsRes.value : []);
  };

  const boot = (presetId: SoloPresetId, seed: string) => {
    hintReqSeq += 1;
    setSessionEpoch((n) => n + 1);
    setHintLoading(false);
    client?.dispose();
    client = null;
    clearDrafts();
    setSelectedHandId(null);
    setPhilosophySlot(null);
    setHintLabel(null);
    setHintEngine(null);
    setSavedReplayId(null);
    const created = SoloSessionClient.create(presetId, seed);
    if (!created.ok) {
      setState(null);
      setLegalActions([]);
      setErrorMsg(created.error.message);
      return;
    }
    client = created.value;
    syncFromClient(client);
  };

  createEffect(
    () => ({ presetId: options.presetId(), seed: options.seed() }),
    ({ presetId, seed }) => {
      boot(presetId, seed);
    },
  );

  onCleanup(() => {
    disposed = true;
    hintReqSeq += 1;
    client?.dispose();
    client = null;
  });

  const dispatch = (action: WireSoloAction): boolean => {
    if (!client) return false;
    hintReqSeq += 1;
    setHintLoading(false);
    setErrorMsg(null);
    setHintLabel(null);
    setHintEngine(null);
    const res = client.applyAction(action);
    if (!res.ok) {
      setErrorMsg(res.error.message);
      return false;
    }
    clearDrafts();
    setPhilosophySlot(null);
    setSavedReplayId(null);
    syncFromClient(client);
    return true;
  };

  const handleUndo = () => {
    if (!client) return;
    const count = client.actionCount();
    if (count <= 0) return;
    hintReqSeq += 1;
    setHintLoading(false);
    const res = client.rewindTo(count - 1);
    if (!res.ok) {
      setErrorMsg(res.error.message);
      return;
    }
    clearDrafts();
    setPhilosophySlot(null);
    setSavedReplayId(null);
    setHintLabel(null);
    setHintEngine(null);
    syncFromClient(client);
  };

  const handleRestart = () => {
    boot(options.presetId(), options.seed());
  };

  const handleExportReplay = () => {
    if (!client) return;
    const rep = client.toReplayJson();
    if (!rep.ok) {
      setErrorMsg(rep.error.message);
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
    if (!client || hintLoading()) return;
    const st = state();
    if (!st || st.phase.kind === 'game-over') return;
    const reqId = (hintReqSeq += 1);
    const activeClient = client;
    const startActionCount = activeClient.actionCount();
    setHintLoading(true);
    setErrorMsg(null);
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
        state()?.phase.kind === 'game-over'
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
        setErrorMsg(res.error.message);
        return;
      }
      setHintEngine(engineKind);
      setHintLabel(formatSoloHintLabel(res.value));
    } finally {
      if (!disposed && reqId === hintReqSeq) setHintLoading(false);
    }
  };

  const selectedHandCardId = createMemo<number | null>(() => {
    const st = state();
    if (!st) return null;
    const raw = rawSelectedHandId();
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

  const philosophySlots = createMemo(() => getSoloPhilosophySlots(legalActions()));
  const selectedPhilosophySlot = createMemo<number>(() => {
    const slots = philosophySlots();
    const raw = rawPhilosophySlot();
    if (raw !== null && slots.includes(raw)) return raw;
    return slots[0] ?? 0;
  });

  const selectedBoardCoord1 = createMemo<HexCoord | null>(() => {
    const k = selectedBoardKey1();
    const st = state();
    return k && st?.board[k] ? st.board[k].coord : null;
  });

  const placementInfo = createMemo(() =>
    computeSoloPlacementCoords(legalActions(), selectedHandCardId(), selectedBoardCoord1()),
  );

  const deviancePairs = createMemo(() =>
    computeSoloDeviancePairs(legalActions(), selectedBoardKey1(), selectedBoardKey2()),
  );

  const stagedBoardCardRots = createMemo(() =>
    computeSoloBoardCardRots(state(), legalActions(), selectedBoardKey1(), selectedHandCardId()),
  );

  const targetableBoardKeys = createMemo(() =>
    computeSoloTargetableKeys(legalActions(), selectedBoardKey1(), selectedHandCardId()),
  );

  const selectedBoardKeys = createMemo<ReadonlySet<CoordKey>>(() => {
    const s = new Set<CoordKey>();
    if (selectedBoardKey1()) s.add(selectedBoardKey1()!);
    if (selectedBoardKey2()) s.add(selectedBoardKey2()!);
    return s;
  });

  const dimmedBoardKeys = createMemo<ReadonlySet<CoordKey>>(() => {
    const s = new Set<CoordKey>();
    const st = state();
    if (!st || st.phase.kind !== 'resolve-power') return s;
    const p = st.phase.power;
    if ((p === 'logic' || p === 'creativity') && selectedBoardKey1()) s.add(selectedBoardKey1()!);
    else if (p === 'brawn' && selectedBoardKey1() && selectedSlot()) s.add(selectedBoardKey1()!);
    else if (p === 'deviance' && selectedBoardKey1() && selectedBoardKey2()) {
      s.add(selectedBoardKey1()!);
      s.add(selectedBoardKey2()!);
    }
    return s;
  });

  const placementPreviews = createMemo(() =>
    computeSoloPlacementPreviews({
      state: state(),
      selectedSlot: selectedSlot(),
      selectedHandCardId: selectedHandCardId(),
      selectedBoardKey1: selectedBoardKey1(),
      selectedBoardKey2: selectedBoardKey2(),
      selectedRotation: selectedRotation(),
      rotation2: rotation2(),
      deviancePairs: deviancePairs(),
    }),
  );

  const handleSelectSlot = (coord: HexCoord) => {
    setSelectedSlot(coord);
    const rots = placementInfo().validRotationsFor(coord);
    if (rots.length > 0) {
      setSelectedRotation(preserveOrFirstRotation(rots, selectedRotation()));
    }
  };

  const handleSelectStealthDest = (pos: TilePos, facings: readonly Facing[]) => {
    if (facings.length === 0) return;
    const curr = stealthDraft();
    if (curr && tilePosEqual(curr.pos, pos) && facings.length > 1) {
      const idx = facings.indexOf(curr.facing);
      setStealthDraft({ pos, facing: facings[(idx + 1) % facings.length]! });
      return;
    }
    setStealthDraft({ pos, facing: facings.includes('out') ? 'out' : facings[0]! });
  };

  const handleSelectHandCard = (cardId: number) => {
    const st = state();
    if (!st) return;
    if (st.phase.kind === 'choose-luck-discard') {
      dispatch({ type: 'discard-luck-card', cardId });
      return;
    }
    if (st.phase.kind === 'resolve-power' && st.phase.power === 'philosophy') {
      const prefSlot = selectedPhilosophySlot();
      const phil =
        legalActions().find(
          (a): a is Extract<WireSoloAction, { type: 'power-philosophy' }> =>
            a.type === 'power-philosophy' && a.handCardId === cardId && a.slot === prefSlot,
        ) ??
        legalActions().find(
          (a): a is Extract<WireSoloAction, { type: 'power-philosophy' }> =>
            a.type === 'power-philosophy' && a.handCardId === cardId,
        );
      if (phil) dispatch(phil);
      return;
    }
    setSelectedHandId(cardId);
    if (
      st.phase.kind === 'resolve-power' &&
      st.phase.power === 'creativity' &&
      selectedBoardKey1()
    ) {
      const key = selectedBoardKey1()!;
      const rots = legalActions()
        .filter(
          (a): a is Extract<WireSoloAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && a.handCardId === cardId && coordKey(a.target) === key,
        )
        .map((a) => toEdgeIdx(a.rotation));
      if (rots.length > 0) setSelectedRotation(preserveOrFirstRotation(rots, selectedRotation()));
      else setSelectedBoardKey1(null);
      return;
    }
    setSelectedSlot(null);
  };

  const handleSelectBoardCard = (key: CoordKey) => {
    const st = state();
    if (!st || st.phase.kind !== 'resolve-power') return;
    const p = st.phase.power;
    const placed = st.board[key];
    if (!placed) return;
    if (p === 'know-how') {
      dispatch({ type: 'power-know-how', coord: placed.coord });
      return;
    }
    if (p === 'logic') {
      setSelectedBoardKey1(key);
      const rots = legalActions()
        .filter(
          (a): a is Extract<WireSoloAction, { type: 'power-logic' }> =>
            a.type === 'power-logic' && coordKey(a.coord) === key,
        )
        .map((a) => toEdgeIdx(a.rotation));
      if (rots.length > 0) setSelectedRotation(preserveOrFirstRotation(rots, selectedRotation()));
      return;
    }
    if (p === 'brawn') {
      setSelectedBoardKey1(key);
      setSelectedSlot(null);
      return;
    }
    if (p === 'creativity') {
      setSelectedBoardKey1(key);
      const handId = selectedHandCardId();
      const rots = legalActions()
        .filter(
          (a): a is Extract<WireSoloAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && coordKey(a.target) === key && a.handCardId === handId,
        )
        .map((a) => toEdgeIdx(a.rotation));
      if (rots.length > 0) setSelectedRotation(preserveOrFirstRotation(rots, selectedRotation()));
      return;
    }
    if (p === 'deviance') {
      const k1 = selectedBoardKey1();
      if (!k1 || k1 === key) {
        setSelectedBoardKey1(key);
        setSelectedBoardKey2(null);
        return;
      }
      const match = findSoloDevianceMatch(legalActions(), k1, key);
      if (!match) return;
      const isA = coordKey(match.coordA) === k1;
      setSelectedBoardKey2(key);
      setSelectedRotation(toEdgeIdx(isA ? match.rotationA : match.rotationB));
      setRotation2(toEdgeIdx(isA ? match.rotationB : match.rotationA));
    }
  };

  const rotateDraft = (delta: 1 | -1) => {
    const st = state();
    if (!st) return;
    if (
      st.phase.kind === 'resolve-power' &&
      (st.phase.power === 'logic' || st.phase.power === 'creativity')
    ) {
      setSelectedRotation(cycleRotation(stagedBoardCardRots(), selectedRotation(), delta));
      return;
    }
    const slot = selectedSlot();
    const valid = slot ? placementInfo().validRotationsFor(slot) : [];
    setSelectedRotation(cycleRotation(valid, selectedRotation(), delta));
  };

  const stagedOverlay = createMemo<StagedHexOverlay | null>(() =>
    resolveSoloStagedOverlay({
      state: state(),
      legalActions: legalActions(),
      selectedSlot: selectedSlot(),
      selectedHandCardId: selectedHandCardId(),
      selectedBoardKey1: selectedBoardKey1(),
      selectedBoardKey2: selectedBoardKey2(),
      selectedRotation: selectedRotation(),
      rotation2: rotation2(),
      stealthDraft: stealthDraft(),
      validSlotRotations: (c) => placementInfo().validRotationsFor(c),
      stagedBoardCardRots: stagedBoardCardRots(),
      deviancePairs: deviancePairs(),
      setSelectedRotation,
      setRotation2,
      onSelectStealthDest: handleSelectStealthDest,
      onDispatch: dispatch,
      onCancel: clearDrafts,
    }),
  );

  const hasRotatableDraft = () => {
    const ov = stagedOverlay();
    return ov?.kind === 'card' && ov.canRotate;
  };
  const confirmStagedDraft = () => {
    stagedOverlay()?.onConfirm();
  };

  const boardViewState = createMemo(() => {
    const st = state();
    return st ? toSoloBoardViewState(st) : null;
  });
  const handView = createMemo(() => {
    const st = state();
    return st ? toSoloHandPlayerView(st) : null;
  });
  const historyView = createMemo(() => {
    const st = state();
    return st ? toSoloHistoryViewState(st) : null;
  });
  const soloEntities = createMemo(() => {
    const st = state();
    return st ? buildSoloBoardEntities(st) : null;
  });
  const hudSummary = createMemo(() => {
    const st = state();
    return st ? buildSoloHudSummary(st) : null;
  });
  const tileHighlights = createMemo(() => {
    const st = state();
    return st
      ? computeSoloTileHighlights(st, legalActions(), dispatch, handleSelectStealthDest)
      : [];
  });

  return {
    state,
    legalActions,
    errorMsg,
    hintLabel,
    hintEngine,
    hintLoading,
    savedReplayId,
    setSavedReplayId,
    sessionEpoch,
    selectedHandCardId,
    selectedRotation,
    philosophySlots,
    selectedPhilosophySlot,
    setPhilosophySlot,
    stealthDraft,
    placementInfo,
    placementPreviews,
    targetableBoardKeys,
    selectedBoardKeys,
    dimmedBoardKeys,
    stagedOverlay,
    hasRotatableDraft,
    rotateDraft,
    confirmStagedDraft,
    boardViewState,
    handView,
    historyView,
    soloEntities,
    hudSummary,
    tileHighlights,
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
