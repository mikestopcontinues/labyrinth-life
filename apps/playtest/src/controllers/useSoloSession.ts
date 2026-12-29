import type { WireSoloAction, WireSoloState } from '@lablife/contract';
import {
  coordKey,
  DEFAULT_SOLO_MODEL_SLOT,
  hasSoloModelSlot,
  loadSoloModelSlot,
  SoloSessionClient,
  type CoordKey,
  type EdgeIdx,
  type HexCoord,
  type SoloPresetId,
} from '@lablife/engine';
import { createEffect, createMemo, createSignal, onCleanup } from 'solid-js';
import * as v from 'valibot';
import type { PlacementPreview, StagedHexOverlay } from '../components/HexBoard';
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

const modelsListSchema = v.object({
  models: v.optional(v.array(v.object({ id: v.optional(v.string()) }))),
});

const cycleRot = (valid: readonly EdgeIdx[], curr: EdgeIdx, delta: 1 | -1): EdgeIdx => {
  if (valid.length === 0) return toEdgeIdx(curr + delta);
  const idx = valid.indexOf(curr);
  return valid[((idx === -1 ? 0 : idx + delta) + valid.length) % valid.length]!;
};

const tryLoadSoloModelBytes = async (): Promise<void> => {
  try {
    const listRes = await fetch('/api/models');
    if (!listRes.ok) return;
    const parsed = v.safeParse(modelsListSchema, await listRes.json());
    if (!parsed.success) return;
    const listed = parsed.output.models?.some((m) => m.id === DEFAULT_SOLO_MODEL_SLOT) ?? false;
    if (!listed) return;
    const binRes = await fetch(`/api/models/${DEFAULT_SOLO_MODEL_SLOT}`);
    if (!binRes.ok) return;
    const bytes = new Uint8Array(await binRes.arrayBuffer());
    loadSoloModelSlot(DEFAULT_SOLO_MODEL_SLOT, bytes);
  } catch {
    // Gracefully fall back to ismcts32 if no solo model is served
  }
};

export interface UseSoloSessionOptions {
  readonly presetId: () => SoloPresetId;
  readonly seed: () => string;
}

