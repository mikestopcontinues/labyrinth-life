import { ALL_EDGES, coordKey, neighborCoord, type CoordKey, type HexCoord } from '@lablife/engine';
import type { TableBoardViewState } from './controllers/tableSessionAdapter';

type BoardHexShield = {
  readonly coord: HexCoord;
  readonly key: CoordKey;
  readonly isAnchor: boolean;
  readonly ownerIds: readonly number[];
  readonly primaryColor: string;
  readonly protectsInhabitants: boolean;
  readonly remainingTurns: number;
};

type PlayerShieldBadge = {
  readonly playerId: number;
  readonly isExplorerShielded: boolean;
  readonly hasPerimeterRing: boolean;
  readonly perimeterProtectsInhabitants: boolean;
  readonly protectedByRingOwnerId: number | null;
  readonly label: string;
  readonly tooltip: string;
};

export type ShieldVisualSummary = {
  readonly shieldedHexes: ReadonlyMap<CoordKey, BoardHexShield>;
  readonly playerBadges: ReadonlyMap<number, PlayerShieldBadge>;
};

const axialHexDistance = (a: HexCoord, b: HexCoord): number => {
  const dq = a.q - b.q;
  const dr = a.r - b.r;
  return (Math.abs(dq) + Math.abs(dr) + Math.abs(dq + dr)) / 2;
};

const getPerimeterCoords = (center: HexCoord): readonly HexCoord[] => [
  center,
  ...ALL_EDGES.map((edge) => neighborCoord(center, edge)),
];

/**
 * Derives active Sanctuary perimeter hex overlays and explorer protection badges
 * matching `crates/lablife-rules/src/engine/mod.rs` (`> state.turn`, distance `<= 1`).
 */
export const computeShieldVisuals = (
  state: Pick<TableBoardViewState, 'board' | 'players' | 'turn'>,
): ShieldVisualSummary => {
  const activePerimeters: {
    readonly ownerId: number;
    readonly ownerName: string;
    readonly color: string;
    readonly center: HexCoord;
    readonly protectsInhabitants: boolean;
    readonly remainingTurns: number;
  }[] = [];

  for (const player of state.players) {
    const until = player.perimeterShieldUntilTurn ?? 0;
    const center = player.perimeterShieldCoord ?? null;
    if (until > state.turn && center) {
      activePerimeters.push({
        ownerId: player.id,
        ownerName: player.name,
        color: player.color,
        center,
        protectsInhabitants: Boolean(player.perimeterProtectsInhabitants),
        remainingTurns: until - state.turn,
      });
    }
  }

  const hexBuilder = new Map<
    CoordKey,
    {
      coord: HexCoord;
      isAnchor: boolean;
      ownerIds: number[];
      primaryColor: string;
      protectsInhabitants: boolean;
      remainingTurns: number;
    }
  >();

  for (const ring of activePerimeters) {
    const ringCoords = getPerimeterCoords(ring.center);
    for (let i = 0; i < ringCoords.length; i++) {
      const coord = ringCoords[i]!;
      const key = coordKey(coord);
      const isAnchor = i === 0;
      const existing = hexBuilder.get(key);
      if (!existing) {
        hexBuilder.set(key, {
          coord,
          isAnchor,
          ownerIds: [ring.ownerId],
          primaryColor: ring.color,
          protectsInhabitants: ring.protectsInhabitants,
          remainingTurns: ring.remainingTurns,
        });
      } else {
        if (!existing.ownerIds.includes(ring.ownerId)) {
          existing.ownerIds.push(ring.ownerId);
        }
        if (isAnchor) {
          existing.isAnchor = true;
          existing.primaryColor = ring.color;
        }
        if (ring.protectsInhabitants) {
          existing.protectsInhabitants = true;
        }
        if (ring.remainingTurns > existing.remainingTurns) {
          existing.remainingTurns = ring.remainingTurns;
        }
      }
    }
  }

  const shieldedHexes = new Map<CoordKey, BoardHexShield>();
  for (const [key, entry] of hexBuilder) {
    shieldedHexes.set(key, {
      coord: entry.coord,
      key,
      isAnchor: entry.isAnchor,
      ownerIds: entry.ownerIds,
      primaryColor: entry.primaryColor,
      protectsInhabitants: entry.protectsInhabitants,
      remainingTurns: entry.remainingTurns,
    });
  }

  const playerBadges = new Map<number, PlayerShieldBadge>();
  for (const player of state.players) {
    const wardActive = (player.wardUntilTurn ?? 0) > state.turn;
    const sabotageImmune = (player.sabotageImmuneUntilTurn ?? 0) > state.turn;
    const ownRing = activePerimeters.find((r) => r.ownerId === player.id) ?? null;

    let protectedByRingOwnerId: number | null = null;
    let protectedByRingOwnerName: string | null = null;
    if (player.explorer) {
      const placed = state.board[player.explorer.pos.cardKey];
      if (placed) {
        const coveringRing = activePerimeters.find(
          (ring) => ring.protectsInhabitants && axialHexDistance(placed.coord, ring.center) <= 1,
        );
        if (coveringRing) {
          protectedByRingOwnerId = coveringRing.ownerId;
          protectedByRingOwnerName = coveringRing.ownerName;
        }
      }
    }

    const isExplorerShielded = wardActive || sabotageImmune || protectedByRingOwnerId !== null;
    const hasPerimeterRing = ownRing !== null;

    if (!isExplorerShielded && !hasPerimeterRing) continue;

    const parts: string[] = [];
    const tooltipParts: string[] = [];

    if (hasPerimeterRing && ownRing) {
      parts.push(ownRing.protectsInhabitants ? 'Sanctuary: Ring + Foes' : 'Sanctuary: 7-Card Ring');
      tooltipParts.push(
        ownRing.protectsInhabitants
          ? `Protects 7-card ring around (${ownRing.center.q}, ${ownRing.center.r}) and explorers inside it.`
          : `Protects 7-card ring around (${ownRing.center.q}, ${ownRing.center.r}) from card mutations.`,
      );
    }

    if (wardActive) {
      parts.push('Warded');
      tooltipParts.push('Protected by Avatar Ward until next turn.');
    } else if (sabotageImmune) {
      parts.push(hasPerimeterRing ? 'Self' : 'Shielded');
      tooltipParts.push('Explorer immune to Charm and Command until next turn.');
    } else if (protectedByRingOwnerId !== null && protectedByRingOwnerId !== player.id) {
      parts.push('In Sanctuary');
      tooltipParts.push(
        `Standing inside ${protectedByRingOwnerName ?? 'a'} Sanctuary ring (immune to Charm/Command).`,
      );
    }

    playerBadges.set(player.id, {
      playerId: player.id,
      isExplorerShielded,
      hasPerimeterRing,
      perimeterProtectsInhabitants: ownRing?.protectsInhabitants ?? false,
      protectedByRingOwnerId,
      label: parts.join(' · '),
      tooltip: tooltipParts.join(' '),
    });
  }

  return { shieldedHexes, playerBadges };
};
