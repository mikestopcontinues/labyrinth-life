import type { WireSoloAction } from '@lablife/contract';
import { SoloSessionClient, type SoloPresetId } from '@lablife/engine';
import { describe, expect, it } from 'vitest';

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
import {
  buildCanonicalSoloDevianceAction,
  formatSoloCharmHunterDirLabel,
  formatSoloCommandRivalPlaceLabel,
  formatSoloPhilosophySlotLabel,
  getSoloPhilosophySlots,
} from './soloPowerHelpers';

const makeMovePhase = (
  actor:
    | { readonly kind: 'hunter'; readonly index: number }
    | { readonly kind: 'rival' }
    | { readonly kind: 'patron' },
) => ({
  kind: 'move' as const,
  actor,
  stepsRemaining: 2,
  moveKind: { kind: 'normal' as const },
  after: { kind: 'end-turn' as const },
  startCoord: { q: 0, r: 0 },
  hitHazardThisMove: false,
  enteredOtherHexThisMove: false,
});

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
      const single = computeSoloTileHighlights(
        moveState,
        [{ type: 'step-move', branch: 'ccw' }],
        (a) => picked.push(a),
      );
      expect(single.length).toBeGreaterThanOrEqual(1);
      expect(single[0]?.onSelect).toBeDefined();
      single[0]?.onSelect();
      expect(picked[0]).toEqual({ type: 'step-move', branch: 'ccw' });
      const forked = computeSoloTileHighlights(
        moveState,
        [
          { type: 'step-move', branch: 'ccw' },
          { type: 'step-move', branch: 'cw' },
        ],
        (a) => picked.push(a),
      );
      expect(forked.length).toBeGreaterThanOrEqual(1);
      forked[0]?.onSelect();
      expect(picked[1]?.type).toBe('step-move');

      const stealthFacingsSeen: string[] = [];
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
        (_pos, facings) => stealthFacingsSeen.push(...facings),
      );
      expect(stealth).toHaveLength(1);
      stealth[0]?.onSelect();
      expect(stealthFacingsSeen).toEqual(['out', 'in']);
    } finally {
      client.dispose();
    }
  });

  it('wraps solo titles, shows Twin /4 per twin, Patron tastePersona, Command hunter actor, and canonical Deviance helpers', () => {
    const shRes = SoloSessionClient.create('shadow-hunt', 'cmd-actor-test');
    const twRes = SoloSessionClient.create('the-other-you', 'twin-hud-test');
    const ptRes = SoloSessionClient.create('patron-tour', 'patron-taste-test');
    expect(shRes.ok && twRes.ok && ptRes.ok).toBe(true);
    if (!shRes.ok || !twRes.ok || !ptRes.ok) return;
    try {
      const shSt = shRes.value.getState();
      const twSt = twRes.value.getState();
      const ptSt = ptRes.value.getState();
      if (!shSt.ok || !twSt.ok || !ptSt.ok) return;

      // Canonical role names from data/roles/base.json (never raw power1/power2 fallback)
      const boardView = toSoloBoardViewState(shSt.value);
      const allCards = Object.values(boardView.cardsById);
      expect(allCards).toHaveLength(120);
      for (const c of allCards) {
        expect(c.roleName).not.toBe(`${c.powers[0]}/${c.powers[1]}`);
        expect(c.roleName.length).toBeGreaterThan(2);
      }

      // Shadow Hunt exposes full-row sightline and end-of-turn danger coordinates
      const shEntities = buildSoloBoardEntities(shSt.value);
      expect(shEntities.dangerCoords.length).toBeGreaterThanOrEqual(2);
      expect(shEntities.beams[0]?.coords.length).toBe(2);
      expect(shEntities.tokens[0]?.kind).toBe('hunter');
      if (shEntities.tokens[0]?.kind === 'hunter') {
        expect(shEntities.tokens[0].isCommandMoving).toBe(false);
      }

      // Twin Sightline banked denominator shows A x/4 · B y/4 and active partner ring
      if (twSt.value.mode.archetype === 'the-other-you') {
        const twHud = buildSoloHudSummary({
          ...twSt.value,
          mode: { ...twSt.value.mode, bankedA: [1, 2], bankedB: [3] },
        });
        const bankedChip = twHud.chips.find((c) => c.label === 'Banked');
        expect(bankedChip?.value).toBe('3/8');
        expect(bankedChip?.detail).toBe('A 2/4 · B 1/4');
        const twEntities = buildSoloBoardEntities({
          ...twSt.value,
          mode: { ...twSt.value.mode, leadIsA: false },
        });
        const partner = twEntities.tokens.find((t) => t.kind === 'partner');
        expect(partner?.kind === 'partner' && partner.active).toBe(true);
      }

      // Patron tastePersona surfaced in openCards
      if (ptSt.value.mode.archetype === 'patron-tour') {
        const firstCardId = Number(Object.keys(ptSt.value.cardsById)[0]);
        const ptHud = buildSoloHudSummary({
          ...ptSt.value,
          mode: { ...ptSt.value.mode, tastePersona: firstCardId },
        });
        expect(
          ptHud.openCards.some((oc) => oc.tag === 'Patron Taste' && oc.id === firstCardId),
        ).toBe(true);
        expect(formatSoloCharmHunterDirLabel(ptSt.value, 0, 0)).toBe('Turn Patron → N');
      }

      // Command move highlights Hunter actor instead of player explorer
      if (shSt.value.mode.archetype === 'shadow-hunt' && shSt.value.mode.hunters[0]) {
        const cmdMove = {
          ...shSt.value,
          phase: {
            kind: 'move' as const,
            actor: { kind: 'hunter' as const, index: 0 },
            stepsRemaining: 3,
            moveKind: { kind: 'command' as const, ignoreHazards: false },
            after: { kind: 'end-turn' as const },
            startCoord: { q: 0, r: 0 },
            hitHazardThisMove: false,
            enteredOtherHexThisMove: false,
          },
        };
        const hl = computeSoloTileHighlights(cmdMove, [{ type: 'step-move' }], () => {});
        expect(hl.length).toBeGreaterThanOrEqual(1);
        expect(formatSoloCharmHunterDirLabel(shSt.value, 0, 1)).toBe('Turn Hunter 1 → NE');
      }

      // Canonical reverse-order Deviance + Philosophy slot + Command rival place labels
      const devLegal: readonly WireSoloAction[] = [
        {
          type: 'power-deviance',
          coordA: { q: 0, r: 0 },
          coordB: { q: 1, r: -1 },
          rotationA: 2,
          rotationB: 4,
        },
        { type: 'power-philosophy', handCardId: 10, slot: 2 },
        { type: 'power-philosophy', handCardId: 10, slot: 0 },
      ];
      expect(buildCanonicalSoloDevianceAction(devLegal, '1,-1', '0,0', 4, 2)).toEqual(devLegal[0]);
      expect(getSoloPhilosophySlots(devLegal)).toEqual([0, 2]);
      expect(formatSoloPhilosophySlotLabel(shSt.value, 1)).toBe('Goal 2');
      expect(formatSoloCommandRivalPlaceLabel(1, false)).toBe('Auditor → Slot 2');
      expect(formatSoloCommandRivalPlaceLabel(1, true)).toBe('Auditor → Slot 2 (swap)');
    } finally {
      shRes.value.dispose();
      twRes.value.dispose();
      ptRes.value.dispose();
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
      const stealthFallbackPicked: WireSoloAction[] = [];
      const stealthFallback = computeSoloTileHighlights(
        stRes.value,
        [
          {
            type: 'power-stealth',
            dest: { cardKey: '0,0', worldEdge: 0, portal: 'outer' },
            facing: 'in',
          },
        ],
        (a) => stealthFallbackPicked.push(a),
      );
      stealthFallback[0]?.onSelect();
      expect(stealthFallbackPicked[0]?.type).toBe('power-stealth');
    } finally {
      client.dispose();
    }
  });

  it('uses dynamic rivalTarget and goalQuotaEach for Wave 1 presets', () => {
    const uwRes = SoloSessionClient.create('usurpers-wake-clean', 'wave1-uw-hud');
    const twRes = SoloSessionClient.create('the-other-you-cross-twin', 'wave1-tw-hud');
    expect(uwRes.ok).toBe(true);
    expect(twRes.ok).toBe(true);
    if (!uwRes.ok || !twRes.ok) throw new Error('Failed to create Wave 1 solo sessions');
    try {
      const uwSt = uwRes.value.getState();
      const twSt = twRes.value.getState();
      expect(uwSt.ok).toBe(true);
      expect(twSt.ok).toBe(true);
      if (!uwSt.ok || !twSt.ok) throw new Error('Failed to read Wave 1 solo states');

      const uwHud = buildSoloHudSummary(uwSt.value);
      expect(uwHud.chips.find((c) => c.label === 'Rival')?.value).toBe('0/4');
      expect(
        formatSoloOutcomeLabel({
          ...uwSt.value,
          outcome: { kind: 'defeat', reason: 'rival-beat-target' },
        }),
      ).toBe('Defeat — Auditor claimed 4 cards');

      expect(twSt.value.mode.archetype).toBe('the-other-you');
      if (twSt.value.mode.archetype !== 'the-other-you') {
        throw new Error('Expected the-other-you archetype');
      }
      expect(twSt.value.mode.goalQuotaEach).toBe(5);
      const twHud = buildSoloHudSummary({
        ...twSt.value,
        mode: { ...twSt.value.mode, bankedA: [1, 2], bankedB: [3] },
      });
      const bankedChip = twHud.chips.find((c) => c.label === 'Banked');
      expect(bankedChip?.value).toBe('3/10');
      expect(bankedChip?.detail).toBe('A 2/5 · B 1/5');

      // Exercise hunter, rival, patron, and partner active movers + goal IDs across archetypes
      const shRes = SoloSessionClient.create('shadow-hunt-clean', 'mover-sh');
      const ptRes = SoloSessionClient.create('patron-tour-dual-lens', 'mover-pt');
      if (!shRes.ok || !ptRes.ok) throw new Error('Failed to create mover test sessions');
      try {
        const shSt = shRes.value.getState();
        const ptSt = ptRes.value.getState();
        if (!shSt.ok || !ptSt.ok) throw new Error('Failed to read mover test states');
        if (shSt.value.mode.archetype === 'shadow-hunt') {
          expect(
            toSoloBoardViewState({
              ...shSt.value,
              phase: makeMovePhase({ kind: 'hunter', index: 0 }),
            }).activeMover?.entityId,
          ).toBe('hunter-0');
        }
        if (uwSt.value.mode.archetype === 'usurpers-wake') {
          expect(
            toSoloBoardViewState({
              ...uwSt.value,
              phase: makeMovePhase({ kind: 'rival' }),
            }).activeMover?.entityId,
          ).toBe('rival-0');
        }
        if (ptSt.value.mode.archetype === 'patron-tour') {
          expect(
            toSoloBoardViewState({
              ...ptSt.value,
              phase: makeMovePhase({ kind: 'patron' }),
            }).activeMover?.entityId,
          ).toBe('patron-0');
        }
        expect(
          toSoloBoardViewState({
            ...twSt.value,
            mode: { ...twSt.value.mode, leadIsA: false },
          }).activeMover?.entityId,
        ).toBe('partner-0');
        expect(getPrimarySoloGoalId(shSt.value)).toBeDefined();
        expect(getPrimarySoloGoalId(uwSt.value)).toBeDefined();
        expect(getPrimarySoloGoalId(ptSt.value)).toBeDefined();
        expect(
          getPrimarySoloGoalId({ ...twSt.value, mode: { ...twSt.value.mode, leadIsA: false } }),
        ).toBeDefined();
        expect(formatSoloOutcomeLabel({ ...twSt.value, outcome: { kind: 'victory' } })).toBe(
          'Victory!',
        );
        expect(
          formatSoloOutcomeLabel({
            ...shSt.value,
            outcome: { kind: 'defeat', reason: 'hunter-capture' },
          }),
        ).toContain('Defeat');
      } finally {
        shRes.value.dispose();
        ptRes.value.dispose();
      }
    } finally {
      uwRes.value.dispose();
      twRes.value.dispose();
    }
  });
});