export function useSoloSession(options: UseSoloSessionOptions) {
  let client: SoloSessionClient | null = null;
  let soloModelChecked = false;
  let disposed = false;

  const [state, setState] = createSignal<WireSoloState | null>(null);
  const [legalActions, setLegalActions] = createSignal<readonly WireSoloAction[]>([]);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [hintLabel, setHintLabel] = createSignal<string | null>(null);
  const [hintLoading, setHintLoading] = createSignal(false);
  const [savedReplayId, setSavedReplayId] = createSignal<string | null>(null);

  const [rawSelectedHandId, setSelectedHandId] = createSignal<number | null>(null);
  const [selectedSlot, setSelectedSlot] = createSignal<HexCoord | null>(null);
  const [selectedRotation, setSelectedRotation] = createSignal<EdgeIdx>(0);
  const [selectedBoardKey1, setSelectedBoardKey1] = createSignal<CoordKey | null>(null);
  const [selectedBoardKey2, setSelectedBoardKey2] = createSignal<CoordKey | null>(null);
  const [rotation2, setRotation2] = createSignal<EdgeIdx>(0);

  const clearDrafts = () => {
    setSelectedSlot(null);
    setSelectedRotation(0);
    setSelectedBoardKey1(null);
    setSelectedBoardKey2(null);
    setRotation2(0);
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
    client?.dispose();
    client = null;
    clearDrafts();
    setSelectedHandId(null);
    setHintLabel(null);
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
    client?.dispose();
    client = null;
  });

  const dispatch = (action: WireSoloAction): boolean => {
    if (!client) return false;
    setErrorMsg(null);
    setHintLabel(null);
    const res = client.applyAction(action);
    if (!res.ok) {
      setErrorMsg(res.error.message);
      return false;
    }
    clearDrafts();
    syncFromClient(client);
    return true;
  };

  const handleUndo = () => {
    if (!client) return;
    const count = client.actionCount();
    if (count <= 0) return;
    const res = client.rewindTo(count - 1);
    if (!res.ok) {
      setErrorMsg(res.error.message);
      return;
    }
    clearDrafts();
    setHintLabel(null);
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
    setHintLoading(true);
    setErrorMsg(null);
    try {
      if (!soloModelChecked && !hasSoloModelSlot(DEFAULT_SOLO_MODEL_SLOT)) {
        soloModelChecked = true;
        await tryLoadSoloModelBytes();
      }
      if (disposed || !client) return;
      const useAz = hasSoloModelSlot(DEFAULT_SOLO_MODEL_SLOT);
      const res = client.chooseHintAction(
        useAz ? 'az' : 'ismcts32',
        `hint-${options.seed()}-${String(st.actionCount)}`,
        useAz ? 16 : 32,
        DEFAULT_SOLO_MODEL_SLOT,
      );
      if (!res.ok) {
        setErrorMsg(res.error.message);
        return;
      }
      const act = res.value;
      setHintLabel(
        act.type === 'play-card'
          ? `Hint: play card #${String(act.cardId)} at (${String(act.coord.q)}, ${String(act.coord.r)})`
          : act.type === 'step-move'
            ? act.branch
              ? `Hint: take ${act.branch} branch`
              : 'Hint: step forward'
            : act.type === 'choose-power'
              ? `Hint: use ${act.power}`
              : act.type === 'choose-turn-order'
                ? act.playFirst
                  ? 'Hint: play a card first'
                  : 'Hint: move first'
                : `Hint: ${act.type}`,
      );
    } finally {
      if (!disposed) setHintLoading(false);
    }
  };

  const selectedHandCardId = createMemo<number | null>(() => {
    const st = state();
    if (!st) return null;
    const raw = rawSelectedHandId();
    if (raw !== null && st.hand.includes(raw)) return raw;
    if (st.phase.kind === 'play-card' || st.phase.kind === 'choose-turn-order') {
      return st.hand[0] ?? null;
    }
    return null;
  });

  const selectedBoardCoord1 = createMemo<HexCoord | null>(() => {
    const k = selectedBoardKey1();
    const st = state();
    return k && st?.board[k] ? st.board[k].coord : null;
  });

  const placementInfo = createMemo(() =>
    computeSoloPlacementCoords(legalActions(), selectedHandCardId(), selectedBoardCoord1()),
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

  const placementPreviews = createMemo<readonly PlacementPreview[]>(() => {
    const st = state();
    if (!st) return [];
    const slot = selectedSlot();
    const handId = selectedHandCardId();
    if (st.phase.kind === 'play-card' && slot && handId !== null) {
      return [{ cardId: handId, coord: slot, rotation: selectedRotation() }];
    }
    if (st.phase.kind === 'resolve-power') {
      const k1 = selectedBoardKey1();
      const k2 = selectedBoardKey2();
      const c1 = k1 ? st.board[k1] : undefined;
      const c2 = k2 ? st.board[k2] : undefined;
      if (st.phase.power === 'brawn' && c1 && slot) {
        return [{ cardId: c1.cardId, coord: slot, rotation: selectedRotation() }];
      }
      if (st.phase.power === 'logic' && c1) {
        return [{ cardId: c1.cardId, coord: c1.coord, rotation: selectedRotation() }];
      }
      if (st.phase.power === 'creativity' && c1 && handId !== null) {
        return [{ cardId: handId, coord: c1.coord, rotation: selectedRotation() }];
      }
      if (st.phase.power === 'deviance' && c1 && c2) {
        return [
          { cardId: c2.cardId, coord: c1.coord, rotation: selectedRotation() },
          { cardId: c1.cardId, coord: c2.coord, rotation: rotation2() },
        ];
      }
    }
    return [];
  });

  const handleSelectSlot = (coord: HexCoord) => {
    setSelectedSlot(coord);
    const rots = placementInfo().validRotationsFor(coord);
    if (rots.length > 0) setSelectedRotation(rots[0]!);
  };

  const handleSelectHandCard = (cardId: number) => {
    const st = state();
    if (!st) return;
    if (st.phase.kind === 'choose-luck-discard') {
      dispatch({ type: 'discard-luck-card', cardId });
      return;
    }
    if (st.phase.kind === 'choose-swap-goal') {
      const swap = legalActions().find(
        (a): a is Extract<WireSoloAction, { type: 'choose-swap-goal' }> =>
          a.type === 'choose-swap-goal' && a.swap && a.cardId === cardId,
      );
      if (swap) dispatch(swap);
      return;
    }
    if (st.phase.kind === 'resolve-power' && st.phase.power === 'philosophy') {
      const phil = legalActions().find(
        (a): a is Extract<WireSoloAction, { type: 'power-philosophy' }> =>
          a.type === 'power-philosophy' && a.handCardId === cardId,
      );
      if (phil) dispatch(phil);
      return;
    }
    setSelectedHandId(cardId);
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
      if (rots.length > 0) setSelectedRotation(rots[0]!);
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
      if (rots.length > 0) setSelectedRotation(rots[0]!);
      return;
    }
    if (p === 'deviance') {
      const k1 = selectedBoardKey1();
      if (!k1 || k1 === key) {
        setSelectedBoardKey1(key);
        setSelectedBoardKey2(null);
      } else {
        setSelectedBoardKey2(key);
        const match = legalActions().find(
          (a): a is Extract<WireSoloAction, { type: 'power-deviance' }> =>
            a.type === 'power-deviance' &&
            ((coordKey(a.coordA) === k1 && coordKey(a.coordB) === key) ||
              (coordKey(a.coordA) === key && coordKey(a.coordB) === k1)),
        );
        if (match) {
          const isA = coordKey(match.coordA) === k1;
          setSelectedRotation(toEdgeIdx(isA ? match.rotationA : match.rotationB));
          setRotation2(toEdgeIdx(isA ? match.rotationB : match.rotationA));
        }
      }
    }
  };

  const stagedOverlay = createMemo<StagedHexOverlay | null>(() => {
    const st = state();
    if (!st) return null;
    const slot = selectedSlot();
    const handId = selectedHandCardId();
    if (st.phase.kind === 'play-card' && slot && handId !== null) {
      const rots = placementInfo().validRotationsFor(slot);
      return {
        kind: 'card',
        coord: slot,
        confirmLabel: 'Play Card',
        canRotate: rots.length > 1,
        onRotateLeft: () => setSelectedRotation(cycleRot(rots, selectedRotation(), -1)),
        onRotateRight: () => setSelectedRotation(cycleRot(rots, selectedRotation(), 1)),
        onConfirm: () =>
          dispatch({
            type: 'play-card',
            cardId: handId,
            coord: slot,
            rotation: selectedRotation(),
          }),
        onCancel: clearDrafts,
      };
    }
    if (st.phase.kind === 'resolve-power') {
      const k1 = selectedBoardKey1();
      const c1 = k1 ? st.board[k1] : undefined;
      if (st.phase.power === 'brawn' && c1 && slot) {
        const rots = placementInfo().validRotationsFor(slot);
        return {
          kind: 'card',
          coord: slot,
          confirmLabel: 'Move Card',
          canRotate: rots.length > 1,
          onRotateLeft: () => setSelectedRotation(cycleRot(rots, selectedRotation(), -1)),
          onRotateRight: () => setSelectedRotation(cycleRot(rots, selectedRotation(), 1)),
          onConfirm: () =>
            dispatch({
              type: 'power-brawn',
              from: c1.coord,
              to: slot,
              rotation: selectedRotation(),
            }),
          onCancel: clearDrafts,
        };
      }
      if (st.phase.power === 'logic' && c1) {
        const rots = legalActions()
          .filter(
            (a): a is Extract<WireSoloAction, { type: 'power-logic' }> =>
              a.type === 'power-logic' && coordKey(a.coord) === k1,
          )
          .map((a) => toEdgeIdx(a.rotation));
        return {
          kind: 'card',
          coord: c1.coord,
          confirmLabel: 'Rotate Card',
          canRotate: rots.length > 1,
          onRotateLeft: () => setSelectedRotation(cycleRot(rots, selectedRotation(), -1)),
          onRotateRight: () => setSelectedRotation(cycleRot(rots, selectedRotation(), 1)),
          onConfirm: () =>
            dispatch({ type: 'power-logic', coord: c1.coord, rotation: selectedRotation() }),
          onCancel: clearDrafts,
        };
      }
      if (st.phase.power === 'creativity' && c1 && handId !== null) {
        const rots = legalActions()
          .filter(
            (a): a is Extract<WireSoloAction, { type: 'power-creativity' }> =>
              a.type === 'power-creativity' && coordKey(a.target) === k1 && a.handCardId === handId,
          )
          .map((a) => toEdgeIdx(a.rotation));
        return {
          kind: 'card',
          coord: c1.coord,
          confirmLabel: 'Exchange',
          canRotate: rots.length > 1,
          onRotateLeft: () => setSelectedRotation(cycleRot(rots, selectedRotation(), -1)),
          onRotateRight: () => setSelectedRotation(cycleRot(rots, selectedRotation(), 1)),
          onConfirm: () =>
            dispatch({
              type: 'power-creativity',
              handCardId: handId,
              target: c1.coord,
              rotation: selectedRotation(),
            }),
          onCancel: clearDrafts,
        };
      }
      const k2 = selectedBoardKey2();
      const c2 = k2 ? st.board[k2] : undefined;
      if (st.phase.power === 'deviance' && c1 && c2) {
        return {
          kind: 'deviance',
          coord: c2.coord,
          onRotateA: () => setSelectedRotation(toEdgeIdx(selectedRotation() + 1)),
          onRotateB: () => setRotation2(toEdgeIdx(rotation2() + 1)),
          onConfirm: () =>
            dispatch({
              type: 'power-deviance',
              coordA: c1.coord,
              coordB: c2.coord,
              rotationA: selectedRotation(),
              rotationB: rotation2(),
            }),
          onCancel: clearDrafts,
        };
      }
    }
    return null;
  });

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
    return st ? computeSoloTileHighlights(st, legalActions(), dispatch) : [];
  });

  return {
    state,
    legalActions,
    errorMsg,
    hintLabel,
    hintLoading,
    savedReplayId,
    setSavedReplayId,
    selectedHandCardId,
    placementInfo,
    placementPreviews,
    targetableBoardKeys,
    selectedBoardKeys,
    dimmedBoardKeys,
    stagedOverlay,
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
