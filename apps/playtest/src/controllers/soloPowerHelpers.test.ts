import type { WireSoloAction, WireSoloState } from '@lablife/contract';
import { coordKey, SoloSessionClient, type EdgeIdx } from '@lablife/engine';
import { describe, expect, it, vi } from 'vitest';
import {
  buildCanonicalSoloDevianceAction,
  collectUniqueStealthDests,
  computeSoloDeviancePairs,
  findSoloDevianceMatch,
  formatSoloCharmHunterDirLabel,
  formatSoloCommandRivalPlaceLabel,
  formatSoloHintLabel,
  formatSoloPhilosophySlotLabel,
  formatSoloTargetActorName,
  getLegalStealthFacings,
  getSoloPhilosophySlots,
  resolveSoloActorExplorer,
  rollFreshSoloSeed,
} from './soloPowerHelpers';
import {
  computeSoloBoardCardRots,
  computeSoloPlacementPreviews,
  resolveSoloStagedOverlay,
} from './soloStaging';

const makeState = (
  preset: 'shadow-hunt' | 'usurpers-wake' | 'patron-tour' | 'the-other-you',
  seed: string,
): WireSoloState => {
  const res = SoloSessionClient.create(preset, seed);
  if (!res.ok) throw new Error(res.error.message);
  try {
    const st = res.value.getState();
    if (!st.ok) throw new Error(st.error.message);
    return st.value;
  } finally {
    res.value.dispose();
  }
};

