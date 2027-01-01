import {
  CANONICAL_SEAT_COLORS,
  THEME_CATALOG,
  type WireCardDef,
  type WireSoloAction,
  type WireSoloState,
} from '@lablife/contract';
import {
  CANONICAL_RULESET,
  coordKey,
  SOLO_MODE_PRESETS,
  stepExplorer,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type HexCoord,
  type PlacedCard,
  type PowerName,
  type RulesetSpec,
  type SoloPresetId,
  type TilePos,
} from '@lablife/engine';
import { SOLO_TOKEN_COLORS } from '../components/boardCraftGeometry';
import type {
  SoloBoardEntities,
  SoloEntityToken,
  SoloSightlineBeam,
} from '../components/soloEntityTypes';
import type { TileHighlight } from '../components/stagedOverlayTypes';
import { toEdgeIdx } from '../search';
import { collectUniqueStealthDests, resolveSoloActorExplorer } from './soloPowerHelpers';
import { computeMoveStepHighlights } from './stagingHelpers';
import type {
  ActiveMoverDescriptor,
  TableBoardViewState,
  TableCardView,
  TableHandPlayerView,
  TableHistoryViewState,
} from './tableSessionAdapter';

const POWER_NAME_SET = new Set<string>(THEME_CATALOG.powers.map((p) => p.id));
const isPowerName = (raw: string): raw is PowerName => POWER_NAME_SET.has(raw);
const toPowerName = (raw: string): PowerName => (isPowerName(raw) ? raw : 'lust');

const COORD_KEY_RE = /^(-?\d+),(-?\d+)$/;
const parseSafeCoordKey = (raw: string): CoordKey => {
  const m = COORD_KEY_RE.exec(raw);
  if (!m) return '0,0';
  return coordKey({ q: Number(m[1]), r: Number(m[2]) });
};

const normalizedCardsCache = new WeakMap<
  Readonly<Record<string, WireCardDef>>,
  Readonly<Record<number, TableCardView>>
>();

const normalizeCardsById = (
  raw: Readonly<Record<string, WireCardDef>>,
): Readonly<Record<number, TableCardView>> => {
  const cached = normalizedCardsCache.get(raw);
  if (cached) return cached;
  const out: Record<number, TableCardView> = {};
  for (const [k, def] of Object.entries(raw)) {
    const id = Number(k);
    const rawPrint = def.rolePrintName ?? def.roleName;
    const rolePrintName = rawPrint.includes('\n') ? rawPrint : rawPrint.replace('/', '\n');
    out[id] = {
      id: def.id,
      powers: [toPowerName(def.powers[0]), toPowerName(def.powers[1])],
      roleName: def.roleName,
      rolePrintName,
      tiles: def.tiles,
      roleSpin: def.roleSpin === 1 ? 1 : 0,
    };
  }
  normalizedCardsCache.set(raw, out);
  return out;
};

const normalizeBoard = (raw: WireSoloState['board']): Readonly<Record<CoordKey, PlacedCard>> => {
  const out: Record<CoordKey, PlacedCard> = {};
  for (const [k, p] of Object.entries(raw)) {
    out[parseSafeCoordKey(k)] = {
      cardId: p.cardId,
      coord: p.coord,
      rotation: toEdgeIdx(p.rotation),
      underStack: p.underStack,
    };
  }
  return out;
};

const SOLO_BASE_RULESET: RulesetSpec = CANONICAL_RULESET;

const toSoloTilePos = (pos: WireSoloState['explorer']['pos']): TilePos => ({
  cardKey: parseSafeCoordKey(pos.cardKey),
  worldEdge: toEdgeIdx(pos.worldEdge),
  portal: pos.portal,
});

/**
 * Resolves the authoritative solo active mover for board lighting, hide-set
 * filtering, route filament origin, and active chevron/lift rendering.
 */
