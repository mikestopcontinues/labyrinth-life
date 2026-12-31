import type { WireSoloAction, WireSoloState } from '@lablife/contract';
import {
  coordKey,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type HexCoord,
  type TilePos,
} from '@lablife/engine';
import type { PlacementPreview, StagedHexOverlay } from '../components/stagedOverlayTypes';
import { toEdgeIdx } from '../search';
import { buildCanonicalSoloDevianceAction, getLegalStealthFacings } from './soloPowerHelpers';
import {
  computeDevianceRotationStep,
  cycleRotation,
  type DevianceRotationPair,
} from './stagingHelpers';

export const computeSoloBoardCardRots = (
  state: WireSoloState | null,
  legalActions: readonly WireSoloAction[],
  selectedBoardKey1: CoordKey | null,
  selectedHandCardId: number | null,
): readonly EdgeIdx[] => {
  if (!state || state.phase.kind !== 'resolve-power' || !selectedBoardKey1) return [];
  if (state.phase.power === 'logic') {
    return legalActions
      .filter(
        (a): a is Extract<WireSoloAction, { type: 'power-logic' }> =>
          a.type === 'power-logic' && coordKey(a.coord) === selectedBoardKey1,
      )
      .map((a) => toEdgeIdx(a.rotation));
  }
  if (state.phase.power === 'creativity') {
    if (selectedHandCardId === null) return [];
    return legalActions
      .filter(
        (a): a is Extract<WireSoloAction, { type: 'power-creativity' }> =>
          a.type === 'power-creativity' &&
          coordKey(a.target) === selectedBoardKey1 &&
          a.handCardId === selectedHandCardId,
      )
      .map((a) => toEdgeIdx(a.rotation));
  }
  return [];
};

export const computeSoloPlacementPreviews = (args: {
  readonly state: WireSoloState | null;
  readonly selectedSlot: HexCoord | null;
  readonly selectedHandCardId: number | null;
  readonly selectedBoardKey1: CoordKey | null;
  readonly selectedBoardKey2: CoordKey | null;
  readonly selectedRotation: EdgeIdx;
  readonly rotation2: EdgeIdx;
  readonly deviancePairs: readonly DevianceRotationPair[];
}): readonly PlacementPreview[] => {
  const {
    state: st,
    selectedSlot: slot,
    selectedHandCardId: handId,
    selectedBoardKey1: k1,
    selectedBoardKey2: k2,
    selectedRotation,
    rotation2,
    deviancePairs,
  } = args;
  if (!st) return [];
  if (st.phase.kind === 'play-card' && slot && handId !== null) {
    return [{ cardId: handId, coord: slot, rotation: selectedRotation }];
  }
  if (st.phase.kind === 'resolve-power') {
    const c1 = k1 ? st.board[k1] : undefined;
    const c2 = k2 ? st.board[k2] : undefined;
    if (st.phase.power === 'brawn' && c1 && slot) {
      return [{ cardId: c1.cardId, coord: slot, rotation: selectedRotation }];
    }
    if (st.phase.power === 'logic' && c1) {
      return [{ cardId: c1.cardId, coord: c1.coord, rotation: selectedRotation }];
    }
    if (st.phase.power === 'creativity' && c1 && handId !== null) {
      return [{ cardId: handId, coord: c1.coord, rotation: selectedRotation }];
    }
    if (st.phase.power === 'deviance' && c1 && c2 && deviancePairs.length > 0) {
      return [
        { cardId: c2.cardId, coord: c1.coord, rotation: selectedRotation },
        { cardId: c1.cardId, coord: c2.coord, rotation: rotation2 },
      ];
    }
  }
  return [];
};

