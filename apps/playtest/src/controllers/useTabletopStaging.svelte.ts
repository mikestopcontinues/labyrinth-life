import {
  flipFacing,
  tilePosEqual,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type GameAction,
  type GameState,
  type HexCoord,
  type PlayerState,
  type Portal,
  type TilePos,
} from '@lablife/engine';
import type {
  PlacementPreview,
  StagedHexOverlay,
  TileHighlight,
} from '../components/stagedOverlayTypes';
import { findLegalDevianceAction } from '../playHelpers';
import type { PlayInteractionMode } from './playSessionHelpers';
import type { TableSessionAdapter } from './tableSessionAdapter';
import {
  computeDevianceRotationStep,
  computeDimmedBoardKeys,
  computeMoveStepHighlights,
  computePlacementInfo,
  computePlacementPreviews,
  computeStagedBoardCardRotations,
  computeStagedDeviancePairs,
  computeTargetableBoardKeys,
  cycleRotation,
  preserveOrFirstRotation,
  resolveConfirmStagedAction,
  type PlacementInfo,
} from './stagingHelpers';

const EMPTY_COORD_KEYS: ReadonlySet<CoordKey> = new Set();
const EMPTY_PLACEMENT_INFO: PlacementInfo = {
  coords: [],
  validRotationsFor: () => [],
};

export interface UseTabletopStagingOptions {
  readonly session: () => TableSessionAdapter;
  readonly state: () => GameState;
  readonly actingPlayer: () => PlayerState | null;
  readonly interactionMode: () => PlayInteractionMode;
  readonly legalActions: () => readonly GameAction[];
  readonly dispatch: (action: GameAction) => GameState | null;
  readonly dispatchSequence: (actions: readonly GameAction[]) => GameState | null;
  readonly clearError: () => void;
}