const resolveSoloActiveMover = (state: WireSoloState): ActiveMoverDescriptor | null => {
  if (state.phase.kind === 'move') {
    const actor = state.phase.actor;
    const exp = resolveSoloActorExplorer(state, actor);
    if (!exp) return null;
    const pos = toSoloTilePos(exp.pos);
    switch (actor.kind) {
      case 'primary':
        return {
          playerId: 0,
          pos,
          facing: exp.facing,
          color: CANONICAL_SEAT_COLORS[0],
        };
      case 'partner':
        return {
          playerId: null,
          entityId: 'partner-0',
          pos,
          facing: exp.facing,
          color: SOLO_TOKEN_COLORS.partner,
        };
      case 'hunter':
        return {
          playerId: null,
          entityId: `hunter-${String(actor.index)}`,
          pos,
          facing: exp.facing,
          color: SOLO_TOKEN_COLORS.hunter,
        };
      case 'rival':
        return {
          playerId: null,
          entityId: 'rival-0',
          pos,
          facing: exp.facing,
          color: SOLO_TOKEN_COLORS.rival,
        };
      case 'patron':
        return {
          playerId: null,
          entityId: 'patron-0',
          pos,
          facing: exp.facing,
          color: SOLO_TOKEN_COLORS.patron,
        };
      default: {
        const exhaustive: never = actor;
        return exhaustive;
      }
    }
  }
  if (state.mode.archetype === 'the-other-you' && !state.mode.leadIsA) {
    return {
      playerId: null,
      entityId: 'partner-0',
      pos: toSoloTilePos(state.mode.partner.pos),
      facing: state.mode.partner.facing,
      color: SOLO_TOKEN_COLORS.partner,
    };
  }
  return null;
};

export const toSoloBoardViewState = (state: WireSoloState): TableBoardViewState => {
  const cardsById = normalizeCardsById(state.cardsById);
  const board = normalizeBoard(state.board);

  return {
    board,
    cardsById,
    activePlayerIndex: 0,
    activeMover: resolveSoloActiveMover(state),
    turn: state.turn,
    ruleset: SOLO_BASE_RULESET,
    phase:
      state.phase.kind === 'move'
        ? { kind: 'move', move: { targetPlayerId: 0 } }
        : { kind: state.phase.kind },
    players: [
      {
        id: 0,
        name: 'You',
        color: CANONICAL_SEAT_COLORS[0],
        explorer: {
          pos: toSoloTilePos(state.explorer.pos),
          facing: state.explorer.facing,
        },
        perimeterShieldUntilTurn: 0,
        shieldedCardId: undefined,
        cardShieldUntilTurn: 0,
        sabotageImmuneUntilTurn: state.sanctuaryActive ? state.turn + 1 : 0,
      },
    ],
  };
};

export const getPrimarySoloGoalId = (state: WireSoloState): number | null => {
  const m = state.mode;
  switch (m.archetype) {
    case 'shadow-hunt':
      return m.goals.find((id): id is number => id !== null) ?? null;
    case 'usurpers-wake':
      return m.slots.find((id): id is number => id !== null) ?? null;
    case 'patron-tour':
      return m.commissions.find((id): id is number => id !== null) ?? null;
    case 'the-other-you':
      return m.leadIsA ? (m.goalA ?? m.goalB ?? null) : (m.goalB ?? m.goalA ?? null);
    default: {
      const exhaustive: never = m;
      return exhaustive;
    }
  }
};

export const toSoloHandPlayerView = (state: WireSoloState): TableHandPlayerView => ({
  id: 0,
  name: 'You',
  hand: state.hand,
  goalCardId: getPrimarySoloGoalId(state),
});

export const toSoloHistoryViewState = (state: WireSoloState): TableHistoryViewState => {
  const preset = SOLO_MODE_PRESETS.find((p) => p.id === state.presetId);
  return {
    rulesetName: preset?.title ?? state.presetId,
    turn: state.turn,
    events: state.events.map((e) => ({
      seq: e.seq,
      turn: e.turn,
      summary: e.summary,
      fizzled: e.fizzled,
    })),
  };
};

