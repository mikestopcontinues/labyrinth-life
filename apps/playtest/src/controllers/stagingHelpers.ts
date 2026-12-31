import {
  coordKey,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type GameAction,
  type GameState,
  type HexCoord,
  type Portal,
  type StepOutcome,
  type TilePos,
} from '@lablife/engine';
import type { PlacementPreview, TileHighlight } from '../components/stagedOverlayTypes';
import { getDevianceTargetableKeys } from '../playHelpers';
import { toEdgeIdx } from '../search';

export interface PlacementInfo {
  readonly coords: readonly HexCoord[];
  readonly validRotationsFor: (c: HexCoord) => readonly EdgeIdx[];
}

export interface DevianceRotationPair {
  readonly rotA: EdgeIdx;
  readonly rotB: EdgeIdx;
}

const EMPTY_PLACEMENT_INFO: PlacementInfo = {
  coords: [],
  validRotationsFor: () => [],
};

export const preserveOrFirstRotation = (valid: readonly EdgeIdx[], current: EdgeIdx): EdgeIdx => {
  if (valid.includes(current)) return current;
  return valid[0] ?? current;
};

export const cycleRotation = (
  valid: readonly EdgeIdx[],
  current: EdgeIdx,
  delta: 1 | -1,
): EdgeIdx => {
  if (valid.length > 0) {
    const idx = valid.indexOf(current);
    const nextIdx = ((idx === -1 ? 0 : idx + delta) + valid.length) % valid.length;
    return valid[nextIdx];
  }
  return toEdgeIdx(current + delta);
};

const indexCoordRotations = (
  entries: readonly { readonly coord: HexCoord; readonly rotation: EdgeIdx }[],
): PlacementInfo => {
  const coordMap = new Map<CoordKey, HexCoord>();
  const rotMap = new Map<CoordKey, EdgeIdx[]>();
  for (const entry of entries) {
    const k = coordKey(entry.coord);
    coordMap.set(k, entry.coord);
    const list = rotMap.get(k) ?? [];
    if (!list.includes(entry.rotation)) list.push(entry.rotation);
    rotMap.set(k, list);
  }
  return {
    coords: Array.from(coordMap.values()),
    validRotationsFor: (c: HexCoord) => rotMap.get(coordKey(c)) ?? [],
  };
};

export const computePlacementInfo = (args: {
  readonly state: GameState;
  readonly legalActions: readonly GameAction[];
  readonly selectedHandCardId: number | null;
  readonly selectedBoardKey1: CoordKey | null;
  readonly chooseOrderPlayActions: readonly GameAction[];
}): PlacementInfo => {
  const {
    state: s,
    legalActions,
    selectedHandCardId,
    selectedBoardKey1,
    chooseOrderPlayActions,
  } = args;

  if (s.phase.kind === 'choose-turn-order') {
    if (selectedHandCardId === null || chooseOrderPlayActions.length === 0) {
      return EMPTY_PLACEMENT_INFO;
    }
    const matching = chooseOrderPlayActions.filter(
      (a): a is Extract<GameAction, { type: 'play-card' }> =>
        a.type === 'play-card' && a.cardId === selectedHandCardId,
    );
    return indexCoordRotations(matching);
  }

  if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
    if (selectedHandCardId === null) return EMPTY_PLACEMENT_INFO;
    const matching = legalActions.filter(
      (a): a is Extract<GameAction, { type: 'setup-place' | 'play-card' }> =>
        (a.type === 'setup-place' || a.type === 'play-card') && a.cardId === selectedHandCardId,
    );
    return indexCoordRotations(matching);
  }

  if (s.phase.kind === 'resolve-power' && s.phase.pending.power === 'brawn') {
    if (!selectedBoardKey1) return EMPTY_PLACEMENT_INFO;
    const matching = legalActions
      .filter(
        (a): a is Extract<GameAction, { type: 'power-brawn' }> =>
          a.type === 'power-brawn' && a.fromKey === selectedBoardKey1,
      )
      .map((a) => ({ coord: a.toCoord, rotation: a.rotation }));
    return indexCoordRotations(matching);
  }

  return EMPTY_PLACEMENT_INFO;
};

