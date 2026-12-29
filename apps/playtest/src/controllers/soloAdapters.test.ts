import type { WireSoloAction } from '@lablife/contract';
import { SoloSessionClient, type SoloPresetId } from '@lablife/engine';
import { describe, expect, it, vi } from 'vitest';

vi.mock('@lablife/ui', () => import('@lablife/contract'));

import {
  buildSoloBoardEntities,
  buildSoloHudSummary,
  computeSoloPlacementCoords,
  computeSoloTargetableKeys,
  computeSoloTileHighlights,
  formatSoloOutcomeLabel,
  getPrimarySoloGoalId,
  isSoloPresetId,
  toSoloBoardViewState,
  toSoloHandPlayerView,
  toSoloHistoryViewState,
} from './soloAdapters';

describe('soloAdapters', () => {
  it('validates SoloPresetId values accurately', () => {
    expect(isSoloPresetId('shadow-hunt')).toBe(true);
    expect(isSoloPresetId('usurpers-wake')).toBe(true);
    expect(isSoloPresetId('the-other-you')).toBe(true);
    expect(isSoloPresetId('patron-tour')).toBe(true);
    expect(isSoloPresetId('invalid')).toBe(false);
    expect(isSoloPresetId(undefined)).toBe(false);
  });

  it('projects board, hand, history, entities, and HUD cleanly across all 4 crowned modes', () => {
    const presets: readonly SoloPresetId[] = [
      'shadow-hunt',
      'usurpers-wake',
      'the-other-you',
      'patron-tour',
    ];

    for (const presetId of presets) {
      const created = SoloSessionClient.create(presetId, `test-${presetId}`);
      expect(created.ok).toBe(true);
      if (!created.ok) continue;
      const client = created.value;
      try {
        const stRes = client.getState();
        expect(stRes.ok).toBe(true);
        if (!stRes.ok) continue;
        const st = stRes.value;

        const boardView = toSoloBoardViewState(st);
        expect(Object.keys(boardView.board).length).toBeGreaterThan(0);
        expect(Object.keys(boardView.cardsById).length).toBeGreaterThan(0);
        expect(boardView.players).toHaveLength(1);

        const handView = toSoloHandPlayerView(st);
        expect(handView.hand.length).toBeGreaterThan(0);
        expect(getPrimarySoloGoalId(st)).not.toBeNull();

        const historyView = toSoloHistoryViewState(st);
        expect(historyView.rulesetName.length).toBeGreaterThan(0);

        const entities = buildSoloBoardEntities(st);
        expect(entities.tokens.length + entities.beams.length).toBeGreaterThan(0);

        const hud = buildSoloHudSummary(st);
        expect(hud.chips.length).toBeGreaterThanOrEqual(3);
        expect(hud.openCards.length).toBeGreaterThan(0);

        const legalRes = client.legalActions();
        expect(legalRes.ok).toBe(true);
        if (!legalRes.ok) continue;
        const placements = computeSoloPlacementCoords(
          legalRes.value,
          handView.hand[0] ?? null,
          null,
        );
        expect(Array.isArray(placements.coords)).toBe(true);
        const targets = computeSoloTargetableKeys(legalRes.value, null, handView.hand[0] ?? null);
        expect(targets instanceof Set).toBe(true);
        const highlights = computeSoloTileHighlights(st, legalRes.value, () => {});
        expect(Array.isArray(highlights)).toBe(true);

        expect(formatSoloOutcomeLabel(st)).toBe('Game Over');
      } finally {
        client.dispose();
      }
    }
  });

  it('computes placements, targets, and highlights for brawn, logic, deviance, creativity, stealth, and branches', () => {
    const syntheticLegal: readonly WireSoloAction[] = [
      { type: 'play-card', cardId: 1, coord: { q: 1, r: 0 }, rotation: 0 },
      { type: 'play-card', cardId: 1, coord: { q: 1, r: 0 }, rotation: 2 },
      { type: 'power-brawn', from: { q: 0, r: 0 }, to: { q: 2, r: 0 }, rotation: 1 },
      { type: 'power-logic', coord: { q: 0, r: 1 }, rotation: 3 },
      { type: 'power-know-how', coord: { q: -1, r: 0 } },
      { type: 'power-creativity', handCardId: 4, target: { q: 0, r: -1 }, rotation: 0 },
      {
        type: 'power-deviance',
        coordA: { q: 0, r: 0 },
        coordB: { q: 1, r: -1 },
        rotationA: 0,
        rotationB: 1,
      },
    ];

    const pInfo = computeSoloPlacementCoords(syntheticLegal, 1, { q: 0, r: 0 });
    expect(pInfo.coords).toHaveLength(2);
    expect(pInfo.validRotationsFor({ q: 1, r: 0 })).toEqual([0, 2]);

    const tAll = computeSoloTargetableKeys(syntheticLegal, null, 4);
    expect(tAll.has('0,0')).toBe(true);
    expect(tAll.has('1,-1')).toBe(true);
    expect(tAll.has('0,-1')).toBe(true);
    expect(tAll.has('-1,0')).toBe(true);

    const tPaired = computeSoloTargetableKeys(syntheticLegal, '0,0', 4);
    expect(tPaired.has('1,-1')).toBe(true);

    const tPairedB = computeSoloTargetableKeys(syntheticLegal, '1,-1', 4);
    expect(tPairedB.has('0,0')).toBe(true);

    const created = SoloSessionClient.create('shadow-hunt', 'hl-test');
    expect(created.ok).toBe(true);
    if (!created.ok) return;
    const client = created.value;
    try {
      const stRes = client.getState();
      if (!stRes.ok) return;
      const moveState = {
        ...stRes.value,
        phase: {
          kind: 'move' as const,
          actor: { kind: 'primary' as const },
          stepsRemaining: 5,
          moveKind: { kind: 'normal' as const },
          after: { kind: 'end-turn' as const },
          startCoord: { q: 0, r: 0 },
          hitHazardThisMove: false,
          enteredOtherHexThisMove: false,
        },
      };
      const picked: WireSoloAction[] = [];
      const single = computeSoloTileHighlights(moveState, [{ type: 'step-move' }], (a) =>
        picked.push(a),
      );
      expect(single).toHaveLength(1);
      single[0]?.onSelect();
      expect(picked[0]).toEqual({ type: 'step-move' });

      const forked = computeSoloTileHighlights(
        moveState,
        [
          { type: 'step-move', branch: 'ccw' },
          { type: 'step-move', branch: 'cw' },
        ],
        (a) => picked.push(a),
      );
      expect(forked.map((h) => h.label)).toEqual(['A', 'B']);
      forked[1]?.onSelect();
      expect(picked[1]).toEqual({ type: 'step-move', branch: 'cw' });

      const stealth = computeSoloTileHighlights(
        stRes.value,
        [
          {
            type: 'power-stealth',
            dest: { cardKey: '0,0', worldEdge: 0, portal: 'outer' },
            facing: 'out',
          },
          {
            type: 'power-stealth',
            dest: { cardKey: '0,0', worldEdge: 0, portal: 'outer' },
            facing: 'in',
          },
        ],
        (a) => picked.push(a),
      );
      expect(stealth).toHaveLength(1);
      stealth[0]?.onSelect();
      expect(picked[2]?.type).toBe('power-stealth');
    } finally {
      client.dispose();
    }
  });

  it('formats victory and defeat outcome labels cleanly', () => {
    const created = SoloSessionClient.create('shadow-hunt', 'outcome-label');
    expect(created.ok).toBe(true);
    if (!created.ok) return;
    const client = created.value;
    try {
      const stRes = client.getState();
      if (!stRes.ok) return;
      expect(formatSoloOutcomeLabel({ ...stRes.value, outcome: { kind: 'victory' } })).toBe(
        'Victory!',
      );
      expect(
        formatSoloOutcomeLabel({
          ...stRes.value,
          outcome: { kind: 'defeat', reason: 'out-of-torches' },
        }),
      ).toBe('Defeat — Out of torches');
    } finally {
      client.dispose();
    }
  });
});