export const buildSoloBoardEntities = (state: WireSoloState): SoloBoardEntities => {
  const tokens: SoloEntityToken[] = [];
  const beams: SoloSightlineBeam[] = [];
  let dangerCoords: readonly HexCoord[] = [];
  const m = state.mode;
  const movingActor = state.phase.kind === 'move' ? state.phase.actor : null;

  if (m.archetype === 'shadow-hunt') {
    dangerCoords = m.endOfTurnDangerCoords;
    m.hunters.forEach((h, idx) => {
      const placed = state.board[h.pos.pos.cardKey];
      const coord = placed?.coord ?? { q: 0, r: 0 };
      const isCommandMoving = movingActor?.kind === 'hunter' && movingActor.index === idx;
      tokens.push({
        kind: 'hunter',
        id: `hunter-${String(idx)}`,
        coord,
        pos: h.pos,
        gazeEdge: h.gazeEdge,
        stunned: h.stunned,
        isCommandMoving,
      });
      if (placed) {
        beams.push({
          id: `gaze-${String(idx)}`,
          origin: placed.coord,
          edge: h.gazeEdge,
          coords: h.sightlineCoords,
          color: '#7f1d1d',
          stunned: h.stunned,
        });
      }
    });
  } else if (m.archetype === 'usurpers-wake') {
    if (m.rivalPawn) {
      const placed = state.board[m.rivalPawn.pos.cardKey];
      const coord = placed?.coord ?? { q: 0, r: 0 };
      tokens.push({
        kind: 'rival',
        id: 'rival-0',
        coord,
        pos: m.rivalPawn,
        spotlightEdge: m.rivalEdge,
        stunned: m.rivalStunned,
        isCommandMoving: movingActor?.kind === 'rival',
      });
      if (placed) {
        beams.push({
          id: 'spotlight-0',
          origin: placed.coord,
          edge: m.rivalEdge,
          coords: m.sightlineCoords,
          color: '#b45309',
          stunned: m.rivalStunned,
        });
      }
    }
  } else if (m.archetype === 'patron-tour') {
    const placed = state.board[m.patron.pos.cardKey];
    const coord = placed?.coord ?? { q: 0, r: 0 };
    tokens.push({
      kind: 'patron',
      id: 'patron-0',
      coord,
      pos: m.patron,
      sightlineEdge: m.patronEdge,
      isCommandMoving: movingActor?.kind === 'patron',
    });
    if (placed) {
      beams.push({
        id: 'patron-beam-0',
        origin: placed.coord,
        edge: m.patronEdge,
        coords: m.sightlineCoords,
        color: '#6d28d9',
      });
    }
  } else {
    const partnerActive =
      (state.phase.kind === 'move' && state.phase.actor.kind === 'partner') ||
      (state.phase.kind !== 'move' && !m.leadIsA);
    tokens.push({
      kind: 'partner',
      id: 'partner-0',
      pos: m.partner,
      label: 'B',
      active: partnerActive,
    });
  }

  return { tokens, beams, dangerCoords };
};

export interface SoloHudChip {
  readonly label: string;
  readonly shortLabel?: string;
  readonly value: string;
  readonly detail?: string;
  readonly tier: 'primary' | 'mode' | 'secondary';
}

export interface SoloOpenCard {
  readonly id: number;
  readonly tag: string;
  readonly shortTag: string;
  readonly kind: 'goal' | 'persona';
}

