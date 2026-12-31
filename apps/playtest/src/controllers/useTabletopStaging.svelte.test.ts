import {
  CANONICAL_RULESET,
  GameSessionClient,
  PLAYER_COLORS,
  type CoordKey,
  type GameAction,
  type GameState,
  type PendingPowerContext,
  type PowerName,
  type TilePos,
} from '@lablife/engine';
import { flushSync } from 'svelte';
import { describe, expect, it, vi } from 'vitest';
import type { PlayInteractionMode } from './playSessionHelpers';
import { MpTableSessionAdapter, type TableSessionAdapter } from './tableSessionAdapter';
import { useTabletopStaging } from './useTabletopStaging.svelte';

function pendingPower(power: PowerName): PendingPowerContext {
  return {
    power,
    sourceKey: 'played:0',
    chainSources: [],
    chainPowers: [],
    greedDepth: 0,
  };
}

function createRealHumanSession(seed: string): GameSessionClient {
  return GameSessionClient.create({
    seed,
    players: [
      { name: 'Ada', control: 'human', color: PLAYER_COLORS[0] },
      { name: 'Ben', control: 'human', color: PLAYER_COLORS[1] },
    ],
    ruleset: CANONICAL_RULESET,
  });
}

describe('useTabletopStaging', () => {
  it('stays inert when interactionMode is not live-human and drives setup-goal -> setup-place -> setup-explorer -> choose-turn-order -> move', () => {
    const sess = createRealHumanSession('staging-e2e-flow');
    const adapter = new MpTableSessionAdapter(sess);
    const clearError = vi.fn();

    let mode = $state.raw<PlayInteractionMode>({ kind: 'live-ai' });
    let st = $state.raw<GameState>(sess.getState());
    let legal = $state.raw<readonly GameAction[]>(sess.legalActions());

    const dispatch = (action: GameAction): GameState | null => {
      const res = sess.applyAction(action);
      if (!res.ok) return null;
      st = res.value;
      legal = sess.legalActions();
      return res.value;
    };
    const dispatchSequence = (actions: readonly GameAction[]): GameState | null => {
      let last: GameState | null = st;
      for (const a of actions) {
        last = dispatch(a);
        if (!last) return null;
      }
      return last;
    };

    let staging!: ReturnType<typeof useTabletopStaging>;
    const dispose = $effect.root(() => {
      staging = useTabletopStaging({
        session: () => adapter,
        state: () => st,
        actingPlayer: () => {
          const cur = st;
          const pIdx =
            cur.phase.kind === 'setup-goal' ||
            cur.phase.kind === 'setup-place' ||
            cur.phase.kind === 'setup-explorer'
              ? cur.phase.playerIndex
              : cur.activePlayerIndex;
          return cur.players[pIdx] ?? null;
        },
        interactionMode: () => mode,
        legalActions: () => legal,
        dispatch,
        dispatchSequence,
        clearError,
      });
    });

    try {
      flushSync();
      expect(staging.placementInfo().coords).toEqual([]);
      expect(staging.tileHighlights()).toEqual([]);
      expect(staging.placementPreviews()).toEqual([]);
      expect(staging.targetableBoardKeys().size).toBe(0);
      expect(staging.selectedBoardKeys().size).toBe(0);
      expect(staging.dimmedBoardKeys().size).toBe(0);
      expect(staging.stagedOverlay()).toBeNull();
      staging.handleSelectHandCard(st.players[0].hand[0]);
      staging.handleSelectSlot({ q: 0, r: 0 });
      staging.handleSelectBoardCard('0,0');
      staging.rotatePreview(1);
      staging.confirmStagedPreview();
      expect(st.phase).toEqual({ kind: 'setup-goal', playerIndex: 0 });

      mode = { kind: 'live-human' };
      flushSync();
      staging.handleSelectHandCard(st.players[0].hand[0]);
      flushSync();
      expect(st.phase).toEqual({ kind: 'setup-goal', playerIndex: 1 });
      staging.handleSelectHandCard(st.players[1].hand[0]);
      flushSync();
      expect(st.phase).toEqual({ kind: 'setup-place', playerIndex: 0 });

      const firstHand = st.players[0].hand[0];
      const secondHand = st.players[0].hand[1];
      expect(staging.selectedHandCardId()).toBe(firstHand);
      const firstCoord = staging.placementInfo().coords[0];
      expect(firstCoord).toBeDefined();

      staging.rotatePreview(1);
      flushSync();
      expect(staging.selectedRotation()).toBe(1);
      staging.handleSelectSlot(firstCoord);
      flushSync();
      expect(staging.selectedRotation()).toBe(1);
      staging.handleSelectHandCard(firstHand);
      flushSync();
      expect(staging.selectedRotation()).toBe(1);
      expect(staging.hasRotatableDraft()).toBe(true);
      expect(staging.placementPreviews()).toHaveLength(1);
      const cardOverlay = staging.stagedOverlay();
      expect(cardOverlay?.kind).toBe('card');
      if (cardOverlay?.kind === 'card') {
        expect(cardOverlay.confirmLabel).toBe('Place Card');
        cardOverlay.onRotateRight?.();
        cardOverlay.onRotateLeft?.();
      }
      staging.handleSelectHandCard(secondHand);
      flushSync();
      expect(staging.selectedHandCardId()).toBe(secondHand);
      staging.handleSelectSlot(staging.placementInfo().coords[0]);
      flushSync();
      staging.confirmStagedPreview();
      flushSync();
      expect(st.phase).toEqual({ kind: 'setup-place', playerIndex: 1 });

      staging.handleSelectSlot(staging.placementInfo().coords[0]);
      flushSync();
      const p1Overlay = staging.stagedOverlay();
      expect(p1Overlay?.kind).toBe('card');
      p1Overlay?.onConfirm();
      flushSync();
      expect(st.phase).toEqual({ kind: 'setup-explorer', playerIndex: 0 });

      const startTiles = staging.tileHighlights();
      expect(startTiles.length).toBeGreaterThan(0);
      startTiles[0].onSelect();
      flushSync();
      expect(staging.explorerDraft()?.facing).toBe('out');
      startTiles[0].onSelect();
      flushSync();
      expect(staging.explorerDraft()?.facing).toBe('in');
      const tileOverlay = staging.stagedOverlay();
      expect(tileOverlay?.kind).toBe('tile');
      if (tileOverlay?.kind === 'tile') {
        tileOverlay.onFlip();
        flushSync();
        expect(staging.explorerDraft()?.facing).toBe('out');
        tileOverlay.onCancel();
        flushSync();
        expect(staging.explorerDraft()).toBeNull();
      }
      startTiles[0].onSelect();
      flushSync();
      staging.confirmStagedPreview();
      flushSync();
      expect(st.phase).toEqual({ kind: 'setup-explorer', playerIndex: 1 });

      staging.tileHighlights()[0].onSelect();
      flushSync();
      staging.confirmStagedPreview();
      flushSync();
      expect(st.phase.kind).toBe('choose-turn-order');

      const moveHighlights = staging.tileHighlights();
      expect(moveHighlights.length).toBeGreaterThan(0);
      const playSlot = staging.placementInfo().coords[0];
      expect(playSlot).toBeDefined();

      staging.handleSelectSlot(playSlot);
      flushSync();
      expect(st.phase.kind).toBe('play-card');
      expect(staging.stagedOverlay()?.kind).toBe('card');
      staging.clearDrafts();
      expect(clearError).toHaveBeenCalled();

      st = sess.rewindTo(sess.actionCount() - 1);
      flushSync();
      expect(st.phase.kind).toBe('choose-turn-order');
      staging.tileHighlights()[0].onSelect();
      flushSync();
      expect(['move', 'play-card', 'resolve-power', 'end-turn']).toContain(st.phase.kind);
      staging.resetHandSelection();
    } finally {
      dispose();
      sess.dispose();
    }
  });

  it('handles all resolve-power and trim-hand interactive staging workflows', () => {
    const sess = createRealHumanSession('staging-powers-test');
    for (let i = 0; i < 4; i += 1) {
      const legal = sess.legalActions();
      const res = sess.applyAction(legal[0]);
      if (!res.ok) throw new Error(res.error.message);
    }
    const baseState = sess.getState();
    const boardKeys = Object.keys(baseState.board) as CoordKey[];
    expect(boardKeys.length).toBeGreaterThanOrEqual(2);
    const keyA = boardKeys[0];
    const keyB = boardKeys[1];
    const handCard0 = baseState.players[0].hand[0];
    const handCard1 = baseState.players[0].hand[1];

    const stealthDest: TilePos = { cardKey: keyB, worldEdge: 2, portal: 'outer' };
    const startPos: TilePos = { cardKey: keyA, worldEdge: 0, portal: 'outer' };

    const dispatched: GameAction[] = [];
    let seenStealthMode: string | undefined;
    const baseAdapter = new MpTableSessionAdapter(sess);
    const mockSession: TableSessionAdapter = {
      kind: baseAdapter.kind,
      get isDisposed() {
        return baseAdapter.isDisposed;
      },
      getState: () => baseAdapter.getState(),
      legalActions: (max) => baseAdapter.legalActions(max),
      applyAction: (act) => baseAdapter.applyAction(act),
      previewAction: (act) => baseAdapter.previewAction(act),
      previewLegalActions: (act, max) => baseAdapter.previewLegalActions(act, max),
      rewindTo: (count) => baseAdapter.rewindTo(count),
      actionCount: () => baseAdapter.actionCount(),
      toReplayJson: () => baseAdapter.toReplayJson(),
      chooseAiAction: (diff, rng, sims, slot) => baseAdapter.chooseAiAction(diff, rng, sims, slot),
      stepExplorer: (exp, override) => baseAdapter.stepExplorer(exp, override),
      getAllBoardTiles: (override) => baseAdapter.getAllBoardTiles(override),
      getStealthShortcuts: (_pos, opts) => {
        seenStealthMode = opts?.stealthMode;
        return [{ dest: stealthDest, enteredCardKeys: [keyB] }];
      },
      dispose: () => baseAdapter.dispose(),
    };

    let st = $state.raw<GameState>(baseState);
    let legal = $state.raw<readonly GameAction[]>([]);
    let staging!: ReturnType<typeof useTabletopStaging>;
    const dispose = $effect.root(() => {
      staging = useTabletopStaging({
        session: () => mockSession,
        state: () => st,
        actingPlayer: () => st.players[0],
        interactionMode: () => ({ kind: 'live-human' }),
        legalActions: () => legal,
        dispatch: (a) => {
          dispatched.push(a);
          return st;
        },
        dispatchSequence: () => st,
        clearError: vi.fn(),
      });
    });

    try {
      st = {
        ...baseState,
        phase: { kind: 'trim-hand', maxHand: 3, resume: { kind: 'end-turn' } },
      };
      flushSync();
      staging.handleSelectHandCard(handCard0);
      expect(dispatched.at(-1)).toEqual({ type: 'discard-hand-card', cardId: handCard0 });

      st = {
        ...baseState,
        phase: {
          kind: 'pick-goal-from-hand',
          playerId: 0,
          disallowCardId: handCard0,
          resume: { kind: 'philosophy', isGreedBonus: false },
        },
      };
      flushSync();
      staging.handleSelectHandCard(handCard0);
      expect(dispatched).toHaveLength(1);
      staging.handleSelectHandCard(handCard1);
      expect(dispatched.at(-1)).toEqual({ type: 'pick-goal-from-hand', cardId: handCard1 });

      const targetCardId = baseState.board[keyA].cardId;
      st = {
        ...baseState,
        phase: { kind: 'resolve-power', pending: pendingPower('know-how'), isGreedBonus: false },
      };
      legal = [
        { type: 'power-sanctuary', protectSelf: true, target: { kind: 'none' } },
        {
          type: 'power-sanctuary',
          protectSelf: false,
          target: { kind: 'card', cardId: targetCardId },
        },
      ];
      flushSync();
      staging.handleSelectBoardCard(keyA);
      expect(dispatched.at(-1)).toEqual({
        type: 'power-sanctuary',
        protectSelf: false,
        target: { kind: 'card', cardId: targetCardId },
      });
      const countBeforeUnshieldable = dispatched.length;
      legal = [{ type: 'power-sanctuary', protectSelf: true, target: { kind: 'none' } }];
      flushSync();
      staging.handleSelectBoardCard(keyA);
      expect(dispatched).toHaveLength(countBeforeUnshieldable);

      st = {
        ...baseState,
        ruleset: {
          ...baseState.ruleset,
          defense: { slot: 'none', luck: 'draw3-keep3', philosophy: 'discard-blind-top' },
        },
        phase: { kind: 'resolve-power', pending: pendingPower('know-how'), isGreedBonus: false },
      };
      legal = [{ type: 'power-know-how', cardKey: keyA }];
      flushSync();
      staging.handleSelectBoardCard(keyA);
      expect(dispatched.at(-1)).toEqual({ type: 'power-know-how', cardKey: keyA });

      st = {
        ...baseState,
        phase: { kind: 'resolve-power', pending: pendingPower('logic'), isGreedBonus: false },
      };
      legal = [
        { type: 'power-logic', cardKey: keyA, rotation: 1 },
        { type: 'power-logic', cardKey: keyA, rotation: 2 },
      ];
      flushSync();
      staging.handleSelectBoardCard(keyA);
      flushSync();
      expect(staging.hasRotatableDraft()).toBe(true);
      expect(staging.selectedBoardKeys().has(keyA)).toBe(true);
      const logicOverlay = staging.stagedOverlay();
      expect(logicOverlay?.kind).toBe('card');
      if (logicOverlay?.kind === 'card') {
        expect(logicOverlay.confirmLabel).toBe('Rotate Card');
        logicOverlay.onRotateRight?.();
        flushSync();
        logicOverlay.onRotateLeft?.();
        flushSync();
        logicOverlay.onConfirm();
      }
      expect(dispatched.at(-1)).toEqual({ type: 'power-logic', cardKey: keyA, rotation: 1 });
      staging.clearDrafts();

      const destCoord = { q: 2, r: 0 };
      st = {
        ...baseState,
        phase: { kind: 'resolve-power', pending: pendingPower('brawn'), isGreedBonus: false },
      };
      legal = [
        { type: 'power-brawn', fromKey: keyA, toCoord: destCoord, rotation: 0 },
        { type: 'power-brawn', fromKey: keyA, toCoord: destCoord, rotation: 3 },
      ];
      flushSync();
      staging.handleSelectBoardCard(keyA);
      staging.handleSelectSlot(destCoord);
      flushSync();
      const brawnOverlay = staging.stagedOverlay();
      expect(brawnOverlay?.kind).toBe('card');
      if (brawnOverlay?.kind === 'card') {
        expect(brawnOverlay.confirmLabel).toBe('Move Card');
        brawnOverlay.onRotateRight?.();
        flushSync();
        brawnOverlay.onConfirm();
      }
      expect(dispatched.at(-1)).toEqual({
        type: 'power-brawn',
        fromKey: keyA,
        toCoord: destCoord,
        rotation: 3,
      });
      staging.clearDrafts();

      st = {
        ...baseState,
        phase: { kind: 'resolve-power', pending: pendingPower('creativity'), isGreedBonus: false },
      };
      legal = [
        { type: 'power-creativity', handCardId: handCard0, targetKey: keyA, rotation: 0 },
        { type: 'power-creativity', handCardId: handCard0, targetKey: keyA, rotation: 2 },
      ];
      flushSync();
      staging.handleSelectHandCard(handCard0);
      staging.handleSelectBoardCard(keyA);
      flushSync();
      const creatOverlay = staging.stagedOverlay();
      expect(creatOverlay?.kind).toBe('card');
      if (creatOverlay?.kind === 'card') {
        expect(creatOverlay.confirmLabel).toBe('Exchange');
        creatOverlay.onRotateRight?.();
        flushSync();
        creatOverlay.onConfirm();
      }
      expect(dispatched.at(-1)).toEqual({
        type: 'power-creativity',
        handCardId: handCard0,
        targetKey: keyA,
        rotation: 2,
      });
      staging.handleSelectHandCard(handCard1);
      flushSync();
      expect(staging.selectedBoardKey1()).toBeNull();
      staging.clearDrafts();

      st = {
        ...baseState,
        phase: { kind: 'resolve-power', pending: pendingPower('deviance'), isGreedBonus: false },
      };
      legal = [
        { type: 'power-deviance', keyA, keyB, rotationA: 0, rotationB: 0 },
        { type: 'power-deviance', keyA, keyB, rotationA: 2, rotationB: 0 },
        { type: 'power-deviance', keyA, keyB, rotationA: 2, rotationB: 4 },
      ];
      flushSync();
      staging.handleSelectBoardCard(keyA);
      flushSync();
      staging.handleSelectBoardCard(keyA);
      flushSync();
      staging.handleSelectBoardCard('9,9');
      flushSync();
      expect(staging.selectedBoardKey2()).toBeNull();
      staging.handleSelectBoardCard(keyB);
      flushSync();
      expect(staging.selectedBoardKey2()).toBe(keyB);
      expect(staging.dimmedBoardKeys().size).toBeGreaterThanOrEqual(0);
      const devOverlay = staging.stagedOverlay();
      expect(devOverlay?.kind).toBe('deviance');
      if (devOverlay?.kind === 'deviance') {
        devOverlay.onRotateA();
        flushSync();
        devOverlay.onRotateB();
        flushSync();
        devOverlay.onConfirm();
      }
      expect(dispatched.at(-1)).toEqual({
        type: 'power-deviance',
        keyA,
        keyB,
        rotationA: 2,
        rotationB: 4,
      });
      staging.clearDrafts();

      const withExplorer: GameState = {
        ...baseState,
        players: baseState.players.map((p, idx) =>
          idx === 0 ? { ...p, explorer: { pos: startPos, facing: 'out' as const } } : p,
        ),
        phase: { kind: 'resolve-power', pending: pendingPower('stealth'), isGreedBonus: false },
      };
      st = withExplorer;
      flushSync();
      const stealthTiles = staging.tileHighlights();
      expect(stealthTiles).toHaveLength(1);
      stealthTiles[0].onSelect();
      flushSync();
      expect(staging.stealthDraft()?.facing).toBe('out');
      stealthTiles[0].onSelect();
      flushSync();
      expect(staging.stealthDraft()?.facing).toBe('in');
      const stealthOverlay = staging.stagedOverlay();
      expect(stealthOverlay?.kind).toBe('tile');
      if (stealthOverlay?.kind === 'tile') {
        expect(stealthOverlay.confirmLabel).toBe('Jump Here');
        stealthOverlay.onFlip();
        flushSync();
        expect(staging.stealthDraft()?.facing).toBe('out');
        stealthOverlay.onConfirm();
      }
      expect(dispatched.at(-1)).toEqual({
        type: 'power-stealth',
        dest: stealthDest,
        facing: 'out',
      });
      expect(seenStealthMode).toBe(baseState.ruleset.stealth);
    } finally {
      dispose();
      sess.dispose();
    }
  });
});
