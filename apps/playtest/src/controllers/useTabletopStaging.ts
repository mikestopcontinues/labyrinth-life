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
import { createMemo, createSignal, type Accessor } from 'solid-js';
import type { PlacementPreview, StagedHexOverlay, TileHighlight } from '../components/HexBoard';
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
  readonly session: Accessor<TableSessionAdapter>;
  readonly state: Accessor<GameState>;
  readonly actingPlayer: Accessor<PlayerState | null>;
  readonly interactionMode: Accessor<PlayInteractionMode>;
  readonly legalActions: Accessor<readonly GameAction[]>;
  readonly dispatch: (action: GameAction) => GameState | null;
  readonly dispatchSequence: (actions: readonly GameAction[]) => GameState | null;
  readonly clearError: () => void;
}

export function useTabletopStaging(options: UseTabletopStagingOptions) {
  const isLiveHuman = createMemo(() => options.interactionMode().kind === 'live-human');
  const [rawSelectedHandCardId, setSelectedHandCardId] = createSignal<number | null>(null);
  const [selectedSlot, setSelectedSlot] = createSignal<HexCoord | null>(null);
  const [selectedRotation, setSelectedRotation] = createSignal<EdgeIdx>(0);
  const [explorerDraft, setExplorerDraft] = createSignal<{
    readonly pos: TilePos;
    readonly facing: Facing;
  } | null>(null);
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
    setExplorerDraft(null);
    setSelectedBoardKey1(null);
    setSelectedBoardKey2(null);
    setRotation2(0);
    setStealthDraft(null);
    options.clearError();
  };

  const resetHandSelection = () => {
    setSelectedHandCardId(null);
  };

  const selectedHandCardId = createMemo<number | null>(() => {
    const s = options.state();
    const actor = options.actingPlayer();
    const raw = rawSelectedHandCardId();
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

  const turnOrderPreview = createMemo(() => {
    const s = options.state();
    const sess = options.session();
    if (!isLiveHuman() || s.phase.kind !== 'choose-turn-order') {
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

  const currentMoveStep = createMemo(() => {
    const s = options.state();
    const sess = options.session();
    if (!isLiveHuman() || s.phase.kind !== 'move') return null;
    const mover = s.players[s.phase.move.targetPlayerId];
    if (!mover?.explorer) return null;
    return {
      mover,
      step: sess.stepExplorer(mover.explorer),
    };
  });

  const placementInfo = createMemo<PlacementInfo>(() => {
    if (!isLiveHuman()) {
      return EMPTY_PLACEMENT_INFO;
    }
    return computePlacementInfo({
      state: options.state(),
      legalActions: options.legalActions(),
      selectedHandCardId: selectedHandCardId(),
      selectedBoardKey1: selectedBoardKey1(),
      chooseOrderPlayActions: turnOrderPreview()?.playActions ?? [],
    });
  });

  const stagedBoardCardRotations = createMemo(() => {
    if (!isLiveHuman()) return [];
    return computeStagedBoardCardRotations(
      options.state(),
      options.legalActions(),
      selectedBoardKey1(),
      selectedHandCardId(),
    );
  });

  const stagedDeviancePairs = createMemo(() => {
    if (!isLiveHuman()) return [];
    return computeStagedDeviancePairs(
      options.state(),
      options.legalActions(),
      selectedBoardKey1(),
      selectedBoardKey2(),
    );
  });

  const targetableBoardKeys = createMemo<ReadonlySet<CoordKey>>(() => {
    if (!isLiveHuman()) return EMPTY_COORD_KEYS;
    return computeTargetableBoardKeys(
      options.state(),
      options.legalActions(),
      selectedBoardKey1(),
      selectedHandCardId(),
    );
  });

  const selectedBoardKeys = createMemo<ReadonlySet<CoordKey>>(() => {
    const keys = new Set<CoordKey>();
    if (!isLiveHuman()) return keys;
    if (selectedBoardKey1()) keys.add(selectedBoardKey1()!);
    if (selectedBoardKey2()) keys.add(selectedBoardKey2()!);
    return keys;
  });

  const dimmedBoardKeys = createMemo<ReadonlySet<CoordKey>>(() => {
    if (!isLiveHuman()) return EMPTY_COORD_KEYS;
    return computeDimmedBoardKeys(
      options.state(),
      selectedBoardKey1(),
      selectedBoardKey2(),
      selectedSlot(),
    );
  });

  const tileHighlights = createMemo<TileHighlight[]>(() => {
    const s = options.state();
    const sess = options.session();
    if (!isLiveHuman()) {
      return [];
    }

    if (s.phase.kind === 'setup-explorer') {
      return sess.getAllBoardTiles().map((pos) => ({
        pos,
        kind: 'explorer-start' as const,
        onSelect: () => {
          const curr = explorerDraft();
          if (curr && tilePosEqual(curr.pos, pos)) {
            setExplorerDraft({ pos, facing: flipFacing(curr.facing) });
          } else {
            setExplorerDraft({ pos, facing: 'out' });
          }
        },
      }));
    }

    if (s.phase.kind === 'choose-turn-order') {
      const simMove = turnOrderPreview()?.moveState;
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
      const moveInfo = currentMoveStep();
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
            const curr = stealthDraft();
            if (curr && tilePosEqual(curr.pos, sc.dest)) {
              setStealthDraft({ pos: sc.dest, facing: flipFacing(curr.facing) });
            } else {
              setStealthDraft({ pos: sc.dest, facing: 'out' });
            }
          },
        }));
    }

    return [];
  });

  const placementPreviews = createMemo<readonly PlacementPreview[]>(() => {
    if (!isLiveHuman()) return [];
    return computePlacementPreviews({
      state: options.state(),
      selectedHandCardId: selectedHandCardId(),
      selectedSlot: selectedSlot(),
      selectedRotation: selectedRotation(),
      rotation2: rotation2(),
      selectedBoardKey1: selectedBoardKey1(),
      selectedBoardKey2: selectedBoardKey2(),
      stagedDeviancePairs: stagedDeviancePairs(),
    });
  });

  const rotatePreview = (delta: 1 | -1) => {
    if (!isLiveHuman()) return;
    const s = options.state();
    if (
      s.phase.kind === 'resolve-power' &&
      (s.phase.pending.power === 'logic' || s.phase.pending.power === 'creativity')
    ) {
      setSelectedRotation(cycleRotation(stagedBoardCardRotations(), selectedRotation(), delta));
      return;
    }
    const slot = selectedSlot();
    const valid = slot ? placementInfo().validRotationsFor(slot) : [];
    setSelectedRotation(cycleRotation(valid, selectedRotation(), delta));
  };

  const rotateDevianceCard = (which: 'A' | 'B', delta: 1 | -1) => {
    if (!isLiveHuman()) return;
    const next = computeDevianceRotationStep(
      stagedDeviancePairs(),
      which,
      selectedRotation(),
      rotation2(),
      delta,
    );
    if (!next) return;
    setSelectedRotation(next.rotA);
    setRotation2(next.rotB);
  };

  const handleSelectSlot = (coord: HexCoord) => {
    if (!isLiveHuman()) return;
    const s = options.state();
    if (s.phase.kind === 'choose-turn-order') {
      const valid = placementInfo().validRotationsFor(coord);
      const next = options.dispatch({ type: 'choose-turn-order', order: 'play-first' });
      if (next) {
        setSelectedSlot(coord);
        if (valid.length > 0) {
          setSelectedRotation(preserveOrFirstRotation(valid, selectedRotation()));
        }
      }
      return;
    }

    setSelectedSlot(coord);
    const valid = placementInfo().validRotationsFor(coord);
    if (valid.length > 0) {
      setSelectedRotation(preserveOrFirstRotation(valid, selectedRotation()));
    }
  };

  const handleSelectBoardCard = (key: CoordKey) => {
    if (!isLiveHuman()) return;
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
      setSelectedBoardKey1(key);
      const validRots = options
        .legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-logic' }> =>
            a.type === 'power-logic' && a.cardKey === key,
        )
        .map((a) => a.rotation);
      if (validRots.length > 0) {
        setSelectedRotation(preserveOrFirstRotation(validRots, selectedRotation()));
      }
      return;
    }
    if (power === 'brawn') {
      setSelectedBoardKey1(key);
      setSelectedSlot(null);
      return;
    }
    if (power === 'creativity') {
      setSelectedBoardKey1(key);
      const handId = selectedHandCardId();
      const validRots = options
        .legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && a.targetKey === key && a.handCardId === handId,
        )
        .map((a) => a.rotation);
      if (validRots.length > 0) {
        setSelectedRotation(preserveOrFirstRotation(validRots, selectedRotation()));
      }
      return;
    }
    if (power === 'deviance') {
      const kA = selectedBoardKey1();
      if (!kA || kA === key) {
        setSelectedBoardKey1(key);
        setSelectedBoardKey2(null);
      } else {
        const match = findLegalDevianceAction(options.legalActions(), kA, key);
        if (!match) return;
        setSelectedBoardKey2(key);
        setSelectedRotation(match.keyA === kA ? match.rotationA : match.rotationB);
        setRotation2(match.keyA === kA ? match.rotationB : match.rotationA);
      }
    }
  };

  const handleSelectHandCard = (cardId: number) => {
    if (!isLiveHuman()) return;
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
    setSelectedHandCardId(cardId);
    const slot = selectedSlot();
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
        setSelectedRotation(preserveOrFirstRotation(rots, selectedRotation()));
      } else {
        setSelectedSlot(null);
      }
    } else if (
      s.phase.kind === 'resolve-power' &&
      s.phase.pending.power === 'creativity' &&
      selectedBoardKey1()
    ) {
      const key = selectedBoardKey1()!;
      const rots = options
        .legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && a.handCardId === cardId && a.targetKey === key,
        )
        .map((a) => a.rotation);
      if (rots.length > 0) {
        setSelectedRotation(preserveOrFirstRotation(rots, selectedRotation()));
      } else {
        setSelectedBoardKey1(null);
      }
    } else {
      setSelectedSlot(null);
    }
  };

  const confirmStagedPreview = () => {
    if (!isLiveHuman()) return;
    const action = resolveConfirmStagedAction({
      state: options.state(),
      explorerDraft: explorerDraft(),
      stealthDraft: stealthDraft(),
      selectedSlot: selectedSlot(),
      selectedHandCardId: selectedHandCardId(),
      selectedRotation: selectedRotation(),
      rotation2: rotation2(),
      selectedBoardKey1: selectedBoardKey1(),
      selectedBoardKey2: selectedBoardKey2(),
    });
    if (action) options.dispatch(action);
  };

  const stagedOverlay = createMemo<StagedHexOverlay | null>(() => {
    const s = options.state();
    if (!isLiveHuman()) return null;

    if (s.phase.kind === 'setup-explorer') {
      const draft = explorerDraft();
      if (!draft) return null;
      return {
        kind: 'tile',
        pos: draft.pos,
        facing: draft.facing,
        confirmLabel: 'Place Explorer',
        onFlip: () => setExplorerDraft({ pos: draft.pos, facing: flipFacing(draft.facing) }),
        onConfirm: confirmStagedPreview,
        onCancel: clearDrafts,
      };
    }

    if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
      const slot = selectedSlot();
      if (!slot || selectedHandCardId() === null) return null;
      const valid = placementInfo().validRotationsFor(slot);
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
        const draft = stealthDraft();
        if (!draft) return null;
        return {
          kind: 'tile',
          pos: draft.pos,
          facing: draft.facing,
          confirmLabel: 'Jump Here',
          onFlip: () => setStealthDraft({ pos: draft.pos, facing: flipFacing(draft.facing) }),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
      if (power === 'brawn' && selectedBoardKey1() && selectedSlot()) {
        const slot = selectedSlot()!;
        const valid = placementInfo().validRotationsFor(slot);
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
      if (power === 'logic' && selectedBoardKey1()) {
        const placed = s.board[selectedBoardKey1()!];
        if (!placed) return null;
        return {
          kind: 'card',
          coord: placed.coord,
          confirmLabel: 'Rotate Card',
          canRotate: stagedBoardCardRotations().length > 1,
          onRotateLeft: () => rotatePreview(-1),
          onRotateRight: () => rotatePreview(1),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
      if (power === 'creativity' && selectedBoardKey1() && selectedHandCardId() !== null) {
        const placed = s.board[selectedBoardKey1()!];
        if (!placed) return null;
        return {
          kind: 'card',
          coord: placed.coord,
          confirmLabel: 'Exchange',
          canRotate: stagedBoardCardRotations().length > 1,
          onRotateLeft: () => rotatePreview(-1),
          onRotateRight: () => rotatePreview(1),
          onConfirm: confirmStagedPreview,
          onCancel: clearDrafts,
        };
      }
      if (
        power === 'deviance' &&
        selectedBoardKey1() &&
        selectedBoardKey2() &&
        stagedDeviancePairs().length > 0
      ) {
        const cardB = s.board[selectedBoardKey2()!];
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
      selectedSlot() !== null ||
      (s.phase.kind === 'resolve-power' &&
        (s.phase.pending.power === 'logic' || s.phase.pending.power === 'creativity') &&
        selectedBoardKey1() !== null)
    );
  };

  return {
    selectedHandCardId,
    selectedRotation,
    selectedBoardKey1,
    selectedBoardKey2,
    explorerDraft,
    stealthDraft,
    currentMoveStep,
    placementInfo,
    targetableBoardKeys,
    selectedBoardKeys,
    dimmedBoardKeys,
    tileHighlights,
    placementPreviews,
    stagedOverlay,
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