export const computeStagedBoardCardRotations = (
  state: GameState,
  legalActions: readonly GameAction[],
  selectedBoardKey1: CoordKey | null,
  selectedHandCardId: number | null,
): readonly EdgeIdx[] => {
  if (state.phase.kind !== 'resolve-power' || !selectedBoardKey1) return [];
  const power = state.phase.pending.power;
  if (power === 'logic') {
    return legalActions
      .filter(
        (a): a is Extract<GameAction, { type: 'power-logic' }> =>
          a.type === 'power-logic' && a.cardKey === selectedBoardKey1,
      )
      .map((a) => a.rotation);
  }
  if (power === 'creativity') {
    if (selectedHandCardId === null) return [];
    return legalActions
      .filter(
        (a): a is Extract<GameAction, { type: 'power-creativity' }> =>
          a.type === 'power-creativity' &&
          a.targetKey === selectedBoardKey1 &&
          a.handCardId === selectedHandCardId,
      )
      .map((a) => a.rotation);
  }
  return [];
};

export const computeStagedDeviancePairs = (
  state: GameState,
  legalActions: readonly GameAction[],
  selectedBoardKey1: CoordKey | null,
  selectedBoardKey2: CoordKey | null,
): readonly DevianceRotationPair[] => {
  if (
    state.phase.kind !== 'resolve-power' ||
    state.phase.pending.power !== 'deviance' ||
    !selectedBoardKey1 ||
    !selectedBoardKey2
  ) {
    return [];
  }
  const pairs: DevianceRotationPair[] = [];
  for (const a of legalActions) {
    if (a.type !== 'power-deviance') continue;
    if (a.keyA === selectedBoardKey1 && a.keyB === selectedBoardKey2) {
      pairs.push({ rotA: a.rotationA, rotB: a.rotationB });
    } else if (a.keyA === selectedBoardKey2 && a.keyB === selectedBoardKey1) {
      pairs.push({ rotA: a.rotationB, rotB: a.rotationA });
    }
  }
  return pairs;
};

export const computeTargetableBoardKeys = (
  state: GameState,
  legalActions: readonly GameAction[],
  selectedBoardKey1: CoordKey | null,
  selectedHandCardId: number | null,
): ReadonlySet<CoordKey> => {
  const keys = new Set<CoordKey>();
  if (state.phase.kind !== 'resolve-power') return keys;
  if (state.phase.pending.power === 'deviance') {
    return getDevianceTargetableKeys(legalActions, selectedBoardKey1);
  }
  let cardIdToKey: Map<number, CoordKey> | null = null;
  for (const a of legalActions) {
    if (a.type === 'power-logic') keys.add(a.cardKey);
    else if (a.type === 'power-brawn') keys.add(a.fromKey);
    else if (a.type === 'power-creativity') {
      if (selectedHandCardId === null || a.handCardId === selectedHandCardId) {
        keys.add(a.targetKey);
      }
    } else if (a.type === 'power-know-how') keys.add(a.cardKey);
    else if (a.type === 'power-sanctuary' && a.target.kind === 'card') {
      if (!cardIdToKey) {
        cardIdToKey = new Map<number, CoordKey>();
        for (const placed of Object.values(state.board)) {
          cardIdToKey.set(placed.cardId, coordKey(placed.coord));
        }
      }
      const key = cardIdToKey.get(a.target.cardId);
      if (key) keys.add(key);
    }
  }
  return keys;
};