export const resolveSoloStagedOverlay = (args: {
  readonly state: WireSoloState | null;
  readonly legalActions: readonly WireSoloAction[];
  readonly selectedSlot: HexCoord | null;
  readonly selectedHandCardId: number | null;
  readonly selectedBoardKey1: CoordKey | null;
  readonly selectedBoardKey2: CoordKey | null;
  readonly selectedRotation: EdgeIdx;
  readonly rotation2: EdgeIdx;
  readonly stealthDraft: { readonly pos: TilePos; readonly facing: Facing } | null;
  readonly validSlotRotations: (coord: HexCoord) => readonly EdgeIdx[];
  readonly stagedBoardCardRots: readonly EdgeIdx[];
  readonly deviancePairs: readonly DevianceRotationPair[];
  readonly setSelectedRotation: (rot: EdgeIdx) => void;
  readonly setRotation2: (rot: EdgeIdx) => void;
  readonly onSelectStealthDest: (pos: TilePos, facings: readonly Facing[]) => void;
  readonly onDispatch: (action: WireSoloAction) => boolean;
  readonly onCancel: () => void;
}): StagedHexOverlay | null => {
  const {
    state: st,
    legalActions,
    selectedSlot: slot,
    selectedHandCardId: handId,
    selectedBoardKey1: k1,
    selectedBoardKey2: k2,
    selectedRotation,
    rotation2,
    stealthDraft,
    validSlotRotations,
    stagedBoardCardRots,
    deviancePairs,
    setSelectedRotation,
    setRotation2,
    onSelectStealthDest,
    onDispatch,
    onCancel,
  } = args;
  if (!st) return null;

  if (st.phase.kind === 'play-card' && slot && handId !== null) {
    const rots = validSlotRotations(slot);
    return {
      kind: 'card',
      coord: slot,
      confirmLabel: 'Play Card',
      canRotate: rots.length > 1,
      onRotateLeft: () => setSelectedRotation(cycleRotation(rots, selectedRotation, -1)),
      onRotateRight: () => setSelectedRotation(cycleRotation(rots, selectedRotation, 1)),
      onConfirm: () =>
        onDispatch({ type: 'play-card', cardId: handId, coord: slot, rotation: selectedRotation }),
      onCancel,
    };
  }

  if (st.phase.kind !== 'resolve-power') return null;

  if (st.phase.power === 'stealth') {
    if (!stealthDraft) return null;
    const facings = getLegalStealthFacings(legalActions, stealthDraft.pos);
    return {
      kind: 'tile',
      pos: stealthDraft.pos,
      facing: stealthDraft.facing,
      confirmLabel: 'Jump Here',
      canFlip: facings.length > 1,
      onFlip: () => onSelectStealthDest(stealthDraft.pos, facings),
      onConfirm: () =>
        onDispatch({ type: 'power-stealth', dest: stealthDraft.pos, facing: stealthDraft.facing }),
      onCancel,
    };
  }

  const c1 = k1 ? st.board[k1] : undefined;
  if (st.phase.power === 'brawn' && c1 && slot) {
    const rots = validSlotRotations(slot);
    return {
      kind: 'card',
      coord: slot,
      confirmLabel: 'Move Card',
      canRotate: rots.length > 1,
      onRotateLeft: () => setSelectedRotation(cycleRotation(rots, selectedRotation, -1)),
      onRotateRight: () => setSelectedRotation(cycleRotation(rots, selectedRotation, 1)),
      onConfirm: () =>
        onDispatch({ type: 'power-brawn', from: c1.coord, to: slot, rotation: selectedRotation }),
      onCancel,
    };
  }

  if (st.phase.power === 'logic' && c1) {
    return {
      kind: 'card',
      coord: c1.coord,
      confirmLabel: 'Rotate Card',
      canRotate: stagedBoardCardRots.length > 1,
      onRotateLeft: () =>
        setSelectedRotation(cycleRotation(stagedBoardCardRots, selectedRotation, -1)),
      onRotateRight: () =>
        setSelectedRotation(cycleRotation(stagedBoardCardRots, selectedRotation, 1)),
      onConfirm: () =>
        onDispatch({ type: 'power-logic', coord: c1.coord, rotation: selectedRotation }),
      onCancel,
    };
  }

  if (st.phase.power === 'creativity' && c1 && handId !== null) {
    return {
      kind: 'card',
      coord: c1.coord,
      confirmLabel: 'Exchange',
      canRotate: stagedBoardCardRots.length > 1,
      onRotateLeft: () =>
        setSelectedRotation(cycleRotation(stagedBoardCardRots, selectedRotation, -1)),
      onRotateRight: () =>
        setSelectedRotation(cycleRotation(stagedBoardCardRots, selectedRotation, 1)),
      onConfirm: () =>
        onDispatch({
          type: 'power-creativity',
          handCardId: handId,
          target: c1.coord,
          rotation: selectedRotation,
        }),
      onCancel,
    };
  }

  if (st.phase.power === 'deviance' && k1 && k2 && st.board[k2] && deviancePairs.length > 0) {
    const distinctA = new Set(deviancePairs.map((p) => p.rotA)).size;
    const distinctB = new Set(deviancePairs.map((p) => p.rotB)).size;
    const rotatePair = (which: 'A' | 'B') => {
      const next = computeDevianceRotationStep(
        deviancePairs,
        which,
        selectedRotation,
        rotation2,
        1,
      );
      if (!next) return;
      setSelectedRotation(next.rotA);
      setRotation2(next.rotB);
    };
    return {
      kind: 'deviance',
      coord: st.board[k2].coord,
      canRotateA: distinctA > 1,
      canRotateB: distinctB > 1,
      onRotateA: () => rotatePair('A'),
      onRotateB: () => rotatePair('B'),
      onConfirm: () => {
        const action = buildCanonicalSoloDevianceAction(
          legalActions,
          k1,
          k2,
          selectedRotation,
          rotation2,
        );
        if (action) onDispatch(action);
      },
      onCancel,
    };
  }

  return null;
};
