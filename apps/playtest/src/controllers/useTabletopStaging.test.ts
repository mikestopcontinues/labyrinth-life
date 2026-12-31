import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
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
import type * as SolidJs from 'solid-js';
import { describe, expect, it, vi } from 'vitest';

vi.mock('solid-js', async () => {
  const testDir = path.dirname(fileURLToPath(import.meta.url));
  const clientSolidUrl = pathToFileURL(
    path.resolve(testDir, '../../node_modules/solid-js/dist/solid.dev.js'),
  ).href;
  return (await import(clientSolidUrl)) as typeof SolidJs;
});

import { createRoot, createSignal, flush } from 'solid-js';
import type { PlayInteractionMode } from './playSessionHelpers';
import { MpTableSessionAdapter, type TableSessionAdapter } from './tableSessionAdapter';
import { useTabletopStaging } from './useTabletopStaging';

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
      { name: 'Ada', control: 'human', color: PLAYER_COLORS[0]! },
      { name: 'Ben', control: 'human', color: PLAYER_COLORS[1]! },
    ],
    ruleset: CANONICAL_RULESET,
  });
}

describe('useTabletopStaging', () => {
  it('stays inert when interactionMode is not live-human and drives setup-goal -> setup-place -> setup-explorer -> choose-turn-order -> move', () => {
    const sess = createRealHumanSession('staging-e2e-flow');
    const adapter = new MpTableSessionAdapter(sess);
    const clearError = vi.fn();

    const { staging, setMode, state, setState, dispose } = createRoot((d) => {
      const [mode, setModeSignal] = createSignal<PlayInteractionMode>({ kind: 'live-ai' });
      const [st, setSt] = createSignal<GameState>(sess.getState());
      const [legal, setLegal] = createSignal<readonly GameAction[]>(sess.legalActions());

      const dispatch = (action: GameAction): GameState | null => {
        const res = sess.applyAction(action);
        if (!res.ok) return null;
        setSt(res.value);
        setLegal(sess.legalActions());
        return res.value;
      };
      const dispatchSequence = (actions: readonly GameAction[]): GameState | null => {
        let last: GameState | null = st();
        for (const a of actions) {
          last = dispatch(a);
          if (!last) return null;
        }
        return last;
      };

      const s = useTabletopStaging({
        session: () => adapter,
        state: st,
        actingPlayer: () => {
          const cur = st();
          const pIdx =
            cur.phase.kind === 'setup-goal' ||
            cur.phase.kind === 'setup-place' ||
            cur.phase.kind === 'setup-explorer'
              ? cur.phase.playerIndex
              : cur.activePlayerIndex;
          return cur.players[pIdx] ?? null;
        },
        interactionMode: mode,
        legalActions: legal,
        dispatch,
        dispatchSequence,
        clearError,
      });

      return { staging: s, setMode: setModeSignal, state: st, setState: setSt, dispose: d };
    });

    try {
      flush();
      // Inactive mode: everything empty & handlers no-op
      expect(staging.placementInfo().coords).toEqual([]);
      expect(staging.tileHighlights()).toEqual([]);
      expect(staging.placementPreviews()).toEqual([]);
      expect(staging.targetableBoardKeys().size).toBe(0);
      expect(staging.selectedBoardKeys().size).toBe(0);
      expect(staging.dimmedBoardKeys().size).toBe(0);
      expect(staging.stagedOverlay()).toBeNull();
      staging.handleSelectHandCard(state().players[0]!.hand[0]!);
      staging.handleSelectSlot({ q: 0, r: 0 });
      staging.handleSelectBoardCard('0,0');
      staging.rotatePreview(1);
      staging.confirmStagedPreview();
      expect(state().phase).toEqual({ kind: 'setup-goal', playerIndex: 0 });

      // Enable live-human -> setup-goal for both players
      setMode({ kind: 'live-human' });
      flush();
      staging.handleSelectHandCard(state().players[0]!.hand[0]!);
      flush();
      expect(state().phase).toEqual({ kind: 'setup-goal', playerIndex: 1 });
      staging.handleSelectHandCard(state().players[1]!.hand[0]!);
      flush();
      expect(state().phase).toEqual({ kind: 'setup-place', playerIndex: 0 });

      // setup-place: auto-selects first hand card, stages slot, rotates, switches hand card, confirms
      const firstHand = state().players[0]!.hand[0]!;
      const secondHand = state().players[0]!.hand[1]!;
      expect(staging.selectedHandCardId()).toBe(firstHand);
      const firstCoord = staging.placementInfo().coords[0]!;
      expect(firstCoord).toBeDefined();

      staging.rotatePreview(1);
      flush();
      expect(staging.selectedRotation()).toBe(1);
      staging.handleSelectSlot(firstCoord);
      flush();
      expect(staging.selectedRotation()).toBe(1);
      // Tapping/lifting the same hand card while a slot is selected preserves legal rotation
      staging.handleSelectHandCard(firstHand);
      flush();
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
      // Switch hand card while slot is staged
      staging.handleSelectHandCard(secondHand);
      flush();
      expect(staging.selectedHandCardId()).toBe(secondHand);
      staging.handleSelectSlot(staging.placementInfo().coords[0]!);
      flush();
      staging.confirmStagedPreview();
      flush();
      expect(state().phase).toEqual({ kind: 'setup-place', playerIndex: 1 });

      // Player 1 setup-place via overlay.onConfirm
      staging.handleSelectSlot(staging.placementInfo().coords[0]!);
      flush();
      const p1Overlay = staging.stagedOverlay();
      expect(p1Overlay?.kind).toBe('card');
      p1Overlay?.onConfirm();
      flush();
      expect(state().phase).toEqual({ kind: 'setup-explorer', playerIndex: 0 });

      // setup-explorer: tile highlights, double-click flip, overlay flip/cancel/confirm
      const startTiles = staging.tileHighlights();
      expect(startTiles.length).toBeGreaterThan(0);
      startTiles[0]!.onSelect();
      flush();
      expect(staging.explorerDraft()?.facing).toBe('out');
      startTiles[0]!.onSelect();
      flush();
      expect(staging.explorerDraft()?.facing).toBe('in');
      const tileOverlay = staging.stagedOverlay();
      expect(tileOverlay?.kind).toBe('tile');
      if (tileOverlay?.kind === 'tile') {
        tileOverlay.onFlip();
        flush();
        expect(staging.explorerDraft()?.facing).toBe('out');
        tileOverlay.onCancel();
        flush();
        expect(staging.explorerDraft()).toBeNull();
      }
      startTiles[0]!.onSelect();
      flush();
      staging.confirmStagedPreview();
      flush();
      expect(state().phase).toEqual({ kind: 'setup-explorer', playerIndex: 1 });

      staging.tileHighlights()[0]!.onSelect();
      flush();
      staging.confirmStagedPreview();
      flush();
      expect(state().phase.kind).toBe('choose-turn-order');

      // choose-turn-order: move highlights AND play-first slot selection both available
      const moveHighlights = staging.tileHighlights();
      expect(moveHighlights.length).toBeGreaterThan(0);
      const playSlot = staging.placementInfo().coords[0]!;
      expect(playSlot).toBeDefined();

      // Clicking a play slot dispatches choose-turn-order(play-first) and stages the slot
      staging.handleSelectSlot(playSlot);
      flush();
      expect(state().phase.kind).toBe('play-card');
      expect(staging.stagedOverlay()?.kind).toBe('card');
      staging.clearDrafts();
      expect(clearError).toHaveBeenCalled();

      // Rewind back to choose-turn-order and take the move-first highlight path into move phase
      const rewound = sess.rewindTo(sess.actionCount() - 1);
      setState(rewound);
      flush();
      expect(state().phase.kind).toBe('choose-turn-order');
      staging.tileHighlights()[0]!.onSelect();
      flush();
      // Should have dispatched [choose-turn-order(move-first), step-move] cleanly
      expect(['move', 'play-card', 'resolve-power', 'end-turn']).toContain(state().phase.kind);
      staging.resetHandSelection();
    } finally {
      dispose();
      sess.dispose();
    }
  });

  it('handles all resolve-power and trim-hand interactive staging workflows', () => {
    const sess = createRealHumanSession('staging-powers-test');
    // Place 2 setup cards so board has two real CoordKeys
    for (let i = 0; i < 4; i += 1) {
      const legal = sess.legalActions();
      const res = sess.applyAction(legal[0]!);
      if (!res.ok) throw new Error(res.error.message);
    }
    const baseState = sess.getState();
    const boardKeys = Object.keys(baseState.board) as CoordKey[];
    expect(boardKeys.length).toBeGreaterThanOrEqual(2);
    const keyA = boardKeys[0]!;
    const keyB = boardKeys[1]!;
    const handCard0 = baseState.players[0]!.hand[0]!;
    const handCard1 = baseState.players[0]!.hand[1]!;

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

    const { staging, setSt, setLegal, dispose } = createRoot((d) => {
      const [st, setStateSignal] = createSignal<GameState>(baseState);
      const [legal, setLegalSignal] = createSignal<readonly GameAction[]>([]);

      const s = useTabletopStaging({
        session: () => mockSession,
        state: st,
        actingPlayer: () => st().players[0]!,
        interactionMode: () => ({ kind: 'live-human' }),
        legalActions: legal,
        dispatch: (a) => {
          dispatched.push(a);
          return st();
        },
        dispatchSequence: () => st(),
        clearError: vi.fn(),
      });
      return { staging: s, setSt: setStateSignal, setLegal: setLegalSignal, dispose: d };
    });

    try {
      // 1. trim-hand
      setSt({
        ...baseState,
        phase: { kind: 'trim-hand', maxHand: 3, resume: { kind: 'end-turn' } },
      });
      flush();
      staging.handleSelectHandCard(handCard0);
      expect(dispatched.at(-1)).toEqual({ type: 'discard-hand-card', cardId: handCard0 });

      // 2. pick-goal-from-hand (respects disallowCardId for keep-goal-hand)
      setSt({
        ...baseState,
        phase: {
          kind: 'pick-goal-from-hand',
          playerId: 0,
          disallowCardId: handCard0,
          resume: { kind: 'philosophy', isGreedBonus: false },
        },
      });
      flush();
      staging.handleSelectHandCard(handCard0);
      expect(dispatched).toHaveLength(1); // disallowed card ignored
      staging.handleSelectHandCard(handCard1);
      expect(dispatched.at(-1)).toEqual({ type: 'pick-goal-from-hand', cardId: handCard1 });

      // 3. know-how -> Single-Card Sanctuary dispatches power-sanctuary card target when legal
      const targetCardId = baseState.board[keyA]!.cardId;
      setSt({
        ...baseState,
        phase: { kind: 'resolve-power', pending: pendingPower('know-how'), isGreedBonus: false },
      });
      setLegal([
        { type: 'power-sanctuary', protectSelf: true, target: { kind: 'none' } },
        {
          type: 'power-sanctuary',
          protectSelf: false,
          target: { kind: 'card', cardId: targetCardId },
        },
      ]);
      flush();
      staging.handleSelectBoardCard(keyA);
      expect(dispatched.at(-1)).toEqual({
        type: 'power-sanctuary',
        protectSelf: false,
        target: { kind: 'card', cardId: targetCardId },
      });
      // Under know-how Sanctuary slot, clicking an unshieldable card is ignored (no invalid power-know-how)
      const countBeforeUnshieldable = dispatched.length;
      setLegal([{ type: 'power-sanctuary', protectSelf: true, target: { kind: 'none' } }]);
      flush();
      staging.handleSelectBoardCard(keyA);
      expect(dispatched).toHaveLength(countBeforeUnshieldable);

      // Under non-Sanctuary Know-How, board click dispatches power-know-how removal
      setSt({
        ...baseState,
        ruleset: {
          ...baseState.ruleset,
          defense: { slot: 'none', luck: 'draw3-keep3', philosophy: 'discard-blind-top' },
        },
        phase: { kind: 'resolve-power', pending: pendingPower('know-how'), isGreedBonus: false },
      });
      setLegal([{ type: 'power-know-how', cardKey: keyA }]);
      flush();
      staging.handleSelectBoardCard(keyA);
      expect(dispatched.at(-1)).toEqual({ type: 'power-know-how', cardKey: keyA });

      // 4. logic (rotate board card)
      setSt({
        ...baseState,
        phase: { kind: 'resolve-power', pending: pendingPower('logic'), isGreedBonus: false },
      });
      setLegal([
        { type: 'power-logic', cardKey: keyA, rotation: 1 },
        { type: 'power-logic', cardKey: keyA, rotation: 2 },
      ]);
      flush();
      staging.handleSelectBoardCard(keyA);
      flush();
      expect(staging.hasRotatableDraft()).toBe(true);
      expect(staging.selectedBoardKeys().has(keyA)).toBe(true);
      const logicOverlay = staging.stagedOverlay();
      expect(logicOverlay?.kind).toBe('card');
      if (logicOverlay?.kind === 'card') {
        expect(logicOverlay.confirmLabel).toBe('Rotate Card');
        logicOverlay.onRotateRight?.();
        flush();
        logicOverlay.onRotateLeft?.();
        flush();
        logicOverlay.onConfirm();
      }
      expect(dispatched.at(-1)).toEqual({ type: 'power-logic', cardKey: keyA, rotation: 1 });
      staging.clearDrafts();

      // 5. brawn (move board card to empty slot)
      const destCoord = { q: 2, r: 0 };
      setSt({
        ...baseState,
        phase: { kind: 'resolve-power', pending: pendingPower('brawn'), isGreedBonus: false },
      });
      setLegal([
        { type: 'power-brawn', fromKey: keyA, toCoord: destCoord, rotation: 0 },
        { type: 'power-brawn', fromKey: keyA, toCoord: destCoord, rotation: 3 },
      ]);
      flush();
      staging.handleSelectBoardCard(keyA);
      staging.handleSelectSlot(destCoord);
      flush();
      const brawnOverlay = staging.stagedOverlay();
      expect(brawnOverlay?.kind).toBe('card');
      if (brawnOverlay?.kind === 'card') {
        expect(brawnOverlay.confirmLabel).toBe('Move Card');
        brawnOverlay.onRotateRight?.();
        flush();
        brawnOverlay.onConfirm();
      }
      expect(dispatched.at(-1)).toEqual({
        type: 'power-brawn',
        fromKey: keyA,
        toCoord: destCoord,
        rotation: 3,
      });
      staging.clearDrafts();

      // 6. creativity (exchange hand card with board card, including hand-card switch)
      setSt({
        ...baseState,
        phase: { kind: 'resolve-power', pending: pendingPower('creativity'), isGreedBonus: false },
      });
      setLegal([
        { type: 'power-creativity', handCardId: handCard0, targetKey: keyA, rotation: 0 },
        { type: 'power-creativity', handCardId: handCard0, targetKey: keyA, rotation: 2 },
      ]);
      flush();
      staging.handleSelectHandCard(handCard0);
      staging.handleSelectBoardCard(keyA);
      flush();
      const creatOverlay = staging.stagedOverlay();
      expect(creatOverlay?.kind).toBe('card');
      if (creatOverlay?.kind === 'card') {
        expect(creatOverlay.confirmLabel).toBe('Exchange');
        creatOverlay.onRotateRight?.();
        flush();
        creatOverlay.onConfirm();
      }
      expect(dispatched.at(-1)).toEqual({
        type: 'power-creativity',
        handCardId: handCard0,
        targetKey: keyA,
        rotation: 2,
      });
      // Switching to a hand card with no legal creativity action clears selectedBoardKey1
      staging.handleSelectHandCard(handCard1);
      flush();
      expect(staging.selectedBoardKey1()).toBeNull();
      staging.clearDrafts();

      // 7. deviance (swap 2 board cards + rotate A/B + illegal partner rejected)
      setSt({
        ...baseState,
        phase: { kind: 'resolve-power', pending: pendingPower('deviance'), isGreedBonus: false },
      });
      setLegal([
        { type: 'power-deviance', keyA, keyB, rotationA: 0, rotationB: 0 },
        { type: 'power-deviance', keyA, keyB, rotationA: 2, rotationB: 0 },
        { type: 'power-deviance', keyA, keyB, rotationA: 2, rotationB: 4 },
      ]);
      flush();
      staging.handleSelectBoardCard(keyA);
      flush();
      staging.handleSelectBoardCard(keyA); // re-clicking same key keeps key1 and clears key2
      flush();
      staging.handleSelectBoardCard('9,9'); // illegal partner ignored
      flush();
      expect(staging.selectedBoardKey2()).toBeNull();
      staging.handleSelectBoardCard(keyB);
      flush();
      expect(staging.selectedBoardKey2()).toBe(keyB);
      expect(staging.dimmedBoardKeys().size).toBeGreaterThanOrEqual(0);
      const devOverlay = staging.stagedOverlay();
      expect(devOverlay?.kind).toBe('deviance');
      if (devOverlay?.kind === 'deviance') {
        devOverlay.onRotateA();
        flush();
        devOverlay.onRotateB();
        flush();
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

      // 8. stealth (shortcut highlights, flip, confirm)
      const withExplorer: GameState = {
        ...baseState,
        players: baseState.players.map((p, idx) =>
          idx === 0 ? { ...p, explorer: { pos: startPos, facing: 'out' as const } } : p,
        ),
        phase: { kind: 'resolve-power', pending: pendingPower('stealth'), isGreedBonus: false },
      };
      setSt(withExplorer);
      flush();
      const stealthTiles = staging.tileHighlights();
      expect(stealthTiles).toHaveLength(1);
      stealthTiles[0]!.onSelect();
      flush();
      expect(staging.stealthDraft()?.facing).toBe('out');
      stealthTiles[0]!.onSelect();
      flush();
      expect(staging.stealthDraft()?.facing).toBe('in');
      const stealthOverlay = staging.stagedOverlay();
      expect(stealthOverlay?.kind).toBe('tile');
      if (stealthOverlay?.kind === 'tile') {
        expect(stealthOverlay.confirmLabel).toBe('Jump Here');
        stealthOverlay.onFlip();
        flush();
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