export const computeDimmedBoardKeys = (
  state: GameState,
  selectedBoardKey1: CoordKey | null,
  selectedBoardKey2: CoordKey | null,
  selectedSlot: HexCoord | null,
): ReadonlySet<CoordKey> => {
  const keys = new Set<CoordKey>();
  if (state.phase.kind !== 'resolve-power') return keys;
  const p = state.phase.pending.power;
  if ((p === 'logic' || p === 'creativity') && selectedBoardKey1) {
    keys.add(selectedBoardKey1);
  } else if (p === 'brawn' && selectedBoardKey1 && selectedSlot) {
    keys.add(selectedBoardKey1);
  } else if (p === 'deviance' && selectedBoardKey1 && selectedBoardKey2) {
    keys.add(selectedBoardKey1);
    keys.add(selectedBoardKey2);
  }
  return keys;
};

export const computePlacementPreviews = (args: {
  readonly state: GameState;
  readonly selectedHandCardId: number | null;
  readonly selectedSlot: HexCoord | null;
  readonly selectedRotation: EdgeIdx;
  readonly rotation2: EdgeIdx;
  readonly selectedBoardKey1: CoordKey | null;
  readonly selectedBoardKey2: CoordKey | null;
  readonly stagedDeviancePairs: readonly DevianceRotationPair[];
}): readonly PlacementPreview[] => {
  const {
    state: s,
    selectedHandCardId,
    selectedSlot,
    selectedRotation,
    rotation2,
    selectedBoardKey1,
    selectedBoardKey2,
    stagedDeviancePairs,
  } = args;

  if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
    if (!selectedSlot || selectedHandCardId === null) return [];
    return [{ cardId: selectedHandCardId, coord: selectedSlot, rotation: selectedRotation }];
  }

  if (s.phase.kind === 'resolve-power') {
    const power = s.phase.pending.power;
    if (power === 'brawn') {
      const placed = selectedBoardKey1 ? s.board[selectedBoardKey1] : undefined;
      if (!selectedSlot || !placed) return [];
      return [{ cardId: placed.cardId, coord: selectedSlot, rotation: selectedRotation }];
    }
    if (power === 'logic') {
      const placed = selectedBoardKey1 ? s.board[selectedBoardKey1] : undefined;
      if (!placed) return [];
      return [{ cardId: placed.cardId, coord: placed.coord, rotation: selectedRotation }];
    }
    if (power === 'creativity') {
      const placed = selectedBoardKey1 ? s.board[selectedBoardKey1] : undefined;
      if (!placed || selectedHandCardId === null) return [];
      return [{ cardId: selectedHandCardId, coord: placed.coord, rotation: selectedRotation }];
    }
    if (power === 'deviance') {
      const cardA = selectedBoardKey1 ? s.board[selectedBoardKey1] : undefined;
      const cardB = selectedBoardKey2 ? s.board[selectedBoardKey2] : undefined;
      if (!cardA || !cardB || stagedDeviancePairs.length === 0) return [];
      return [
        { cardId: cardB.cardId, coord: cardA.coord, rotation: selectedRotation },
        { cardId: cardA.cardId, coord: cardB.coord, rotation: rotation2 },
      ];
    }
  }

  return [];
};

export const computeDevianceRotationStep = (
  pairs: readonly DevianceRotationPair[],
  which: 'A' | 'B',
  currentA: EdgeIdx,
  currentB: EdgeIdx,
  delta: 1 | -1,
): DevianceRotationPair | null => {
  if (pairs.length === 0) return null;
  if (which === 'A') {
    const sameB = Array.from(new Set(pairs.filter((p) => p.rotB === currentB).map((p) => p.rotA)));
    if (sameB.length > 1) {
      return { rotA: cycleRotation(sameB, currentA, delta), rotB: currentB };
    }
    const allA = Array.from(new Set(pairs.map((p) => p.rotA)));
    const nextA = cycleRotation(allA, currentA, delta);
    return pairs.find((p) => p.rotA === nextA) ?? pairs[0];
  }
  const sameA = Array.from(new Set(pairs.filter((p) => p.rotA === currentA).map((p) => p.rotB)));
  if (sameA.length > 1) {
    return { rotA: currentA, rotB: cycleRotation(sameA, currentB, delta) };
  }
  const allB = Array.from(new Set(pairs.map((p) => p.rotB)));
  const nextB = cycleRotation(allB, currentB, delta);
  return pairs.find((p) => p.rotB === nextB) ?? pairs[0];
};