export const buildSoloHudSummary = (
  state: WireSoloState,
): {
  readonly title: string;
  readonly chips: readonly SoloHudChip[];
  readonly openCards: readonly SoloOpenCard[];
} => {
  const preset = SOLO_MODE_PRESETS.find((p) => p.id === state.presetId);
  const title = preset?.title ?? state.presetId;
  const chips: SoloHudChip[] = [
    {
      label: 'Score',
      value: `${String(state.score)}/${String(state.targetPoints)}`,
      tier: 'primary',
    },
    { label: 'Deck', shortLabel: 'D', value: String(state.drawPileCount), tier: 'mode' },
  ];
  const openCards: SoloOpenCard[] = [];
  const m = state.mode;

  if (m.archetype === 'shadow-hunt') {
    chips.push({ label: 'Torches', shortLabel: 'T', value: String(m.torches), tier: 'mode' });
    chips.push({
      label: 'Banked',
      shortLabel: 'B',
      value: String(m.bankedGoals.length),
      tier: 'secondary',
    });
    m.goals.forEach((id, i) => {
      if (id !== null) {
        openCards.push({
          id,
          tag: `Goal ${String(i + 1)}`,
          shortTag: `G${String(i + 1)}`,
          kind: 'goal',
        });
      }
    });
    if (m.stalkerPersona !== undefined) {
      openCards.push({
        id: m.stalkerPersona,
        tag: 'Stalker',
        shortTag: 'Stalker',
        kind: 'persona',
      });
    }
  } else if (m.archetype === 'usurpers-wake') {
    const rivalTarget = preset?.rivalTarget ?? 4;
    chips.push({
      label: 'Rival',
      shortLabel: 'R',
      value: `${String(m.rivalSteals)}/${String(rivalTarget)}`,
      tier: 'mode',
    });
    m.slots.forEach((id, i) => {
      if (id !== null) {
        openCards.push({
          id,
          tag: `Market ${String(i + 1)}`,
          shortTag: `M${String(i + 1)}`,
          kind: 'goal',
        });
      }
    });
    if (m.usurperPersona !== undefined) {
      openCards.push({
        id: m.usurperPersona,
        tag: 'Obsession',
        shortTag: 'Obs',
        kind: 'persona',
      });
    }
  } else if (m.archetype === 'patron-tour') {
    chips.push({
      label: 'Banked',
      shortLabel: 'B',
      value: String(m.bankedCommissions.length),
      tier: 'mode',
    });
    m.commissions.forEach((id, i) => {
      if (id !== null) {
        openCards.push({
          id,
          tag: `Commission ${String(i + 1)}`,
          shortTag: `C${String(i + 1)}`,
          kind: 'goal',
        });
      }
    });
    if (m.tastePersona !== undefined) {
      openCards.push({
        id: m.tastePersona,
        tag: 'Patron Taste',
        shortTag: 'Taste',
        kind: 'persona',
      });
    }
  } else {
    const quota = m.goalQuotaEach;
    chips.push({ label: 'Lives', shortLabel: 'L', value: String(m.lives), tier: 'mode' });
    chips.push({
      label: 'Banked',
      shortLabel: 'B',
      value: `${String(m.bankedA.length + m.bankedB.length)}/${String(quota * 2)}`,
      detail: `A ${String(m.bankedA.length)}/${String(quota)} · B ${String(m.bankedB.length)}/${String(quota)}`,
      tier: 'mode',
    });
    if (m.goalA !== undefined) {
      openCards.push({ id: m.goalA, tag: 'Twin A Goal', shortTag: 'Twin A', kind: 'goal' });
    }
    if (m.goalB !== undefined) {
      openCards.push({ id: m.goalB, tag: 'Twin B Goal', shortTag: 'Twin B', kind: 'goal' });
    }
  }

  return { title, chips, openCards };
};

export const formatSoloOutcomeLabel = (state: WireSoloState): string => {
  if (!state.outcome) return 'Game Over';
  if (state.outcome.kind === 'victory') return 'Victory!';
  const preset = SOLO_MODE_PRESETS.find((p) => p.id === state.presetId);
  const rivalTarget = preset?.rivalTarget ?? 4;
  const reasonMap: Readonly<Record<string, string>> = {
    'deck-exhausted': 'Deck exhausted',
    'clock-expired': 'Clock expired',
    'out-of-lives': 'Out of lives',
    'out-of-torches': 'Out of torches',
    'hunter-capture': 'Captured by the Hunter',
    'rival-beat-target': `Auditor claimed ${String(rivalTarget)} cards`,
    'maze-sealed': 'Maze sealed',
    'step-budget-exceeded': 'Turn limit reached',
  };
  return `Defeat — ${reasonMap[state.outcome.reason] ?? state.outcome.reason}`;
};

export const computeSoloPlacementCoords = (
  legal: readonly WireSoloAction[],
  selectedHandCardId: number | null,
  selectedBoardCoord: HexCoord | null,
): {
  readonly coords: readonly HexCoord[];
  readonly validRotationsFor: (c: HexCoord) => readonly EdgeIdx[];
} => {
  const coordMap = new Map<CoordKey, HexCoord>();
  const rotMap = new Map<CoordKey, EdgeIdx[]>();
  const add = (c: HexCoord, rot: number) => {
    const k = coordKey(c);
    coordMap.set(k, c);
    const list = rotMap.get(k) ?? [];
    const e = toEdgeIdx(rot);
    if (!list.includes(e)) list.push(e);
    rotMap.set(k, list);
  };

  for (const a of legal) {
    if (
      a.type === 'play-card' &&
      (selectedHandCardId === null || a.cardId === selectedHandCardId)
    ) {
      add(a.coord, a.rotation);
    } else if (
      a.type === 'power-brawn' &&
      selectedBoardCoord !== null &&
      a.from.q === selectedBoardCoord.q &&
      a.from.r === selectedBoardCoord.r
    ) {
      add(a.to, a.rotation);
    }
  }
  return {
    coords: Array.from(coordMap.values()),
    validRotationsFor: (c: HexCoord) => rotMap.get(coordKey(c)) ?? [],
  };
};