export function useTabletopStaging(options: UseTabletopStagingOptions) {
  const isLiveHuman = $derived(options.interactionMode().kind === 'live-human');
  let rawSelectedHandCardId = $state<number | null>(null);
  let selectedSlot = $state.raw<HexCoord | null>(null);
  let selectedRotation = $state<EdgeIdx>(0);
  let explorerDraft = $state.raw<{ readonly pos: TilePos; readonly facing: Facing } | null>(null);
  let selectedBoardKey1 = $state<CoordKey | null>(null);
  let selectedBoardKey2 = $state<CoordKey | null>(null);
  let rotation2 = $state<EdgeIdx>(0);
  let stealthDraft = $state.raw<{ readonly pos: TilePos; readonly facing: Facing } | null>(null);

  const clearDrafts = () => {
    selectedSlot = null;
    selectedRotation = 0;
    explorerDraft = null;
    selectedBoardKey1 = null;
    selectedBoardKey2 = null;
    rotation2 = 0;
    stealthDraft = null;
    options.clearError();
  };

  const resetHandSelection = () => {
    rawSelectedHandCardId = null;
  };

  const selectedHandCardId = $derived.by<number | null>(() => {
    const s = options.state();
    const actor = options.actingPlayer();
    const raw = rawSelectedHandCardId;
    if (!actor || actor.control !== 'human') return raw;
    if (raw !== null && actor.hand.includes(raw)) return raw;
    if (
      s.phase.kind === 'setup-place' ||
      s.phase.kind === 'play-card' ||
      s.phase.kind === 'choose-turn-order' ||
      (s.phase.kind === 'resolve-power' &&
        (s.phase.pending.power === 'creativity' || s.phase.pending.power === 'lust'))
    ) {
      return actor.hand[0] ?? null;
    }
    return null;
  });

  const turnOrderPreview = $derived.by(() => {
    const s = options.state();
    const sess = options.session();
    if (!isLiveHuman || s.phase.kind !== 'choose-turn-order') {
      return null;
    }
    const moveRes = sess.previewAction({ type: 'choose-turn-order', order: 'move-first' });
    let playActions: readonly GameAction[] = [];
    try {
      playActions = sess.previewLegalActions({ type: 'choose-turn-order', order: 'play-first' });
    } catch {
      playActions = [];
    }
    return {
      moveState: moveRes.ok ? moveRes.value : null,
      playActions,
    };
  });

  const currentMoveStep = $derived.by(() => {
    const s = options.state();
    const sess = options.session();
    if (!isLiveHuman || s.phase.kind !== 'move') return null;
    const mover = s.players[s.phase.move.targetPlayerId];
    if (!mover?.explorer) return null;
    return {
      mover,
      step: sess.stepExplorer(mover.explorer),
    };
  });

  const placementInfo = $derived.by<PlacementInfo>(() => {
    if (!isLiveHuman) {
      return EMPTY_PLACEMENT_INFO;
    }
    return computePlacementInfo({
      state: options.state(),
      legalActions: options.legalActions(),
      selectedHandCardId,
      selectedBoardKey1,
      chooseOrderPlayActions: turnOrderPreview?.playActions ?? [],
    });
  });

  const stagedBoardCardRotations = $derived.by(() => {
    if (!isLiveHuman) return [];
    return computeStagedBoardCardRotations(
      options.state(),
      options.legalActions(),
      selectedBoardKey1,
      selectedHandCardId,
    );
  });

  const stagedDeviancePairs = $derived.by(() => {
    if (!isLiveHuman) return [];
    return computeStagedDeviancePairs(
      options.state(),
      options.legalActions(),
      selectedBoardKey1,
      selectedBoardKey2,
    );
  });

  const targetableBoardKeys = $derived.by<ReadonlySet<CoordKey>>(() => {
    if (!isLiveHuman) return EMPTY_COORD_KEYS;
    return computeTargetableBoardKeys(
      options.state(),
      options.legalActions(),
      selectedBoardKey1,
      selectedHandCardId,
    );
  });

  const selectedBoardKeys = $derived.by<ReadonlySet<CoordKey>>(() => {
    const keys = new Set<CoordKey>();
    if (!isLiveHuman) return keys;
    if (selectedBoardKey1) keys.add(selectedBoardKey1);
    if (selectedBoardKey2) keys.add(selectedBoardKey2);
    return keys;
  });

  const dimmedBoardKeys = $derived.by<ReadonlySet<CoordKey>>(() => {
    if (!isLiveHuman) return EMPTY_COORD_KEYS;
    return computeDimmedBoardKeys(
      options.state(),
      selectedBoardKey1,
      selectedBoardKey2,
      selectedSlot,
    );
  });

  const tileHighlights = $derived.by<TileHighlight[]>(() => {
    const s = options.state();
    const sess = options.session();
    if (!isLiveHuman) {
      return [];
    }

    if (s.phase.kind === 'setup-explorer') {
      return sess.getAllBoardTiles().map((pos) => ({
        pos,
        kind: 'explorer-start' as const,
        onSelect: () => {
          const curr = explorerDraft;
          if (curr && tilePosEqual(curr.pos, pos)) {
            explorerDraft = { pos, facing: flipFacing(curr.facing) };
          } else {
            explorerDraft = { pos, facing: 'out' };
          }
        },
      }));
    }

    if (s.phase.kind === 'choose-turn-order') {
      const simMove = turnOrderPreview?.moveState;
      if (!simMove || simMove.phase.kind !== 'move') return [];
      const mover = simMove.players[simMove.phase.move.targetPlayerId];
      if (!mover?.explorer) return [];
      const step = sess.stepExplorer(mover.explorer);
      const startMove = (branch?: Portal) => {
        options.dispatchSequence([
          { type: 'choose-turn-order', order: 'move-first' },
          branch !== undefined ? { type: 'step-move', branch } : { type: 'step-move' },
        ]);
      };
      return computeMoveStepHighlights(step, mover.explorer.pos, startMove);
    }

    if (s.phase.kind === 'move') {
      const moveInfo = currentMoveStep;
      const explorer = moveInfo?.mover.explorer;
      if (!moveInfo || !explorer) return [];
      return computeMoveStepHighlights(moveInfo.step, explorer.pos, (branch) => {
        options.dispatch(
          branch !== undefined ? { type: 'step-move', branch } : { type: 'step-move' },
        );
      });
    }

    if (s.phase.kind === 'resolve-power' && s.phase.pending.power === 'stealth') {
      const active = s.players[s.activePlayerIndex];
      if (!active?.explorer) return [];
      return sess
        .getStealthShortcuts(active.explorer.pos, {
          stealthMode: s.ruleset.stealth,
        })
        .map((sc) => ({
          pos: sc.dest,
          kind: 'stealth' as const,
          onSelect: () => {
            const curr = stealthDraft;
            if (curr && tilePosEqual(curr.pos, sc.dest)) {
              stealthDraft = { pos: sc.dest, facing: flipFacing(curr.facing) };
            } else {
              stealthDraft = { pos: sc.dest, facing: 'out' };
            }
          },
        }));
    }

    return [];
  });

  const placementPreviews = $derived.by<readonly PlacementPreview[]>(() => {
    if (!isLiveHuman) return [];
    return computePlacementPreviews({
      state: options.state(),
      selectedHandCardId,
      selectedSlot,
      selectedRotation,
      rotation2,
      selectedBoardKey1,
      selectedBoardKey2,
      stagedDeviancePairs,
    });
  });

  const rotatePreview = (delta: 1 | -1) => {
    if (!isLiveHuman) return;
    const s = options.state();
    if (
      s.phase.kind === 'resolve-power' &&
      (s.phase.pending.power === 'logic' || s.phase.pending.power === 'creativity')
    ) {
      selectedRotation = cycleRotation(stagedBoardCardRotations, selectedRotation, delta);
      return;
    }
    const slot = selectedSlot;
    const valid = slot ? placementInfo.validRotationsFor(slot) : [];
    selectedRotation = cycleRotation(valid, selectedRotation, delta);
  };

  const rotateDevianceCard = (which: 'A' | 'B', delta: 1 | -1) => {
    if (!isLiveHuman) return;
    const next = computeDevianceRotationStep(
      stagedDeviancePairs,
      which,
      selectedRotation,
      rotation2,
      delta,
    );
    if (!next) return;
    selectedRotation = next.rotA;
    rotation2 = next.rotB;
  };

  const handleSelectSlot = (coord: HexCoord) => {
    if (!isLiveHuman) return;
    const s = options.state();
    if (s.phase.kind === 'choose-turn-order') {
      const valid = placementInfo.validRotationsFor(coord);
      const next = options.dispatch({ type: 'choose-turn-order', order: 'play-first' });
      if (next) {
        selectedSlot = coord;
        if (valid.length > 0) {
          selectedRotation = preserveOrFirstRotation(valid, selectedRotation);
        }
      }
      return;
    }

    selectedSlot = coord;
    const valid = placementInfo.validRotationsFor(coord);
    if (valid.length > 0) {
      selectedRotation = preserveOrFirstRotation(valid, selectedRotation);
    }
  };

  const handleSelectBoardCard = (key: CoordKey) => {
    if (!isLiveHuman) return;
    const s = options.state();
    if (s.phase.kind !== 'resolve-power') return;
    const power = s.phase.pending.power;

    if (power === 'know-how') {
      const sancAct = options
        .legalActions()
        .find(
          (a): a is Extract<GameAction, { type: 'power-sanctuary' }> =>
            a.type === 'power-sanctuary' &&
            a.target.kind === 'card' &&
            a.target.cardId === s.board[key]?.cardId,
        );
      if (sancAct) {
        options.dispatch(sancAct);
        return;
      }
      if (s.ruleset.defense.slot === 'know-how') return;
      options.dispatch({ type: 'power-know-how', cardKey: key });
      return;
    }
    if (power === 'luck' || power === 'philosophy') {
      const sancAct = options
        .legalActions()
        .find(
          (a): a is Extract<GameAction, { type: 'power-sanctuary' }> =>
            a.type === 'power-sanctuary' &&
            a.target.kind === 'card' &&
            a.target.cardId === s.board[key]?.cardId,
        );
      if (sancAct) {
        options.dispatch(sancAct);
        return;
      }
    }
    if (power === 'logic') {
      selectedBoardKey1 = key;
      const validRots = options
        .legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-logic' }> =>
            a.type === 'power-logic' && a.cardKey === key,
        )
        .map((a) => a.rotation);
      if (validRots.length > 0) {
        selectedRotation = preserveOrFirstRotation(validRots, selectedRotation);
      }
      return;
    }
    if (power === 'brawn') {
      selectedBoardKey1 = key;
      selectedSlot = null;
      return;
    }
    if (power === 'creativity') {
      selectedBoardKey1 = key;
      const handId = selectedHandCardId;
      const validRots = options
        .legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && a.targetKey === key && a.handCardId === handId,
        )
        .map((a) => a.rotation);
      if (validRots.length > 0) {
        selectedRotation = preserveOrFirstRotation(validRots, selectedRotation);
      }
      return;
    }
    if (power === 'deviance') {
      const kA = selectedBoardKey1;
      if (!kA || kA === key) {
        selectedBoardKey1 = key;
        selectedBoardKey2 = null;
      } else {
        const match = findLegalDevianceAction(options.legalActions(), kA, key);
        if (!match) return;
        selectedBoardKey2 = key;
        selectedRotation = match.keyA === kA ? match.rotationA : match.rotationB;
        rotation2 = match.keyA === kA ? match.rotationB : match.rotationA;
      }
    }
  };

  const handleSelectHandCard = (cardId: number) => {
    if (!isLiveHuman) return;
    const s = options.state();
    if (s.phase.kind === 'setup-goal') {
      options.dispatch({ type: 'setup-goal', cardId });
      return;
    }
    if (s.phase.kind === 'trim-hand') {
      options.dispatch({ type: 'discard-hand-card', cardId });
      return;
    }
    if (s.phase.kind === 'pick-goal-from-hand') {
      if (s.phase.disallowCardId === cardId) return;
      options.dispatch({ type: 'pick-goal-from-hand', cardId });
      return;
    }
    rawSelectedHandCardId = cardId;
    const slot = selectedSlot;
    if (slot && (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card')) {
      const rots = options
        .legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'setup-place' | 'play-card' }> =>
            (a.type === 'setup-place' || a.type === 'play-card') &&
            a.cardId === cardId &&
            a.coord.q === slot.q &&
            a.coord.r === slot.r,
        )
        .map((a) => a.rotation);
      if (rots.length > 0) {
        selectedRotation = preserveOrFirstRotation(rots, selectedRotation);
      } else {
        selectedSlot = null;
      }
    } else if (
      s.phase.kind === 'resolve-power' &&
      s.phase.pending.power === 'creativity' &&
      selectedBoardKey1
    ) {
      const key = selectedBoardKey1;
      const rots = options
        .legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && a.handCardId === cardId && a.targetKey === key,
        )
        .map((a) => a.rotation);
      if (rots.length > 0) {
        selectedRotation = preserveOrFirstRotation(rots, selectedRotation);
      } else {
        selectedBoardKey1 = null;
      }
    } else {
      selectedSlot = null;
    }
  };

  const confirmStagedPreview = () => {
    if (!isLiveHuman) return;
    const action = resolveConfirmStagedAction({
      state: options.state(),
      explorerDraft,
      stealthDraft,
      selectedSlot,
      selectedHandCardId,
      selectedRotation,
      rotation2,
      selectedBoardKey1,
      selectedBoardKey2,
    });
    if (action) options.dispatch(action);
  };

  const stagedOverlay = $derived.by<StagedHexOverlay | null>(() => {
    const s = options.state();
    if (!isLiveHuman) return null;

    if (s.phase.kind === 'setup-explorer') {
      const draft = explorerDraft;
      if (!draft) return null;
      return {
        kind: 'tile',
        pos: draft.pos,
        facing: draft.facing,
        confirmLabel: 'Place Explorer',
        onFlip: () => {
          explorerDraft = { pos: draft.pos, facing: flipFacing(draft.facing) };
        },
        onConfirm: confirmStagedPreview,
        onCancel: clearDrafts,
      };
    }

    if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
      const slot = selectedSlot;
      if (!slot || selectedHandCardId === null) return null;
      const valid = placementInfo.validRotationsFor(slot);
      return {
        kind: 'card',
        coord: slot,
        confirmLabel: s.phase.kind === 'setup-place' ? 'Place Card' : 'Play Card',
        canRotate: valid.length > 1,
        onRotateLeft: () => rotatePreview(-1),
        onRotateRight: () => rotatePreview(1),
        onConfirm: confirmStagedPreview,
        onCancel: clearDrafts,
      };
    }

    if (s.phase.kind === 'resolve-power') {
      const power = s.phase.pending.power;
      if (power === 'stealth') {
        const draft = stealthDraft;
        if (!draft) return null;
        return {
          kind: 'tile',
          pos: draft.pos,
          facing: draft.facing,
          confirmLabel: 'Jump Here',
          onFlip: () => {
            stealthDraft = { pos: draft.pos, facing: flipFacing(draft.facing) };
          },
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
      if (power === 'brawn' && selectedBoardKey1 && selectedSlot) {
        const slot = selectedSlot;
        const valid = placementInfo.validRotationsFor(slot);
        return {
          kind: 'card',
          coord: slot,
          confirmLabel: 'Move Card',
          canRotate: valid.length > 1,
          onRotateLeft: () => rotatePreview(-1),
          onRotateRight: () => rotatePreview(1),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
      if (power === 'logic' && selectedBoardKey1) {
        const placed = s.board[selectedBoardKey1];
        if (!placed) return null;
        return {
          kind: 'card',
          coord: placed.coord,
          confirmLabel: 'Rotate Card',
          canRotate: stagedBoardCardRotations.length > 1,
          onRotateLeft: () => rotatePreview(-1),
          onRotateRight: () => rotatePreview(1),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
      if (power === 'creativity' && selectedBoardKey1 && selectedHandCardId !== null) {
        const placed = s.board[selectedBoardKey1];
        if (!placed) return null;
        return {
          kind: 'card',
          coord: placed.coord,
          confirmLabel: 'Exchange',
          canRotate: stagedBoardCardRotations.length > 1,
          onRotateLeft: () => rotatePreview(-1),
          onRotateRight: () => rotatePreview(1),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
      if (
        power === 'deviance' &&
        selectedBoardKey1 &&
        selectedBoardKey2 &&
        stagedDeviancePairs.length > 0
      ) {
        const cardB = s.board[selectedBoardKey2];
        if (!cardB) return null;
        return {
          kind: 'deviance',
          coord: cardB.coord,
          onRotateA: () => rotateDevianceCard('A', 1),
          onRotateB: () => rotateDevianceCard('B', 1),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
    }

    return null;
  });

  const hasRotatableDraft = () => {
    const s = options.state();
    return (
      selectedSlot !== null ||
      (s.phase.kind === 'resolve-power' &&
        (s.phase.pending.power === 'logic' || s.phase.pending.power === 'creativity') &&
        selectedBoardKey1 !== null)
    );
  };

  return {
    selectedHandCardId: () => selectedHandCardId,
    selectedRotation: () => selectedRotation,
    selectedBoardKey1: () => selectedBoardKey1,
    selectedBoardKey2: () => selectedBoardKey2,
    explorerDraft: () => explorerDraft,
    stealthDraft: () => stealthDraft,
    currentMoveStep: () => currentMoveStep,
    placementInfo: () => placementInfo,
    targetableBoardKeys: () => targetableBoardKeys,
    selectedBoardKeys: () => selectedBoardKeys,
    dimmedBoardKeys: () => dimmedBoardKeys,
    tileHighlights: () => tileHighlights,
    placementPreviews: () => placementPreviews,
    stagedOverlay: () => stagedOverlay,
    hasRotatableDraft,
    clearDrafts,
    resetHandSelection,
    rotatePreview,
    handleSelectSlot,
    handleSelectBoardCard,
    handleSelectHandCard,
    confirmStagedPreview,
  };
}