export const computeMoveStepHighlights = (
  step: StepOutcome,
  explorerPos: TilePos,
  onStep: (branch?: Portal) => void,
): TileHighlight[] => {
  if (step.kind === 'choice') {
    return step.options.map((opt, idx) => ({
      pos: opt.next.pos,
      kind: 'branch' as const,
      label: idx === 0 ? 'A' : 'B',
      onSelect: () => onStep(opt.branch),
    }));
  }
  if (step.kind === 'move') {
    return [
      {
        pos: step.next.pos,
        kind: 'next-step' as const,
        label: '→',
        onSelect: () => onStep(),
      },
    ];
  }
  if (step.kind === 'dead-end') {
    return [
      {
        pos: explorerPos,
        kind: 'dead-end' as const,
        label: '↺',
        onSelect: () => onStep(),
      },
    ];
  }
  if (step.kind === 'void') {
    return [
      {
        pos: explorerPos,
        kind: 'void' as const,
        label: '✦',
        onSelect: () => onStep(),
      },
    ];
  }
  return [];
};

export const resolveConfirmStagedAction = (args: {
  readonly state: GameState;
  readonly explorerDraft: { readonly pos: TilePos; readonly facing: Facing } | null;
  readonly stealthDraft: { readonly pos: TilePos; readonly facing: Facing } | null;
  readonly selectedSlot: HexCoord | null;
  readonly selectedHandCardId: number | null;
  readonly selectedRotation: EdgeIdx;
  readonly rotation2: EdgeIdx;
  readonly selectedBoardKey1: CoordKey | null;
  readonly selectedBoardKey2: CoordKey | null;
}): GameAction | null => {
  const {
    state: s,
    explorerDraft,
    stealthDraft,
    selectedSlot,
    selectedHandCardId,
    selectedRotation,
    rotation2,
    selectedBoardKey1,
    selectedBoardKey2,
  } = args;

  if (s.phase.kind === 'setup-explorer' && explorerDraft) {
    return { type: 'setup-explorer', pos: explorerDraft.pos, facing: explorerDraft.facing };
  }

  if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
    if (!selectedSlot || selectedHandCardId === null) return null;
    return {
      type: s.phase.kind === 'setup-place' ? 'setup-place' : 'play-card',
      cardId: selectedHandCardId,
      coord: selectedSlot,
      rotation: selectedRotation,
    };
  }

  if (s.phase.kind === 'resolve-power') {
    const power = s.phase.pending.power;
    if (power === 'stealth' && stealthDraft) {
      return { type: 'power-stealth', dest: stealthDraft.pos, facing: stealthDraft.facing };
    }
    if (power === 'brawn' && selectedBoardKey1 && selectedSlot) {
      return {
        type: 'power-brawn',
        fromKey: selectedBoardKey1,
        toCoord: selectedSlot,
        rotation: selectedRotation,
      };
    }
    if (power === 'logic' && selectedBoardKey1) {
      return {
        type: 'power-logic',
        cardKey: selectedBoardKey1,
        rotation: selectedRotation,
      };
    }
    if (power === 'creativity' && selectedHandCardId !== null && selectedBoardKey1) {
      return {
        type: 'power-creativity',
        handCardId: selectedHandCardId,
        targetKey: selectedBoardKey1,
        rotation: selectedRotation,
      };
    }
    if (power === 'deviance' && selectedBoardKey1 && selectedBoardKey2) {
      return {
        type: 'power-deviance',
        keyA: selectedBoardKey1,
        keyB: selectedBoardKey2,
        rotationA: selectedRotation,
        rotationB: rotation2,
      };
    }
  }

  return null;
};
