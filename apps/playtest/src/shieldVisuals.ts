import { ALL_EDGES, coordKey, neighborCoord, type CoordKey, type HexCoord } from '@lablife/engine';
import type { TableBoardViewState } from './controllers/tableSessionAdapter';

type BoardHexShield = {
  readonly coord: HexCoord;
  readonly key: CoordKey;
  readonly isAnchor: boolean;
  readonly scope: 'perimeter' | 'card';
  readonly ownerIds: readonly number[];
  readonly primaryColor: string;
  readonly remainingTurns: number;
};

type PlayerShieldBadge = {
  readonly playerId: number;
  readonly isExplorerShielded: boolean;
  readonly hasPerimeterRing: boolean;
  readonly shieldedCardId: number | null;
  readonly label: string;
  readonly tooltip: string;
};

export type ShieldVisualSummary = {
  readonly shieldedHexes: ReadonlyMap<CoordKey, BoardHexShield>;
  readonly playerBadges: ReadonlyMap<number, PlayerShieldBadge>;
};

const getPerimeterCoords = (center: HexCoord): readonly HexCoord[] => [
  center,
  ...ALL_EDGES.map((edge) => neighborCoord(center, edge)),
];

/**
 * Derives active Sanctuary perimeter hex overlays, Single-Card Sanctuary crests,
 * and explorer protection badges matching `crates/lablife-rules/src/engine/sanctuary.rs`.
 */
export const computeShieldVisuals = (
  state: Pick<TableBoardViewState, 'board' | 'players' | 'turn'>,
): ShieldVisualSummary => {
  const hexBuilder = new Map<
    CoordKey,
    {
      coord: HexCoord;
      isAnchor: boolean;
      scope: 'perimeter' | 'card';
      ownerIds: number[];
      primaryColor: string;
      remainingTurns: number;
    }
  >();

  const cardCoordById = new Map<number, HexCoord>();
  for (const placed of Object.values(state.board)) {
    cardCoordById.set(placed.cardId, placed.coord);
  }

  const upsertHex = (
    coord: HexCoord,
    ownerId: number,
    color: string,
    isAnchor: boolean,
    scope: 'perimeter' | 'card',
    remainingTurns: number,
  ) => {
    const key = coordKey(coord);
    const existing = hexBuilder.get(key);
    if (!existing) {
      hexBuilder.set(key, {
        coord,
        isAnchor,
        scope,
        ownerIds: [ownerId],
        primaryColor: color,
        remainingTurns,
      });
    } else {
      if (!existing.ownerIds.includes(ownerId)) existing.ownerIds.push(ownerId);
      if (isAnchor) {
        existing.isAnchor = true;
        existing.primaryColor = color;
        existing.scope = scope;
      }
      if (remainingTurns > existing.remainingTurns) {
        existing.remainingTurns = remainingTurns;
      }
    }
  };

  const playerBadges = new Map<number, PlayerShieldBadge>();
  for (const player of state.players) {
    const sabotageImmune = (player.sabotageImmuneUntilTurn ?? 0) > state.turn;
    const perimUntil = player.perimeterShieldUntilTurn ?? 0;
    const perimCenter = player.perimeterShieldCoord ?? null;
    const hasPerimeterRing = perimUntil > state.turn && perimCenter !== null;

    const cardUntil = player.cardShieldUntilTurn ?? 0;
    const rawShieldedCardId = player.shieldedCardId ?? null;
    const shieldedCardCoord =
      cardUntil > state.turn && rawShieldedCardId !== null
        ? (cardCoordById.get(rawShieldedCardId) ?? null)
        : null;
    const hasCardShield = shieldedCardCoord !== null && rawShieldedCardId !== null;

    if (hasPerimeterRing && perimCenter) {
      const ringCoords = getPerimeterCoords(perimCenter);
      for (let i = 0; i < ringCoords.length; i++) {
        upsertHex(
          ringCoords[i]!,
          player.id,
          player.color,
          i === 0,
          'perimeter',
          perimUntil - state.turn,
        );
      }
    }
    if (hasCardShield && shieldedCardCoord) {
      upsertHex(shieldedCardCoord, player.id, player.color, true, 'card', cardUntil - state.turn);
    }

    if (!sabotageImmune && !hasPerimeterRing && !hasCardShield) continue;

    const parts: string[] = [];
    const tooltipParts: string[] = [];
    if (hasCardShield) {
      parts.push('Card Shield');
      tooltipParts.push(
        `Protects card #${String(rawShieldedCardId)} from board mutations until next turn.`,
      );
    }
    if (hasPerimeterRing && perimCenter) {
      parts.push('7-Card Ring');
      tooltipParts.push(
        `Protects 7-card ring around (${perimCenter.q}, ${perimCenter.r}) from card mutations.`,
      );
    }
    if (sabotageImmune) {
      parts.push(hasPerimeterRing || hasCardShield ? 'Self' : 'Shielded');
      tooltipParts.push('Explorer immune to Charm and Command until next turn.');
    }

    playerBadges.set(player.id, {
      playerId: player.id,
      isExplorerShielded: sabotageImmune,
      hasPerimeterRing,
      shieldedCardId: hasCardShield ? rawShieldedCardId : null,
      label: `Sanctuary: ${parts.join(' · ')}`,
      tooltip: tooltipParts.join(' '),
    });
  }

  const shieldedHexes = new Map<CoordKey, BoardHexShield>();
  for (const [key, entry] of hexBuilder) {
    shieldedHexes.set(key, {
      coord: entry.coord,
      key,
      isAnchor: entry.isAnchor,
      scope: entry.scope,
      ownerIds: entry.ownerIds,
      primaryColor: entry.primaryColor,
      remainingTurns: entry.remainingTurns,
    });
  }

  return { shieldedHexes, playerBadges };
};