export const computeSoloTargetableKeys = (
  legal: readonly WireSoloAction[],
  selectedBoardKey: CoordKey | null,
  selectedHandCardId: number | null,
): ReadonlySet<CoordKey> => {
  const keys = new Set<CoordKey>();
  for (const a of legal) {
    if (a.type === 'power-logic' || a.type === 'power-know-how') keys.add(coordKey(a.coord));
    else if (a.type === 'power-brawn') keys.add(coordKey(a.from));
    else if (a.type === 'power-creativity') {
      if (selectedHandCardId === null || a.handCardId === selectedHandCardId) {
        keys.add(coordKey(a.target));
      }
    } else if (a.type === 'power-deviance') {
      const ka = coordKey(a.coordA);
      const kb = coordKey(a.coordB);
      if (!selectedBoardKey) {
        keys.add(ka);
        keys.add(kb);
      } else if (selectedBoardKey === ka) {
        keys.add(kb);
      } else if (selectedBoardKey === kb) {
        keys.add(ka);
      }
    }
  }
  return keys;
};

export const computeSoloTileHighlights = (
  state: WireSoloState,
  legal: readonly WireSoloAction[],
  onDispatch: (action: WireSoloAction) => void,
  onSelectStealthDest?: (pos: TilePos, facings: readonly Facing[]) => void,
  normalizedView?: Pick<TableBoardViewState, 'board' | 'cardsById'> | null,
): TileHighlight[] => {
  const stepActs = legal.filter(
    (a): a is Extract<WireSoloAction, { type: 'step-move' }> => a.type === 'step-move',
  );
  if (state.phase.kind === 'move' && stepActs.length > 0) {
    const actorExp = resolveSoloActorExplorer(state, state.phase.actor);
    if (!actorExp) return [];
    const pos: TilePos = {
      cardKey: parseSafeCoordKey(actorExp.pos.cardKey),
      worldEdge: toEdgeIdx(actorExp.pos.worldEdge),
      portal: actorExp.pos.portal,
    };
    const board = normalizedView?.board ?? normalizeBoard(state.board);
    const cardsById = normalizedView?.cardsById ?? normalizeCardsById(state.cardsById);
    const step = stepExplorer(board, cardsById, { pos, facing: actorExp.facing }, null);
    const dispatchBranch = (branch?: TilePos['portal']) => {
      const matched =
        branch !== undefined
          ? (stepActs.find((a) => a.branch === branch) ?? stepActs[0])
          : stepActs[0];
      if (matched) onDispatch(matched);
    };
    if (step.kind === 'choice' && stepActs.length === 1 && stepActs[0]?.branch !== undefined) {
      const forced = step.options.find((opt) => opt.branch === stepActs[0].branch);
      if (forced) {
        return [
          {
            pos: forced.next.pos,
            kind: 'next-step',
            label: '→',
            onSelect: () => onDispatch(stepActs[0]),
          },
        ];
      }
    }
    return computeMoveStepHighlights(step, pos, dispatchBranch);
  }

  const stealthDests = collectUniqueStealthDests(legal, parseSafeCoordKey);
  if (stealthDests.length > 0) {
    return stealthDests.map((dest) => ({
      pos: dest.pos,
      kind: 'stealth' as const,
      onSelect: () => {
        if (onSelectStealthDest) {
          onSelectStealthDest(dest.pos, dest.facings);
        } else {
          const fallback = legal.find(
            (a): a is Extract<WireSoloAction, { type: 'power-stealth' }> =>
              a.type === 'power-stealth' &&
              a.dest.cardKey === dest.pos.cardKey &&
              toEdgeIdx(a.dest.worldEdge) === dest.pos.worldEdge &&
              a.dest.portal === dest.pos.portal,
          );
          if (fallback) onDispatch(fallback);
        }
      },
    }));
  }

  return [];
};

export const isSoloPresetId = (value: string | undefined): value is SoloPresetId =>
  SOLO_MODE_PRESETS.some((p) => p.id === value);
