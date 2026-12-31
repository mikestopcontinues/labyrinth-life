import { STANDARD_CARD_LAYOUT } from '@lablife/contract';
import {
  CANONICAL_ONLINE_RULESET,
  createGame,
  hexToPixel,
  PLAYER_COLORS,
  SoloSessionClient,
  type GameState,
} from '@lablife/engine';
import { describe, expect, it, vi } from 'vitest';

vi.mock('@lablife/ui', () => import('@lablife/contract'));

import { toSoloBoardViewState } from '../controllers/soloAdapters';
import { computeShieldVisuals } from '../shieldVisuals';
import {
  buildExtrudedPawnGeometry,
  computeBoardInteractionHighlights,
  computePieceParallaxOffset,
  resolveActiveMover,
  SHARED_BORDER_GRID_R,
  SOLO_TOKEN_COLORS,
} from './boardCraftGeometry';
import { computeExplorerGeometryMap } from './hexBoardGeometry';
import { HEX_GRID_R, resolveSteppingStoneWorld } from './tileCorridorGeometry';

describe('boardCraftGeometry', () => {
  it('locks HEX_GRID_R to frontStrokeCenterRadius so adjacent cards share one 1x border centerline', () => {
    expect(HEX_GRID_R).toBe(SHARED_BORDER_GRID_R);
    expect(HEX_GRID_R).toBe(STANDARD_CARD_LAYOUT.frontStrokeCenterRadius);

    // Adjacent flat-top white faces are separated by exactly one card border band (~5.7735px)
    const [ax, ay] = hexToPixel({ q: 0, r: 0 }, HEX_GRID_R);
    const [bx, by] = hexToPixel({ q: 1, r: 0 }, HEX_GRID_R);
    const centerDist = Math.hypot(bx - ax, by - ay);
    const innerApothem = (STANDARD_CARD_LAYOUT.innerRadius * Math.sqrt(3)) / 2;
    const seamWidth = centerDist - 2 * innerApothem;
    const singleBorderBand =
      (STANDARD_CARD_LAYOUT.outerRadius - STANDARD_CARD_LAYOUT.innerRadius) * (Math.sqrt(3) / 2);
    expect(seamWidth).toBeCloseTo(singleBorderBand, 6);
  });

  it('computes clamped pan-aware perspective parallax that flips left-to-right and lifts active pawns', () => {
    const left = computePieceParallaxOffset(100, 450, 1440, 900, false);
    const right = computePieceParallaxOffset(1340, 450, 1440, 900, false);
    const centerRest = computePieceParallaxOffset(720, 450, 1440, 900, false);
    const centerActive = computePieceParallaxOffset(720, 450, 1440, 900, true);
    const extreme = computePieceParallaxOffset(-5000, -5000, 1440, 900, true);

    expect(left.px).toBeLessThan(0);
    expect(right.px).toBeGreaterThan(0);
    expect(left.px).toBeCloseTo(-right.px, 4);
    expect(centerRest.px).toBeCloseTo(0, 4);
    expect(centerActive.py).toBeLessThan(centerRest.py);
    expect(centerActive.shadowOpacity).toBeGreaterThan(centerRest.shadowOpacity);

    // Clamped strictly within [-2.6, 2.6] x [-3.8, 0.9]
    expect(extreme.px).toBe(-2.6);
    expect(extreme.py).toBe(-3.8);
  });

  it('builds painter-sorted 2.5D extruded pawn facets with finite coordinates across all 6 facings', () => {
    for (const angle of [-90, -30, 30, 90, 150, 210]) {
      const geom = buildExtrudedPawnGeometry('#e05347', angle, -2.5, -3.1);
      expect(geom.walls).toHaveLength(4);
      for (const wall of geom.walls) {
        expect(wall.d).toMatch(/^M -?\d+\.\d{2} -?\d+\.\d{2} L .* Z$/);
      }
      expect(geom.leftFaceFill).not.toBe(geom.rightFaceFill);
      expect(geom.ridgeLineD).toMatch(/^M -?\d+\.\d{2} -?\d+\.\d{2} L /);
    }
  });

  it('classifies placement vs movement highlights, hides obstructing opponents, and computes route filaments', () => {
    const base = createGame({
      seed: 'board-craft-highlights',
      players: [
        { name: 'You', control: 'human', color: PLAYER_COLORS[0]! },
        { name: 'Aria', control: 'easy', color: PLAYER_COLORS[1]! },
      ],
      ruleset: CANONICAL_ONLINE_RULESET,
    });
    const card0 = base.cardsById[1]!;
    const card1 = base.cardsById[2]!;
    const e0 = card0.tiles.findIndex((t) => t !== 'wall') as 0 | 1 | 2 | 3 | 4 | 5;
    const p0 = card0.tiles[e0] === 'loop' ? ('ccw' as const) : ('outer' as const);
    const e1 = card1.tiles.findIndex((t) => t !== 'wall') as 0 | 1 | 2 | 3 | 4 | 5;
    const p1 = card1.tiles[e1] === 'loop' ? ('ccw' as const) : ('outer' as const);

    const state: GameState = {
      ...base,
      activePlayerIndex: 0,
      board: {
        '0,0': { cardId: card0.id, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
        '1,0': { cardId: card1.id, coord: { q: 1, r: 0 }, rotation: 0, underStack: [] },
      },
      players: [
        {
          ...base.players[0]!,
          explorer: { pos: { cardKey: '0,0', worldEdge: e0, portal: p0 }, facing: 'out' },
        },
        {
          ...base.players[1]!,
          explorer: { pos: { cardKey: '1,0', worldEdge: e1, portal: p1 }, facing: 'in' },
        },
      ],
    };

    // Placement mode never hides opponents or emits route filaments
    const placement = computeBoardInteractionHighlights(state, [
      {
        pos: { cardKey: '0,0', worldEdge: e0, portal: p0 },
        kind: 'explorer-start',
        onSelect: vi.fn(),
      },
    ]);
    expect(placement.isPlacementMode).toBe(true);
    expect(placement.isMovementMode).toBe(false);
    expect(placement.eligibleCardKeys.has('0,0')).toBe(true);
    expect(placement.eligibleCardKeys.has('1,0')).toBe(false);
    expect(placement.hiddenExplorerIds.size).toBe(0);
    expect(placement.routeFilaments).toHaveLength(0);

    // Movement mode hides obstructing opponent on reachable card and draws route filament
    const movement = computeBoardInteractionHighlights(state, [
      { pos: { cardKey: '1,0', worldEdge: e1, portal: p1 }, kind: 'next-step', onSelect: vi.fn() },
    ]);
    expect(movement.isMovementMode).toBe(true);
    expect(movement.hiddenExplorerIds.has(1)).toBe(true);
    expect(movement.hiddenExplorerIds.has(0)).toBe(false);
    expect(movement.routeFilaments).toHaveLength(1);
    expect(movement.routeFilaments[0]?.kind).toBe('next-step');
  });

  it('uses one unified resolveActiveMover for MP Command moves (never hides commanded target, draws filament from target)', () => {
    const base = createGame({
      seed: 'board-craft-command-move',
      players: [
        { name: 'Commander', control: 'human', color: PLAYER_COLORS[0]! },
        { name: 'Commanded', control: 'easy', color: PLAYER_COLORS[1]! },
        { name: 'Bystander', control: 'easy', color: PLAYER_COLORS[2]! },
      ],
      ruleset: CANONICAL_ONLINE_RULESET,
    });
    const card0 = base.cardsById[1]!;
    const card1 = base.cardsById[2]!;
    const e0 = card0.tiles.findIndex((t) => t !== 'wall') as 0 | 1 | 2 | 3 | 4 | 5;
    const p0 = card0.tiles[e0] === 'loop' ? ('ccw' as const) : ('outer' as const);
    const e1 = card1.tiles.findIndex((t) => t !== 'wall') as 0 | 1 | 2 | 3 | 4 | 5;
    const p1 = card1.tiles[e1] === 'loop' ? ('ccw' as const) : ('outer' as const);

    const state: GameState = {
      ...base,
      activePlayerIndex: 0,
      phase: {
        kind: 'move',
        move: {
          targetPlayerId: 1,
          controllerPlayerId: 0,
          stepsRemaining: 2,
          afterMove: 'end-turn',
          afterMoveIsGreed: false,
          afterMoveGreedDepth: 0,
        },
      },
      board: {
        '0,0': { cardId: card0.id, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
        '1,0': { cardId: card1.id, coord: { q: 1, r: 0 }, rotation: 0, underStack: [] },
      },
      players: [
        {
          ...base.players[0]!,
          explorer: { pos: { cardKey: '0,0', worldEdge: e0, portal: p0 }, facing: 'out' },
        },
        {
          ...base.players[1]!,
          explorer: { pos: { cardKey: '1,0', worldEdge: e1, portal: p1 }, facing: 'in' },
        },
        {
          ...base.players[2]!,
          explorer: null,
        },
      ],
    };

    const mover = resolveActiveMover(state);
    expect(mover.playerId).toBe(1);
    expect(mover.entityId).toBeNull();
    expect(mover.color).toBe(PLAYER_COLORS[1]);

    // Both player 0 (commander) and player 1 (commanded mover) stand on highlighted cards:
    // ONLY player 0 should be hidden, NEVER player 1!
    const hl = computeBoardInteractionHighlights(
      state,
      [
        {
          pos: { cardKey: '0,0', worldEdge: e0, portal: p0 },
          kind: 'next-step',
          onSelect: vi.fn(),
        },
        {
          pos: { cardKey: '1,0', worldEdge: e1, portal: p1 },
          kind: 'branch',
          label: 'A',
          onSelect: vi.fn(),
        },
      ],
      false,
      mover,
    );
    expect(hl.hiddenExplorerIds.has(1)).toBe(false);
    expect(hl.hiddenExplorerIds.has(0)).toBe(true);

    const p1Stone = resolveSteppingStoneWorld(
      state.board,
      state.cardsById,
      state.players[1]!.explorer!.pos,
      state.players[1]!.explorer!.facing,
    )!;
    const p0Stone = resolveSteppingStoneWorld(
      state.board,
      state.cardsById,
      state.players[0]!.explorer!.pos,
      state.players[0]!.explorer!.facing,
    )!;
    expect(hl.routeFilaments).toHaveLength(2);
    for (const seg of hl.routeFilaments) {
      expect(seg.x1).toBeCloseTo(p1Stone.cx, 4);
      expect(seg.y1).toBeCloseTo(p1Stone.cy, 4);
      expect(Math.hypot(seg.x1 - p0Stone.cx, seg.y1 - p0Stone.cy)).toBeGreaterThan(10);
    }

    const expGeom = computeExplorerGeometryMap(state, computeShieldVisuals(state), mover);
    expect(expGeom.get(1)?.isActive).toBe(true);
    expect(expGeom.get(0)?.isActive).toBe(false);
  });

  it('resolves non-player-0 Solo movers (partner & hunter) uniformly across hide-set, filament origin, color, and active pawn', () => {
    // Twin Sightline: partner move
    const twCreated = SoloSessionClient.create('the-other-you', 'board-craft-solo-partner');
    expect(twCreated.ok).toBe(true);
    if (!twCreated.ok) return;
    try {
      const stRes = twCreated.value.getState();
      expect(stRes.ok).toBe(true);
      if (!stRes.ok) return;
      const st = stRes.value;
      expect(st.mode.archetype).toBe('the-other-you');
      if (st.mode.archetype !== 'the-other-you') return;

      const partnerMoveState = {
        ...st,
        phase: {
          kind: 'move' as const,
          actor: { kind: 'partner' as const },
          stepsRemaining: 3,
          moveKind: { kind: 'normal' as const },
          after: { kind: 'end-turn' as const },
          startCoord: { q: 0, r: 0 },
          hitHazardThisMove: false,
          enteredOtherHexThisMove: false,
        },
      };
      const boardView = toSoloBoardViewState(partnerMoveState);
      const mover = resolveActiveMover(boardView);
      expect(mover.playerId).toBeNull();
      expect(mover.entityId).toBe('partner-0');
      expect(mover.color).toBe(SOLO_TOKEN_COLORS.partner);

      const primaryPos = boardView.players[0]!.explorer!.pos;
      const hl = computeBoardInteractionHighlights(
        boardView,
        [{ pos: primaryPos, kind: 'next-step', onSelect: vi.fn() }],
        false,
        mover,
      );
      expect(hl.hiddenExplorerIds.has(0)).toBe(true);

      const partnerStone = resolveSteppingStoneWorld(
        boardView.board,
        boardView.cardsById,
        mover.pos!,
        mover.facing!,
      )!;
      expect(hl.routeFilaments).toHaveLength(1);
      expect(hl.routeFilaments[0]?.x1).toBeCloseTo(partnerStone.cx, 4);
      expect(hl.routeFilaments[0]?.y1).toBeCloseTo(partnerStone.cy, 4);

      const expGeom = computeExplorerGeometryMap(boardView, computeShieldVisuals(boardView), mover);
      expect(expGeom.get(0)?.isActive).toBe(false);
    } finally {
      twCreated.value.dispose();
    }

    // Shadow Hunt: Command hunter move
    const shCreated = SoloSessionClient.create('shadow-hunt', 'board-craft-solo-hunter');
    expect(shCreated.ok).toBe(true);
    if (!shCreated.ok) return;
    try {
      const stRes = shCreated.value.getState();
      expect(stRes.ok).toBe(true);
      if (!stRes.ok) return;
      const st = stRes.value;
      if (st.mode.archetype !== 'shadow-hunt' || !st.mode.hunters[0]) return;

      const hunterMoveState = {
        ...st,
        phase: {
          kind: 'move' as const,
          actor: { kind: 'hunter' as const, index: 0 },
          stepsRemaining: 2,
          moveKind: { kind: 'command' as const, ignoreHazards: false },
          after: { kind: 'end-turn' as const },
          startCoord: { q: 0, r: 0 },
          hitHazardThisMove: false,
          enteredOtherHexThisMove: false,
        },
      };
      const boardView = toSoloBoardViewState(hunterMoveState);
      const mover = resolveActiveMover(boardView);
      expect(mover.playerId).toBeNull();
      expect(mover.entityId).toBe('hunter-0');
      expect(mover.color).toBe(SOLO_TOKEN_COLORS.hunter);

      const primaryPos = boardView.players[0]!.explorer!.pos;
      const hl = computeBoardInteractionHighlights(
        boardView,
        [{ pos: primaryPos, kind: 'next-step', onSelect: vi.fn() }],
        false,
        mover,
      );
      expect(hl.hiddenExplorerIds.has(0)).toBe(true);
      const hunterStone = resolveSteppingStoneWorld(
        boardView.board,
        boardView.cardsById,
        mover.pos!,
        mover.facing!,
      )!;
      expect(hl.routeFilaments).toHaveLength(1);
      expect(hl.routeFilaments[0]?.x1).toBeCloseTo(hunterStone.cx, 4);
      expect(hl.routeFilaments[0]?.y1).toBeCloseTo(hunterStone.cy, 4);
    } finally {
      shCreated.value.dispose();
    }
  });
});
