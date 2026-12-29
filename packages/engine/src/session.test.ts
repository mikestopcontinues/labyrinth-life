import { beforeAll, describe, expect, test } from 'vitest';
import { chooseAiAction, createAiRng } from './ai';
import { createCanonicalDeck, PLAYER_COLORS } from './deck';
import {
  applyAction,
  createGame,
  getLegalActions,
  tryCanonicalizeReplayJson,
  validateStateInvariants,
} from './engine';
import {
  getAllBoardTiles,
  getCardTiles,
  getPathConnectedNeighbors,
  getStealthShortcuts,
  isBoardConnectivityValid,
  stepExplorer,
} from './graph';
import {
  CANONICAL_RULESET,
  createRuleset,
  getEffectivePlaymatRadius,
  getEffectivePlaymatRimMode,
} from './ruleset';
import { GameSessionClient } from './session';
import type { GameAction, GameState, PlayerConfig } from './types';
import { initEngine } from '#wasm-runtime';

beforeAll(async () => {
  await initEngine();
});

const TWO_PLAYERS: readonly PlayerConfig[] = [
  { name: 'Alice', control: 'human', color: PLAYER_COLORS[0]! },
  { name: 'Bob', control: 'medium', color: PLAYER_COLORS[1]! },
];

describe('GameSessionClient', () => {
  test('maintains bit-for-bit differential parity with stateless engine over a full match', () => {
    const ruleset = createRuleset({
      turnOrderMode: 'choice-per-turn',
      optionalPower: true,
      marketMode: 'open2',
      creativityMode: 'board-or-market',
    });
    const opts = {
      seed: 'session-diff-parity-full',
      players: TWO_PLAYERS,
      targetPoints: 5,
      ruleset,
    };

    let stateless: GameState = createGame(opts);
    const session = GameSessionClient.create(opts);
    try {
      const initial = session.getState();
      const canonicalCards = initial.cardsById;
      expect(initial).toEqual(stateless);
      expect(session.actionCount()).toBe(0);
      expect(session.isGameOver()).toBe(false);
      expect(session.isDisposed).toBe(false);

      // Subsequent getState() reuses the exact same immutable cardsById reference
      const secondRead = session.getState();
      expect(secondRead.cardsById).toBe(canonicalCards);
      expect(secondRead).toEqual(initial);

      const rng = createAiRng('session-parity-driver');
      let steps = 0;
      while (stateless.phase.kind !== 'game-over' && steps < 180) {
        const expectedLegal = getLegalActions(stateless);
        const sessionLegal = session.legalActions();
        expect(sessionLegal).toEqual(expectedLegal);
        expect(session.legalActions(4)).toEqual(getLegalActions(stateless, 4));

        const chosen = chooseAiAction(stateless, 'medium', rng);
        const statelessRes = applyAction(stateless, chosen);
        const sessionRes = session.applyAction(chosen);

        expect(statelessRes.ok).toBe(true);
        expect(sessionRes.ok).toBe(true);
        if (!statelessRes.ok || !sessionRes.ok) break;

        stateless = statelessRes.value;
        expect(sessionRes.value).toEqual(stateless);
        expect(sessionRes.value.cardsById).toBe(canonicalCards);

        steps += 1;
        expect(session.actionCount()).toBe(steps);
        expect(session.isGameOver()).toBe(stateless.phase.kind === 'game-over');
      }

      expect(steps).toBeGreaterThan(10);
      expect(session.validateInvariants()).toEqual(validateStateInvariants(stateless));

      // Replay JSON passes tryCanonicalizeReplayJson with identical actionCount and seed
      const replayJson = session.toReplayJson();
      const canonical = tryCanonicalizeReplayJson(replayJson);
      expect(canonical.ok).toBe(true);
      if (!canonical.ok) return;
      expect(canonical.value.seed).toBe(opts.seed);
      expect(canonical.value.actionCount).toBe(steps);
      expect(canonical.value.playerCount).toBe(2);
    } finally {
      session.dispose();
    }
  });

  test('supports non-mutating previewAction and previewLegalActions plus error isolation', () => {
    const ruleset = createRuleset({ turnOrderMode: 'choice-per-turn' });
    const session = GameSessionClient.create({
      seed: 'session-preview-test',
      players: TWO_PLAYERS,
      targetPoints: 8,
      ruleset,
    });
    try {
      const init = session.getState();
      const canonicalCards = init.cardsById;

      // Advance 6 setup actions to reach choose-turn-order
      for (let i = 0; i < 6; i += 1) {
        const legal = session.legalActions(16);
        const res = session.applyAction(legal[0]!);
        expect(res.ok).toBe(true);
      }

      const liveBefore = session.getState();
      expect(liveBefore.phase.kind).toBe('choose-turn-order');
      expect(session.actionCount()).toBe(6);

      // Preview move-first and play-first without mutating live session
      const movePreview = session.previewAction({
        type: 'choose-turn-order',
        order: 'move-first',
      });
      expect(movePreview.ok).toBe(true);
      if (movePreview.ok) {
        expect(movePreview.value.phase.kind).toBe('move');
        expect(movePreview.value.cardsById).toBe(canonicalCards);
        expect(movePreview.value).toEqual(
          applyAction(liveBefore, { type: 'choose-turn-order', order: 'move-first' }).ok
            ? (
                applyAction(liveBefore, {
                  type: 'choose-turn-order',
                  order: 'move-first',
                }) as { readonly ok: true; readonly value: GameState }
              ).value
            : null,
        );
      }

      const playPreviewRes = session.previewAction({
        type: 'choose-turn-order',
        order: 'play-first',
      });
      expect(playPreviewRes.ok).toBe(true);
      const previewPlayLegal = session.previewLegalActions({
        type: 'choose-turn-order',
        order: 'play-first',
      });
      expect(previewPlayLegal.length).toBeGreaterThan(0);
      if (playPreviewRes.ok) {
        expect(previewPlayLegal).toEqual(getLegalActions(playPreviewRes.value));
      }
      expect(
        session.previewLegalActions({ type: 'choose-turn-order', order: 'play-first' }, 3),
      ).toHaveLength(Math.min(3, previewPlayLegal.length));

      // Illegal preview / apply returns Result Err cleanly and never mutates session
      const illegalPreview = session.previewAction({ type: 'step-move' });
      expect(illegalPreview.ok).toBe(false);
      const illegalApply = session.applyAction({ type: 'setup-goal', cardId: 999 });
      expect(illegalApply.ok).toBe(false);
      expect(() => session.previewLegalActions({ type: 'step-move' })).toThrow();

      expect(session.actionCount()).toBe(6);
      expect(session.getState()).toEqual(liveBefore);
    } finally {
      session.dispose();
    }
  });

  test('rewinds deterministically to any prefix while preserving canonicalCardsById identity', () => {
    const session = GameSessionClient.create({
      seed: 'session-rewind-parity',
      players: TWO_PLAYERS,
      targetPoints: 8,
      ruleset: CANONICAL_RULESET,
    });
    try {
      const snapshots: GameState[] = [session.getState()];
      const canonicalCards = snapshots[0]!.cardsById;

      for (let i = 0; i < 12 && !session.isGameOver(); i += 1) {
        const act = session.chooseAiAction('easy', `rewind-step-${String(i)}`);
        const res = session.applyAction(act);
        expect(res.ok).toBe(true);
        if (res.ok) snapshots.push(res.value);
      }

      const finalCount = session.actionCount();
      expect(finalCount).toBe(12);

      // Rewind to current count is a safe no-op
      const sameState = session.rewindTo(finalCount);
      expect(sameState).toEqual(snapshots[finalCount]);
      expect(sameState.cardsById).toBe(canonicalCards);

      // Reject negative, non-integer, and out-of-range rewinds
      expect(() => session.rewindTo(-1)).toThrow();
      expect(() => session.rewindTo(1.5)).toThrow();
      expect(() => session.rewindTo(finalCount + 1)).toThrow();
      expect(session.actionCount()).toBe(finalCount);

      // Rewind to intermediate step 5 -> bit-exact match including events
      const at5 = session.rewindTo(5);
      expect(session.actionCount()).toBe(5);
      expect(at5).toEqual(snapshots[5]);
      expect(at5.cardsById).toBe(canonicalCards);

      // Rewind to 0 -> initial state
      const at0 = session.rewindTo(0);
      expect(session.actionCount()).toBe(0);
      expect(at0).toEqual(snapshots[0]);
      expect(at0.cardsById).toBe(canonicalCards);
    } finally {
      session.dispose();
    }
  });

  test('fromReplay restores players, optional deck, and AI decisions identically', () => {
    const seed = 'session-from-replay-meta';
    const deck = createCanonicalDeck(seed);
    const session = GameSessionClient.create({
      seed,
      players: TWO_PLAYERS,
      targetPoints: 9,
      ruleset: CANONICAL_RULESET,
      deck,
    });

    let bareRestored: GameSessionClient | null = null;
    let richRestored: GameSessionClient | null = null;
    try {
      for (let i = 0; i < 10 && !session.isGameOver(); i += 1) {
        const act = session.chooseAiAction('medium', `rep-${String(i)}`);
        const res = session.applyAction(act);
        expect(res.ok).toBe(true);
      }
      const liveState = session.getState();
      const replayJson = session.toReplayJson();

      // Bare restore (as used by aiWorker) chooses the exact same AI action without calling getState()
      bareRestored = GameSessionClient.fromReplay(replayJson);
      expect(bareRestored.actionCount()).toBe(10);
      const liveAi = session.chooseAiAction('medium', 'next-move-seed', 0, 'default');
      const bareAi = bareRestored.chooseAiAction('medium', 'next-move-seed', 0, 'default');
      expect(bareAi).toEqual(liveAi);

      // Calling applyAction before getState hydrates canonicalCardsById lazily
      const applied = bareRestored.applyAction(bareAi);
      expect(applied.ok).toBe(true);
      if (applied.ok) {
        expect(Object.keys(applied.value.cardsById)).toHaveLength(120);
      }

      // Rich restore preserves custom player names/controls/colors and deck role names
      richRestored = GameSessionClient.fromReplay(replayJson, TWO_PLAYERS, deck);
      const richState = richRestored.getState();
      expect(richState.players).toEqual(liveState.players);
      expect(richState.board).toEqual(liveState.board);
      expect(richState.cardsById).toEqual(liveState.cardsById);
      expect(richRestored.toReplayJson()).toBe(replayJson);
    } finally {
      richRestored?.dispose();
      bareRestored?.dispose();
      session.dispose();
    }
  });

  test('session-backed graph queries match stateless graph helpers on live and overridden boards', () => {
    const ruleset = createRuleset({ infinitePlaymat: true, playmatRimMode: 'half9-loops' });
    const session = GameSessionClient.create({
      seed: 'session-graph-parity',
      players: TWO_PLAYERS,
      targetPoints: 8,
      ruleset,
    });
    try {
      // Advance 6 setup actions so 2 cards + 2 explorers are on the board
      for (let i = 0; i < 6; i += 1) {
        const act = session.legalActions(16)[0]!;
        expect(session.applyAction(act).ok).toBe(true);
      }

      const s = session.getState();
      const radius = getEffectivePlaymatRadius(s.ruleset);
      const rimMode = getEffectivePlaymatRimMode(s.ruleset);
      const explorer = s.players[0]!.explorer!;
      const boardKeys = Object.keys(s.board) as (keyof typeof s.board)[];
      const firstKey = boardKeys[0]!;
      const firstPlaced = s.board[firstKey]!;

      expect(session.stepExplorer(explorer)).toEqual(
        stepExplorer(s.board, s.cardsById, explorer, radius, rimMode),
      );
      expect(session.stepExplorer(explorer, s.board)).toEqual(
        stepExplorer(s.board, s.cardsById, explorer, radius, rimMode),
      );

      expect(session.getAllBoardTiles()).toEqual(getAllBoardTiles(s.board, s.cardsById));
      expect(session.getAllBoardTiles(s.board)).toEqual(getAllBoardTiles(s.board, s.cardsById));

      expect(session.getCardTiles(firstPlaced)).toEqual(getCardTiles(firstPlaced, s.cardsById));

      expect(session.getStealthShortcuts(explorer.pos)).toEqual(
        getStealthShortcuts(s.board, s.cardsById, explorer.pos, {
          allowRevisitCard: s.ruleset.stealthAllowRevisitCard,
        }),
      );
      expect(
        session.getStealthShortcuts(explorer.pos, {
          allowRevisitCard: false,
          boardOverride: s.board,
        }),
      ).toEqual(
        getStealthShortcuts(s.board, s.cardsById, explorer.pos, { allowRevisitCard: false }),
      );

      expect(session.getPathConnectedNeighbors(firstKey)).toEqual(
        getPathConnectedNeighbors(s.board, s.cardsById, firstKey, radius, rimMode),
      );
      expect(session.getPathConnectedNeighbors(firstKey, s.board)).toEqual(
        getPathConnectedNeighbors(s.board, s.cardsById, firstKey, radius, rimMode),
      );

      expect(session.isBoardConnectivityValid([firstKey])).toBe(
        isBoardConnectivityValid(
          s.board,
          s.cardsById,
          [firstKey],
          s.ruleset.connectivityMode,
          radius,
          rimMode,
        ),
      );
      expect(session.isBoardConnectivityValid([firstKey], 'single-component', s.board)).toBe(
        isBoardConnectivityValid(
          s.board,
          s.cardsById,
          [firstKey],
          'single-component',
          radius,
          rimMode,
        ),
      );
    } finally {
      session.dispose();
    }
  });

  test('enforces idempotent dispose() and rejects use-after-dispose', () => {
    const session = GameSessionClient.create({
      seed: 'session-dispose-guard',
      playerCount: 2,
    });
    expect(session.isDisposed).toBe(false);
    expect(session.actionCount()).toBe(0);

    session.dispose();
    expect(session.isDisposed).toBe(true);
    // Second dispose is a safe no-op
    session.dispose();
    expect(session.isDisposed).toBe(true);

    expect(() => session.getState()).toThrow(/disposed/i);
    expect(() => session.legalActions()).toThrow(/disposed/i);
    expect(() => session.applyAction({ type: 'step-move' })).toThrow(/disposed/i);
    expect(() => session.rewindTo(0)).toThrow(/disposed/i);
    expect(() => session.toReplayJson()).toThrow(/disposed/i);
  });

  test('benchmarks measurable JS<->WASM latency speedup over stateless calls on a real match', () => {
    const opts = {
      seed: 'session-speedup-bench',
      players: TWO_PLAYERS,
      targetPoints: 7,
      ruleset: CANONICAL_RULESET,
    };

    // Pre-record a real 40-action match so both paths execute identical ruleset actions
    const actions: GameAction[] = [];
    {
      const recorder = GameSessionClient.create(opts);
      try {
        for (let i = 0; i < 40 && !recorder.isGameOver(); i += 1) {
          const act = recorder.chooseAiAction('easy', `bench-${String(i)}`);
          actions.push(act);
          expect(recorder.applyAction(act).ok).toBe(true);
        }
      } finally {
        recorder.dispose();
      }
    }

    const rounds = 4;
    const t0Stateless = performance.now();
    for (let r = 0; r < rounds; r += 1) {
      let s = createGame(opts);
      for (const act of actions) {
        getLegalActions(s);
        const p = s.players[0]?.explorer;
        if (p) stepExplorer(s.board, s.cardsById, p);
        const res = applyAction(s, act);
        if (!res.ok) throw new Error(res.error.message);
        s = res.value;
      }
    }
    const statelessMs = performance.now() - t0Stateless;

    const t0Session = performance.now();
    for (let r = 0; r < rounds; r += 1) {
      const sess = GameSessionClient.create(opts);
      try {
        let s = sess.getState();
        for (const act of actions) {
          sess.legalActions();
          const p = s.players[0]?.explorer;
          if (p) sess.stepExplorer(p);
          const res = sess.applyAction(act);
          if (!res.ok) throw new Error(res.error.message);
          s = res.value;
        }
      } finally {
        sess.dispose();
      }
    }
    const sessionMs = performance.now() - t0Session;

    expect(sessionMs).toBeLessThan(statelessMs);
  });
});
