import { createRoot, flush } from 'solid-js';
import type { WireSoloAction } from '@lablife/contract';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@lablife/ui', () => import('@lablife/contract'));

import { buildSoloSearchParams, formatSoloHintLabel } from './soloPowerHelpers';
import { useSoloSession } from './useSoloSession';

describe('useSoloSession', () => {
  beforeEach(() => {
    vi.stubGlobal(
      'fetch',
      vi.fn(() => Promise.resolve(new Response(JSON.stringify({ models: [] }), { status: 200 }))),
    );
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('boots a solo game, plays legal turns, stages cards, undoes, restarts, exports replay, and requests hints', async () => {
    let disposeRoot: (() => void) | undefined;
    try {
      let api!: ReturnType<typeof useSoloSession>;
      createRoot((dispose) => {
        disposeRoot = dispose;
        api = useSoloSession({
          presetId: () => 'shadow-hunt',
          seed: () => 'solo-session-test',
        });
      });
      flush();

      expect(api.state()).not.toBeNull();
      expect(api.boardViewState()).not.toBeNull();
      expect(api.handView()).not.toBeNull();
      expect(api.historyView()).not.toBeNull();
      expect(api.soloEntities()).not.toBeNull();
      expect(api.hudSummary()?.title).toBe('Shadow Hunt');
      expect(api.getReplayJson().length).toBeGreaterThan(2);

      // Request hint with empty /api/models list -> clean ismcts32 fallback
      await api.handleRequestHint();
      flush();
      expect(api.hintEngine()).toBe('ismcts32');
      expect(api.hintLabel()?.startsWith('Hint:')).toBe(true);

      // Step through opening action(s) to cover play-card staging, undo, and restart
      const firstLegal = api.legalActions();
      expect(firstLegal.length).toBeGreaterThan(0);

      // If choose-turn-order is available, pick playFirst to exercise card staging & rotate
      const playFirst = firstLegal.find(
        (a): a is Extract<WireSoloAction, { type: 'choose-turn-order' }> =>
          a.type === 'choose-turn-order' && a.playFirst,
      );
      if (playFirst) {
        expect(api.dispatch(playFirst)).toBe(true);
        flush();
      }

      const playActs = api
        .legalActions()
        .filter((a): a is Extract<WireSoloAction, { type: 'play-card' }> => a.type === 'play-card');
      if (playActs.length > 0) {
        const chosen = playActs[0]!;
        api.handleSelectHandCard(chosen.cardId);
        flush();
        api.handleSelectSlot(chosen.coord);
        flush();
        expect(api.placementPreviews().length).toBe(1);
        const ov = api.stagedOverlay();
        expect(ov?.kind).toBe('card');
        if (ov?.kind === 'card') {
          if (ov.canRotate) {
            ov.onRotateRight?.();
            ov.onRotateLeft?.();
          }
          ov.onConfirm();
          flush();
        }
      } else {
        expect(api.dispatch(api.legalActions()[0]!)).toBe(true);
        flush();
      }

      // Exercise invalid action error path cleanly
      const badAction: WireSoloAction = { type: 'power-sanctuary' };
      expect(api.dispatch(badAction)).toBe(false);
      flush();
      expect(api.errorMsg()).not.toBeNull();

      // Exercise rotateDraft / hasRotatableDraft / confirmStagedDraft / philosophy slot setters
      api.setPhilosophySlot(1);
      expect(api.philosophySlots()).toEqual([]);
      expect(api.selectedPhilosophySlot()).toBe(0);
      expect(api.hasRotatableDraft()).toBe(false);
      api.rotateDraft(1);
      api.rotateDraft(-1);
      const epochBeforeRestart = api.sessionEpoch();
      api.confirmStagedDraft();
      api.handleUndo();
      api.handleSelectBoardCard('99,99');
      const playSlot = api
        .legalActions()
        .find((a): a is Extract<WireSoloAction, { type: 'play-card' }> => a.type === 'play-card');
      if (playSlot) {
        api.handleSelectHandCard(playSlot.cardId);
        flush();
        api.handleSelectSlot(playSlot.coord);
        flush();
        api.rotateDraft(1);
        api.rotateDraft(-1);
        api.clearDrafts();
        flush();
      }
      api.handleRestart();
      flush();
      expect(api.sessionEpoch()).toBe(epochBeforeRestart + 1);

      // Advance a few deterministic legal steps to cover move/tileHighlights/choose-power branches
      for (let i = 0; i < 8; i++) {
        const st = api.state();
        if (!st || st.phase.kind === 'game-over') break;
        const acts = api.legalActions();
        if (acts.length === 0) break;
        const step = acts.find((a) => a.type === 'step-move');
        const choosePow = acts.find((a) => a.type === 'choose-power');
        const decline = acts.find((a) => a.type === 'decline-power');
        const boardPow = acts.find(
          (a) =>
            a.type === 'power-logic' ||
            a.type === 'power-brawn' ||
            a.type === 'power-creativity' ||
            a.type === 'power-deviance' ||
            a.type === 'power-know-how',
        );
        if (boardPow && 'coord' in boardPow) {
          api.handleSelectBoardCard(`${boardPow.coord.q},${boardPow.coord.r}`);
          flush();
        }
        api.tileHighlights();
        api.targetableBoardKeys();
        api.selectedBoardKeys();
        api.dimmedBoardKeys();
        api.clearDrafts();
        api.dispatch(step ?? choosePow ?? decline ?? acts[0]!);
        flush();
      }

      // Live action and undo both clear any cached savedReplayId so subsequent feedback saves the updated replay
      const nextLegal = api.legalActions()[0];
      expect(nextLegal).toBeDefined();
      api.setSavedReplayId('srpl-0123456789abcdef');
      flush();
      expect(api.savedReplayId()).toBe('srpl-0123456789abcdef');
      expect(api.dispatch(nextLegal!)).toBe(true);
      flush();
      expect(api.savedReplayId()).toBeNull();

      // Undo rewinds cleanly and clears stale savedReplayId
      const beforeUndo = api.state()!.actionCount;
      expect(beforeUndo).toBeGreaterThan(0);
      api.setSavedReplayId('srpl-fedcba9876543210');
      flush();
      expect(api.savedReplayId()).toBe('srpl-fedcba9876543210');
      api.handleUndo();
      flush();
      expect(api.state()!.actionCount).toBe(beforeUndo - 1);
      expect(api.savedReplayId()).toBeNull();

      // Export replay creates an object URL download safely
      const createObjectUrl = vi.fn(() => 'blob:mock');
      const revokeObjectUrl = vi.fn();
      vi.stubGlobal('URL', { createObjectURL: createObjectUrl, revokeObjectURL: revokeObjectUrl });
      api.handleExportReplay();
      expect(createObjectUrl).toHaveBeenCalledTimes(1);

      // Restart resets actionCount to 0
      api.handleRestart();
      flush();
      expect(api.state()!.actionCount).toBe(0);
    } finally {
      disposeRoot?.();
    }
  });

  it('plays Twin Sightline and handles non-listed / failed /api/models hint fallback gracefully', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(() => Promise.reject(new Error('offline'))),
    );
    let disposeRoot: (() => void) | undefined;
    try {
      let api!: ReturnType<typeof useSoloSession>;
      createRoot((dispose) => {
        disposeRoot = dispose;
        api = useSoloSession({
          presetId: () => 'the-other-you',
          seed: () => 'twin-hint-test',
        });
      });
      flush();
      expect(api.hudSummary()?.title).toBe('Twin Sightline');
      await api.handleRequestHint();
      flush();
      expect(api.hintLabel()?.startsWith('Hint:')).toBe(true);
    } finally {
      disposeRoot?.();
    }
  });

  it('aborts stale async handleRequestHint after restart and supports reverse-order deviance helper', async () => {
    let resolveModels!: (res: Response) => void;
    const pendingModels = new Promise<Response>((resolve) => {
      resolveModels = resolve;
    });
    vi.stubGlobal(
      'fetch',
      vi.fn(() => pendingModels),
    );
    let disposeRoot: (() => void) | undefined;
    try {
      let api!: ReturnType<typeof useSoloSession>;
      createRoot((dispose) => {
        disposeRoot = dispose;
        api = useSoloSession({
          presetId: () => 'shadow-hunt',
          seed: () => 'stale-hint-race',
        });
      });
      flush();

      const hintPromise = api.handleRequestHint();
      flush();
      expect(api.hintLoading()).toBe(true);
      api.handleRestart();
      flush();
      expect(api.hintLoading()).toBe(false);
      resolveModels(new Response(JSON.stringify({ models: [] }), { status: 200 }));
      await hintPromise;
      flush();
      expect(api.hintLabel()).toBeNull();
    } finally {
      disposeRoot?.();
    }
  });

  it('skips /api/models fetch and uses ismcts32 directly for Wave 1 OOD presets', async () => {
    const fetchSpy = vi.fn(() => Promise.reject(new Error('should not fetch')));
    vi.stubGlobal('fetch', fetchSpy);
    let disposeRoot: (() => void) | undefined;
    try {
      let api!: ReturnType<typeof useSoloSession>;
      createRoot((dispose) => {
        disposeRoot = dispose;
        api = useSoloSession({
          presetId: () => 'shadow-hunt-clean',
          seed: () => 'wave1-skip-fetch',
        });
      });
      flush();
      await api.handleRequestHint();
      flush();
      expect(fetchSpy).not.toHaveBeenCalled();
      expect(api.hintEngine()).toBe('ismcts32');
      expect(api.hintLabel()?.startsWith('Hint:')).toBe(true);
    } finally {
      disposeRoot?.();
    }
  });

  it('formats actionable hint labels and search params cleanly across twin, swap, and move actions', () => {
    expect(buildSoloSearchParams('shadow-hunt-clean')).toEqual({
      mode: 'solo',
      solo: 'shadow-hunt-clean',
    });
    expect(buildSoloSearchParams('patron-tour-dual-lens', 's1')).toEqual({
      mode: 'solo',
      solo: 'patron-tour-dual-lens',
      seed: 's1',
    });
    expect(formatSoloHintLabel({ type: 'choose-lead', primary: true })).toBe(
      'Hint: lead with Twin A',
    );
    expect(formatSoloHintLabel({ type: 'choose-lead', primary: false })).toBe(
      'Hint: lead with Twin B',
    );
    expect(
      formatSoloHintLabel({ type: 'play-card', cardId: 9, coord: { q: 1, r: -1 }, rotation: 1 }),
    ).toBe('Hint: play card #9 at (1, -1) rot NE');
    expect(formatSoloHintLabel({ type: 'step-move', branch: 'cw' })).toBe('Hint: take CW branch');
    expect(formatSoloHintLabel({ type: 'choose-swap-goal', swap: true, cardId: 4 })).toBe(
      'Hint: swap goal to card #4',
    );
    expect(formatSoloHintLabel({ type: 'choose-swap-goal', swap: true })).toBe('Hint: swap goal');
    expect(formatSoloHintLabel({ type: 'choose-swap-goal', swap: false })).toBe('Hint: keep goal');
    expect(formatSoloHintLabel({ type: 'power-philosophy', handCardId: 3, slot: 1 })).toBe(
      'Hint: swap slot 2 with #3',
    );
    expect(
      formatSoloHintLabel({
        type: 'power-deviance',
        coordA: { q: 0, r: 0 },
        coordB: { q: 1, r: 0 },
        rotationA: 1,
        rotationB: 3,
      }),
    ).toBe('Hint: swap (0, 0) ↔ (1, 0) rot NE/S');
  });

  it('exercises listed solo model fetch fallback and plays through all 4 solo presets deterministically', async () => {
    const fetchMock = vi.fn((input: string | URL | Request) => {
      const url =
        typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      if (url === '/api/models') {
        return Promise.resolve(
          new Response(JSON.stringify({ models: [{ id: 'solo.alphazero.active' }] }), {
            status: 200,
          }),
        );
      }
      return Promise.resolve(new Response(new Uint8Array([0, 1, 2]), { status: 200 }));
    });
    vi.stubGlobal('fetch', fetchMock);

    await Promise.all(
      (['usurpers-wake', 'patron-tour', 'shadow-hunt', 'the-other-you'] as const).map(
        async (presetId) => {
          let disposeRoot: (() => void) | undefined;
          try {
            let api!: ReturnType<typeof useSoloSession>;
            createRoot((dispose) => {
              disposeRoot = dispose;
              api = useSoloSession({
                presetId: () => presetId,
                seed: () => `sweep-${presetId}`,
              });
            });
            flush();
            await api.handleRequestHint();
            flush();
            expect(api.state()).not.toBeNull();
            expect(api.hudSummary()).not.toBeNull();
            expect(api.soloEntities()).not.toBeNull();

            for (let step = 0; step < 30; step++) {
              const st = api.state();
              if (!st || st.phase.kind === 'game-over') break;
              const acts = api.legalActions();
              if (acts.length === 0) break;

              // Exercise interactive UI callbacks when matching phases occur
              if (st.phase.kind === 'choose-luck-discard') {
                const d = acts.find(
                  (a): a is Extract<WireSoloAction, { type: 'discard-luck-card' }> =>
                    a.type === 'discard-luck-card',
                );
                if (d) {
                  api.handleSelectHandCard(d.cardId);
                  flush();
                  continue;
                }
              }
              if (st.phase.kind === 'choose-swap-goal') {
                const sw = acts.find(
                  (a): a is Extract<WireSoloAction, { type: 'choose-swap-goal' }> =>
                    a.type === 'choose-swap-goal' && a.swap && a.cardId !== undefined,
                );
                if (sw && sw.cardId !== undefined) {
                  api.handleSelectHandCard(sw.cardId);
                  flush();
                  continue;
                }
              }
              if (st.phase.kind === 'resolve-power') {
                if (st.phase.power === 'philosophy') {
                  const p = acts.find(
                    (a): a is Extract<WireSoloAction, { type: 'power-philosophy' }> =>
                      a.type === 'power-philosophy',
                  );
                  if (p) {
                    api.handleSelectHandCard(p.handCardId);
                    flush();
                    continue;
                  }
                } else if (st.phase.power === 'know-how') {
                  const kh = acts.find(
                    (a): a is Extract<WireSoloAction, { type: 'power-know-how' }> =>
                      a.type === 'power-know-how',
                  );
                  if (kh) {
                    api.handleSelectBoardCard(`${kh.coord.q},${kh.coord.r}`);
                    flush();
                    continue;
                  }
                } else if (st.phase.power === 'logic') {
                  const lg = acts.find(
                    (a): a is Extract<WireSoloAction, { type: 'power-logic' }> =>
                      a.type === 'power-logic',
                  );
                  if (lg) {
                    api.handleSelectBoardCard(`${lg.coord.q},${lg.coord.r}`);
                    flush();
                    expect(api.placementPreviews().length).toBe(1);
                    api.dimmedBoardKeys();
                    api.selectedBoardKeys();
                    const ov = api.stagedOverlay();
                    if (ov?.kind === 'card') {
                      ov.onRotateRight?.();
                      ov.onRotateLeft?.();
                      ov.onConfirm();
                      flush();
                      continue;
                    }
                  }
                } else if (st.phase.power === 'brawn') {
                  const br = acts.find(
                    (a): a is Extract<WireSoloAction, { type: 'power-brawn' }> =>
                      a.type === 'power-brawn',
                  );
                  if (br) {
                    api.handleSelectBoardCard(`${br.from.q},${br.from.r}`);
                    flush();
                    api.handleSelectSlot(br.to);
                    flush();
                    expect(api.placementPreviews().length).toBe(1);
                    api.dimmedBoardKeys();
                    const ov = api.stagedOverlay();
                    if (ov?.kind === 'card') {
                      ov.onRotateRight?.();
                      ov.onRotateLeft?.();
                      ov.onConfirm();
                      flush();
                      continue;
                    }
                  }
                } else if (st.phase.power === 'creativity') {
                  expect(api.selectedHandCardId()).toBe(st.hand[0] ?? null);
                  const cr = acts.find(
                    (a): a is Extract<WireSoloAction, { type: 'power-creativity' }> =>
                      a.type === 'power-creativity',
                  );
                  if (cr) {
                    api.handleSelectHandCard(cr.handCardId);
                    flush();
                    api.handleSelectBoardCard(`${cr.target.q},${cr.target.r}`);
                    flush();
                    expect(api.placementPreviews().length).toBe(1);
                    api.dimmedBoardKeys();
                    const ov = api.stagedOverlay();
                    if (ov?.kind === 'card') {
                      ov.onRotateRight?.();
                      ov.onRotateLeft?.();
                      ov.onConfirm();
                      flush();
                      continue;
                    }
                  }
                } else if (st.phase.power === 'lust') {
                  expect(api.selectedHandCardId()).toBe(st.hand[0] ?? null);
                } else if (st.phase.power === 'stealth') {
                  const hls = api.tileHighlights();
                  if (hls[0]) {
                    hls[0].onSelect();
                    flush();
                    const ov = api.stagedOverlay();
                    if (ov?.kind === 'tile') {
                      if (ov.canFlip) ov.onFlip();
                      ov.onConfirm();
                      flush();
                      expect(api.errorMsg()).toBeNull();
                      continue;
                    }
                  }
                } else if (st.phase.power === 'deviance') {
                  const dv = acts.find(
                    (a): a is Extract<WireSoloAction, { type: 'power-deviance' }> =>
                      a.type === 'power-deviance',
                  );
                  if (dv) {
                    // Intentionally select in reverse order (coordB -> coordA) to verify canonicalization
                    api.handleSelectBoardCard(`${dv.coordB.q},${dv.coordB.r}`);
                    flush();
                    api.handleSelectBoardCard(`${dv.coordA.q},${dv.coordA.r}`);
                    flush();
                    expect(api.placementPreviews().length).toBe(2);
                    api.dimmedBoardKeys();
                    const ov = api.stagedOverlay();
                    if (ov?.kind === 'deviance') {
                      expect(ov.canRotateA).toBe(false);
                      expect(ov.canRotateB).toBe(false);
                      ov.onConfirm();
                      flush();
                      expect(api.errorMsg()).toBeNull();
                      continue;
                    }
                  }
                }
              }

              const stepAct = acts.find((a) => a.type === 'step-move');
              const powerAct = acts.find((a) => a.type === 'choose-power');
              const playAct = acts.find((a) => a.type === 'play-card');
              api.tileHighlights();
              api.dispatch(stepAct ?? powerAct ?? playAct ?? acts[0]!);
              flush();
            }
          } finally {
            disposeRoot?.();
          }
        },
      ),
    );
  });
});