describe('soloPowerHelpers & soloStaging', () => {
  it('resolves all solo actor explorers and formats mode-aware labels cleanly', () => {
    const sh = makeState('shadow-hunt', 'hlp-sh');
    const uw = makeState('usurpers-wake', 'hlp-uw');
    const pt = makeState('patron-tour', 'hlp-pt');
    const tw = makeState('the-other-you', 'hlp-tw');

    expect(rollFreshSoloSeed()).toMatch(/^solo-\d{6}$/);
    expect(resolveSoloActorExplorer(sh, { kind: 'primary' })).toEqual(sh.explorer);
    expect(resolveSoloActorExplorer(tw, { kind: 'partner' })).not.toBeNull();
    expect(resolveSoloActorExplorer(sh, { kind: 'partner' })).toBeNull();
    expect(resolveSoloActorExplorer(sh, { kind: 'hunter', index: 0 })).not.toBeNull();
    expect(resolveSoloActorExplorer(sh, { kind: 'hunter', index: 99 })).toBeNull();
    expect(resolveSoloActorExplorer(tw, { kind: 'hunter', index: 0 })).toBeNull();
    expect(resolveSoloActorExplorer(uw, { kind: 'rival' })).not.toBeNull();
    expect(resolveSoloActorExplorer(sh, { kind: 'rival' })).toBeNull();
    expect(resolveSoloActorExplorer(pt, { kind: 'patron' })).not.toBeNull();
    expect(resolveSoloActorExplorer(sh, { kind: 'patron' })).toBeNull();

    expect(formatSoloTargetActorName(tw, { kind: 'primary' })).toBe('Twin A');
    expect(formatSoloTargetActorName(sh, { kind: 'primary' })).toBe('You');
    expect(formatSoloTargetActorName(tw, { kind: 'partner' })).toBe('Twin B');
    expect(formatSoloTargetActorName(sh, { kind: 'hunter', index: 1 })).toBe('Hunter 2');
    expect(formatSoloTargetActorName(uw, { kind: 'rival' })).toBe('Auditor');
    expect(formatSoloTargetActorName(pt, { kind: 'patron' })).toBe('Patron');

    expect(formatSoloCharmHunterDirLabel(sh, 0, 2)).toBe('Turn Hunter 1 → SE');
    expect(formatSoloCharmHunterDirLabel(uw, 0, 3)).toBe('Turn Auditor → S');
    expect(formatSoloCharmHunterDirLabel(pt, 0, 4)).toBe('Turn Patron → SW');

    expect(formatSoloCommandRivalPlaceLabel(2, false)).toBe('Auditor → Slot 3');
    expect(formatSoloCommandRivalPlaceLabel(2, true)).toBe('Auditor → Slot 3 (swap)');

    expect(formatSoloPhilosophySlotLabel(sh, 1)).toBe('Goal 2');
    expect(formatSoloPhilosophySlotLabel(uw, 0)).toBe('Market 1');
    expect(formatSoloPhilosophySlotLabel(pt, 2)).toBe('Commission 3');
    if (tw.mode.archetype === 'the-other-you') {
      expect(formatSoloPhilosophySlotLabel({ ...tw, mode: { ...tw.mode, leadIsA: true } }, 0)).toBe(
        'Twin A Goal',
      );
      expect(
        formatSoloPhilosophySlotLabel({ ...tw, mode: { ...tw.mode, leadIsA: false } }, 0),
      ).toBe('Twin B Goal');
    }
  });

  it('canonicalizes deviance pairs, stealth facings, and philosophy slots', () => {
    const devAct: WireSoloAction = {
      type: 'power-deviance',
      coordA: { q: 0, r: 0 },
      coordB: { q: 1, r: -1 },
      rotationA: 1,
      rotationB: 3,
    };
    const devAct2: WireSoloAction = {
      type: 'power-deviance',
      coordA: { q: 0, r: 0 },
      coordB: { q: 1, r: -1 },
      rotationA: 2,
      rotationB: 3,
    };
    const legal: readonly WireSoloAction[] = [
      devAct,
      devAct2,
      { type: 'power-philosophy', handCardId: 1, slot: 2 },
      { type: 'power-philosophy', handCardId: 2, slot: 0 },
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
      {
        type: 'power-stealth',
        dest: { cardKey: '1,0', worldEdge: 2, portal: 'ccw' },
        facing: 'in',
      },
    ];

    expect(findSoloDevianceMatch(legal, '1,-1', '0,0')).toEqual(devAct);
    expect(findSoloDevianceMatch(legal, '2,2', '0,0')).toBeUndefined();
    expect(computeSoloDeviancePairs(legal, null, '0,0')).toEqual([]);
    expect(computeSoloDeviancePairs(legal, '0,0', '1,-1')).toEqual([
      { rotA: 1, rotB: 3 },
      { rotA: 2, rotB: 3 },
    ]);
    expect(computeSoloDeviancePairs(legal, '1,-1', '0,0')).toEqual([
      { rotA: 3, rotB: 1 },
      { rotA: 3, rotB: 2 },
    ]);
    expect(buildCanonicalSoloDevianceAction(legal, '0,0', '1,-1', 2, 3)).toEqual(devAct2);
    expect(buildCanonicalSoloDevianceAction(legal, '1,-1', '0,0', 3, 1)).toEqual(devAct);
    expect(buildCanonicalSoloDevianceAction(legal, '1,-1', '0,0', 5, 5)).toEqual(devAct);
    expect(buildCanonicalSoloDevianceAction(legal, '3,3', '4,4', 0, 0)).toBeNull();

    const dests = collectUniqueStealthDests(legal, () => coordKey({ q: 0, r: 0 }));
    expect(dests).toHaveLength(2);
    expect(dests[0]?.facings).toEqual(['out', 'in']);
    expect(
      getLegalStealthFacings(legal, { cardKey: '0,0', worldEdge: 0, portal: 'outer' }),
    ).toEqual(['out', 'in']);
    expect(getSoloPhilosophySlots(legal)).toEqual([0, 2]);
  });

  it('computes board rotations, placement previews, and staged overlays across all power modes', () => {
    const sh = makeState('shadow-hunt', 'stg-sh');
    const keys = Object.keys(sh.board);
    const k1 = coordKey(sh.board[keys[0]].coord);
    const k2 = coordKey(sh.board[keys[1]].coord);
    const c1 = sh.board[k1];
    const c2 = sh.board[k2];

    const logicPhase: WireSoloState = {
      ...sh,
      phase: {
        kind: 'resolve-power',
        power: 'logic',
        sourceCardId: 0,
        isGreedBonus: false,
        greedDepth: 0,
      },
    };
    const brawnPhase: WireSoloState = {
      ...sh,
      phase: {
        kind: 'resolve-power',
        power: 'brawn',
        sourceCardId: 0,
        isGreedBonus: false,
        greedDepth: 0,
      },
    };
    const creatPhase: WireSoloState = {
      ...sh,
      phase: {
        kind: 'resolve-power',
        power: 'creativity',
        sourceCardId: 0,
        isGreedBonus: false,
        greedDepth: 0,
      },
    };
    const devPhase: WireSoloState = {
      ...sh,
      phase: {
        kind: 'resolve-power',
        power: 'deviance',
        sourceCardId: 0,
        isGreedBonus: false,
        greedDepth: 0,
      },
    };
    const stealthPhase: WireSoloState = {
      ...sh,
      phase: {
        kind: 'resolve-power',
        power: 'stealth',
        sourceCardId: 0,
        isGreedBonus: false,
        greedDepth: 0,
      },
    };
    const playPhase: WireSoloState = {
      ...sh,
      phase: { kind: 'play-card', isGreedBonus: false, greedDepth: 0 },
    };

    const legal: readonly WireSoloAction[] = [
      { type: 'power-logic', coord: c1.coord, rotation: 0 },
      { type: 'power-logic', coord: c1.coord, rotation: 2 },
      { type: 'power-creativity', handCardId: 7, target: c1.coord, rotation: 1 },
      { type: 'power-creativity', handCardId: 7, target: c1.coord, rotation: 3 },
      {
        type: 'power-deviance',
        coordA: c1.coord,
        coordB: c2.coord,
        rotationA: 0,
        rotationB: 1,
      },
      {
        type: 'power-deviance',
        coordA: c1.coord,
        coordB: c2.coord,
        rotationA: 2,
        rotationB: 3,
      },
      {
        type: 'power-stealth',
        dest: { cardKey: k1, worldEdge: 0, portal: 'outer' },
        facing: 'out',
      },
      {
        type: 'power-stealth',
        dest: { cardKey: k1, worldEdge: 0, portal: 'outer' },
        facing: 'in',
      },
    ];

    expect(computeSoloBoardCardRots(null, legal, k1, 7)).toEqual([]);
    expect(computeSoloBoardCardRots(logicPhase, legal, k1, null)).toEqual([0, 2]);
    expect(computeSoloBoardCardRots(creatPhase, legal, k1, null)).toEqual([]);
    expect(computeSoloBoardCardRots(creatPhase, legal, k1, 7)).toEqual([1, 3]);
    expect(computeSoloBoardCardRots(brawnPhase, legal, k1, 7)).toEqual([]);

    expect(
      computeSoloPlacementPreviews({
        state: null,
        selectedSlot: null,
        selectedHandCardId: null,
        selectedBoardKey1: null,
        selectedBoardKey2: null,
        selectedRotation: 0,
        rotation2: 0,
        deviancePairs: [],
      }),
    ).toEqual([]);
    expect(
      computeSoloPlacementPreviews({
        state: playPhase,
        selectedSlot: c1.coord,
        selectedHandCardId: 7,
        selectedBoardKey1: null,
        selectedBoardKey2: null,
        selectedRotation: 1,
        rotation2: 0,
        deviancePairs: [],
      }),
    ).toHaveLength(1);
    expect(
      computeSoloPlacementPreviews({
        state: brawnPhase,
        selectedSlot: c2.coord,
        selectedHandCardId: null,
        selectedBoardKey1: k1,
        selectedBoardKey2: null,
        selectedRotation: 2,
        rotation2: 0,
        deviancePairs: [],
      }),
    ).toHaveLength(1);
    expect(
      computeSoloPlacementPreviews({
        state: logicPhase,
        selectedSlot: null,
        selectedHandCardId: null,
        selectedBoardKey1: k1,
        selectedBoardKey2: null,
        selectedRotation: 2,
        rotation2: 0,
        deviancePairs: [],
      }),
    ).toHaveLength(1);
    expect(
      computeSoloPlacementPreviews({
        state: creatPhase,
        selectedSlot: null,
        selectedHandCardId: 7,
        selectedBoardKey1: k1,
        selectedBoardKey2: null,
        selectedRotation: 1,
        rotation2: 0,
        deviancePairs: [],
      }),
    ).toHaveLength(1);
    expect(
      computeSoloPlacementPreviews({
        state: devPhase,
        selectedSlot: null,
        selectedHandCardId: null,
        selectedBoardKey1: k1,
        selectedBoardKey2: k2,
        selectedRotation: 0,
        rotation2: 1,
        deviancePairs: [{ rotA: 0, rotB: 1 }],
      }),
    ).toHaveLength(2);

    const dispatched: WireSoloAction[] = [];
    const setRot = vi.fn<(r: EdgeIdx) => void>();
    const setRot2 = vi.fn<(r: EdgeIdx) => void>();
    const onFlipStealth = vi.fn();
    const baseArgs = {
      legalActions: legal,
      selectedSlot: c2.coord,
      selectedHandCardId: 7,
      selectedBoardKey1: k1,
      selectedBoardKey2: k2,
      selectedRotation: 0 as EdgeIdx,
      rotation2: 1 as EdgeIdx,
      stealthDraft: {
        pos: { cardKey: k1, worldEdge: 0 as EdgeIdx, portal: 'outer' as const },
        facing: 'out' as const,
      },
      validSlotRotations: () => [0, 3] as readonly EdgeIdx[],
      stagedBoardCardRots: [0, 2] as readonly EdgeIdx[],
      deviancePairs: [
        { rotA: 0 as EdgeIdx, rotB: 1 as EdgeIdx },
        { rotA: 2 as EdgeIdx, rotB: 3 as EdgeIdx },
      ],
      setSelectedRotation: setRot,
      setRotation2: setRot2,
      onSelectStealthDest: onFlipStealth,
      onDispatch: (a: WireSoloAction) => {
        dispatched.push(a);
        return true;
      },
      onCancel: () => {},
    };

    expect(resolveSoloStagedOverlay({ ...baseArgs, state: null })).toBeNull();
    expect(
      resolveSoloStagedOverlay({
        ...baseArgs,
        state: { ...sh, phase: { kind: 'choose-lead' } },
      }),
    ).toBeNull();
    expect(
      resolveSoloStagedOverlay({ ...baseArgs, state: stealthPhase, stealthDraft: null }),
    ).toBeNull();

    const playOv = resolveSoloStagedOverlay({ ...baseArgs, state: playPhase });
    if (playOv?.kind === 'card') {
      playOv.onRotateLeft?.();
      playOv.onRotateRight?.();
      playOv.onConfirm();
    }

    const stealthOv = resolveSoloStagedOverlay({ ...baseArgs, state: stealthPhase });
    if (stealthOv?.kind === 'tile') {
      expect(stealthOv.canFlip).toBe(true);
      stealthOv.onFlip();
      stealthOv.onConfirm();
    }
    expect(onFlipStealth).toHaveBeenCalledTimes(1);

    const brawnOv = resolveSoloStagedOverlay({ ...baseArgs, state: brawnPhase });
    if (brawnOv?.kind === 'card') {
      brawnOv.onRotateLeft?.();
      brawnOv.onRotateRight?.();
      brawnOv.onConfirm();
    }

    const logicOv = resolveSoloStagedOverlay({ ...baseArgs, state: logicPhase });
    if (logicOv?.kind === 'card') {
      logicOv.onRotateLeft?.();
      logicOv.onRotateRight?.();
      logicOv.onConfirm();
    }

    const creatOv = resolveSoloStagedOverlay({ ...baseArgs, state: creatPhase });
    if (creatOv?.kind === 'card') {
      creatOv.onRotateLeft?.();
      creatOv.onRotateRight?.();
      creatOv.onConfirm();
    }

    const devOv = resolveSoloStagedOverlay({ ...baseArgs, state: devPhase });
    if (devOv?.kind === 'deviance') {
      expect(devOv.canRotateA).toBe(true);
      expect(devOv.canRotateB).toBe(true);
      devOv.onRotateA();
      devOv.onRotateB();
      devOv.onConfirm();
    }

    expect(dispatched.map((a) => a.type)).toEqual([
      'play-card',
      'power-stealth',
      'power-brawn',
      'power-logic',
      'power-creativity',
      'power-deviance',
    ]);
  });

  it('formats all remaining solo hint action variants cleanly', () => {
    expect(formatSoloHintLabel({ type: 'choose-turn-order', playFirst: true })).toBe(
      'Hint: play a card first',
    );
    expect(formatSoloHintLabel({ type: 'choose-turn-order', playFirst: false })).toBe(
      'Hint: move first',
    );
    expect(formatSoloHintLabel({ type: 'pass-sealed-placement' })).toBe(
      'Hint: pass (board sealed)',
    );
    expect(formatSoloHintLabel({ type: 'choose-power', power: 'logic' })).toBe('Hint: use logic');
    expect(formatSoloHintLabel({ type: 'decline-power' })).toBe('Hint: skip power');
    expect(formatSoloHintLabel({ type: 'power-fizzle' })).toBe('Hint: continue (power fizzles)');
    expect(formatSoloHintLabel({ type: 'step-move' })).toBe('Hint: step forward');
    expect(formatSoloHintLabel({ type: 'step-move', branch: 'ccw' })).toBe('Hint: take CCW branch');
    expect(formatSoloHintLabel({ type: 'discard-luck-card', cardId: 5 })).toBe(
      'Hint: discard card #5',
    );
    expect(formatSoloHintLabel({ type: 'power-curiosity', facing: 'out' })).toBe('Hint: face out');
    expect(
      formatSoloHintLabel({ type: 'power-charm-pawn', target: { kind: 'partner' }, facing: 'in' }),
    ).toBe('Hint: charm partner (in)');
    expect(formatSoloHintLabel({ type: 'power-charm-hunter-dir', hunterIdx: 0, edge: 2 })).toBe(
      'Hint: turn #1 → SE',
    );
    expect(formatSoloHintLabel({ type: 'power-charm-rival-bounce' })).toBe('Hint: bounce Auditor');
    expect(formatSoloHintLabel({ type: 'power-gusto' })).toBe('Hint: move +5');
    expect(formatSoloHintLabel({ type: 'power-command-pawn', target: { kind: 'rival' } })).toBe(
      'Hint: command rival',
    );
    expect(formatSoloHintLabel({ type: 'power-command-sprint' })).toBe('Hint: sprint');
    expect(
      formatSoloHintLabel({ type: 'power-command-rival-place', slot: 0, swapOthers: true }),
    ).toBe('Hint: place Auditor slot 1 (swap)');
    expect(
      formatSoloHintLabel({ type: 'power-command-rival-place', slot: 1, swapOthers: false }),
    ).toBe('Hint: place Auditor slot 2');
    expect(
      formatSoloHintLabel({
        type: 'power-stealth',
        dest: { cardKey: '0,0', worldEdge: 1, portal: 'outer' },
        facing: 'out',
      }),
    ).toBe('Hint: stealth to (0,0 e1 outer out)');
    expect(
      formatSoloHintLabel({
        type: 'power-stealth',
        dest: { cardKey: '0,0', worldEdge: 1, portal: 'cw' },
        facing: 'out',
      }),
    ).toBe('Hint: stealth to (0,0 e1 cw out)');
    expect(formatSoloHintLabel({ type: 'power-logic', coord: { q: 1, r: 0 }, rotation: 3 })).toBe(
      'Hint: rotate (1, 0) → S',
    );
    expect(
      formatSoloHintLabel({
        type: 'power-brawn',
        from: { q: 0, r: 0 },
        to: { q: 2, r: 0 },
        rotation: 4,
      }),
    ).toBe('Hint: move (0, 0) → (2, 0) rot SW');
    expect(
      formatSoloHintLabel({
        type: 'power-creativity',
        handCardId: 8,
        target: { q: 0, r: -1 },
        rotation: 2,
      }),
    ).toBe('Hint: exchange #8 at (0, -1) rot SE');
    expect(formatSoloHintLabel({ type: 'power-know-how', coord: { q: -1, r: 1 } })).toBe(
      'Hint: remove (-1, 1)',
    );
    expect(formatSoloHintLabel({ type: 'power-sanctuary' })).toBe('Hint: shield 1 turn (Know-How)');
    expect(formatSoloHintLabel({ type: 'power-luck' })).toBe('Hint: draw Luck');
    expect(formatSoloHintLabel({ type: 'power-faith', power: 'wit' })).toBe('Hint: faith → wit');
    expect(formatSoloHintLabel({ type: 'power-wit', power: 'luck' })).toBe('Hint: wit → luck');
    expect(formatSoloHintLabel({ type: 'power-greed' })).toBe('Hint: greed (draw & play)');
    expect(formatSoloHintLabel({ type: 'power-lust', handCardId: 3, power: 'brawn' })).toBe(
      'Hint: lust → brawn (#3)',
    );
  });
});
