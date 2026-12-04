import {
  ALL_EDGES,
  ccwEdge,
  coordKey,
  cwEdge,
  getCoordsWithinRadius,
  getPlaymatRimExit,
  hexDistance,
  neighborCoord,
  oppositeEdge,
  parseCoordKey,
  worldToLocalEdge,
} from './hex';
import type {
  CardDef,
  CoordKey,
  EdgeIdx,
  ExplorerState,
  Facing,
  HexCoord,
  PlacedCard,
  Portal,
  RulesetConfig,
  TilePos,
  TileType,
} from './types';

export type StepOutcome =
  | {
      readonly kind: 'move';
      readonly next: ExplorerState;
      readonly enteredCardKey: CoordKey | null;
    }
  | {
      readonly kind: 'choice';
      readonly options: readonly {
        readonly branch: Portal;
        readonly next: ExplorerState;
        readonly enteredCardKey: CoordKey | null;
      }[];
    }
  | { readonly kind: 'dead-end' }
  | { readonly kind: 'void' };

export type StealthDestination = {
  readonly dest: TilePos;
  /** Cards entered along this shortest white-space shortcut (excluding the starting card unless re-entered). */
  readonly enteredCardKeys: readonly CoordKey[];
};

export const tilePosKey = (pos: TilePos): string => `${pos.cardKey}:${pos.worldEdge}:${pos.portal}`;

export const tilePosEqual = (a: TilePos, b: TilePos): boolean =>
  a.cardKey === b.cardKey && a.worldEdge === b.worldEdge && a.portal === b.portal;

export const flipFacing = (facing: Facing): Facing => (facing === 'in' ? 'out' : 'in');

export const getWorldTileType = (
  placed: PlacedCard,
  cardsById: Readonly<Record<number, CardDef>>,
  worldEdge: EdgeIdx,
): TileType => {
  const card = cardsById[placed.cardId]!;
  return card.tiles[worldToLocalEdge(worldEdge, placed.rotation)];
};

export const hasOuterPortal = (tileType: TileType): boolean =>
  tileType === 'east' || tileType === 'west' || tileType === 'fork';

export const getSectorPortals = (tileType: TileType): readonly Portal[] => {
  switch (tileType) {
    case 'wall':
      return [];
    case 'loop':
      return ['ccw', 'cw'];
    case 'west':
      return ['outer', 'ccw'];
    case 'east':
      return ['outer', 'cw'];
    case 'fork':
      return ['outer', 'ccw', 'cw'];
    default: {
      const exhaustive: never = tileType;
      return exhaustive;
    }
  }
};

export const getCardTiles = (
  placed: PlacedCard,
  cardsById: Readonly<Record<number, CardDef>>,
): TilePos[] => {
  const key = coordKey(placed.coord);
  const result: TilePos[] = [];
  for (const worldEdge of ALL_EDGES) {
    const tileType = getWorldTileType(placed, cardsById, worldEdge);
    for (const portal of getSectorPortals(tileType)) {
      result.push({ cardKey: key, worldEdge, portal });
    }
  }
  return result;
};

export const getAllBoardTiles = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
): TilePos[] => {
  const result: TilePos[] = [];
  for (const placed of Object.values(board)) {
    result.push(...getCardTiles(placed, cardsById));
  }
  return result;
};

export const isValidTilePos = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
  pos: TilePos,
): boolean => {
  const placed = board[pos.cardKey];
  if (!placed) return false;
  const tileType = getWorldTileType(placed, cardsById, pos.worldEdge);
  return getSectorPortals(tileType).includes(pos.portal);
};

const resolveOuterNeighbors = (
  coord: HexCoord,
  worldEdge: EdgeIdx,
  playmatRadius: number | null,
): readonly { readonly coord: HexCoord; readonly targetEdge: EdgeIdx }[] => {
  if (playmatRadius !== null) {
    const rim = getPlaymatRimExit(coord, worldEdge, playmatRadius);
    if (rim) {
      if (rim.kind === 'nexus-warp') {
        return [
          { coord: rim.targets[0].coord, targetEdge: rim.targets[0].edge },
          { coord: rim.targets[1].coord, targetEdge: rim.targets[1].edge },
        ];
      }
      return [{ coord: rim.targetCoord, targetEdge: rim.targetEdge }];
    }
  }
  return [
    {
      coord: neighborCoord(coord, worldEdge),
      targetEdge: oppositeEdge(worldEdge),
    },
  ];
};

/**
 * Computes the exact forward step outcome for an explorer on a gray stepping-stone tile.
 */
export const stepExplorer = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
  explorer: ExplorerState,
  playmatRadius: number | null = null,
): StepOutcome => {
  const { pos, facing } = explorer;
  const placed = board[pos.cardKey];
  if (!placed) {
    return { kind: 'void' };
  }

  const tileType = getWorldTileType(placed, cardsById, pos.worldEdge);

  if (facing === 'out') {
    if (pos.portal === 'outer') {
      const targets = resolveOuterNeighbors(placed.coord, pos.worldEdge, playmatRadius);
      if (targets.length === 1) {
        const resolved = targets[0]!;
        const nextKey = coordKey(resolved.coord);
        const neighbor = board[nextKey];
        if (!neighbor) {
          return { kind: 'void' };
        }
        const neighborType = getWorldTileType(neighbor, cardsById, resolved.targetEdge);
        if (!hasOuterPortal(neighborType)) {
          return { kind: 'dead-end' };
        }
        return {
          kind: 'move',
          next: {
            pos: { cardKey: nextKey, worldEdge: resolved.targetEdge, portal: 'outer' },
            facing: 'in',
          },
          enteredCardKey: nextKey,
        };
      }

      // 3-way corner nexus on Infinite Play Mat: check both matching-color sibling corners (ccw & cw)
      const branchNames: readonly Portal[] = ['ccw', 'cw'];
      const openOptions: Array<{
        readonly branch: Portal;
        readonly next: ExplorerState;
        readonly enteredCardKey: CoordKey;
      }> = [];
      let hasVoid = false;

      for (let i = 0; i < targets.length; i++) {
        const resolved = targets[i]!;
        const nextKey = coordKey(resolved.coord);
        const neighbor = board[nextKey];
        if (!neighbor) {
          hasVoid = true;
          continue;
        }
        const neighborType = getWorldTileType(neighbor, cardsById, resolved.targetEdge);
        if (hasOuterPortal(neighborType)) {
          openOptions.push({
            branch: branchNames[i]!,
            next: {
              pos: { cardKey: nextKey, worldEdge: resolved.targetEdge, portal: 'outer' },
              facing: 'in',
            },
            enteredCardKey: nextKey,
          });
        }
      }

      if (openOptions.length === 2) {
        return { kind: 'choice', options: openOptions };
      }
      if (openOptions.length === 1) {
        const only = openOptions[0]!;
        return { kind: 'move', next: only.next, enteredCardKey: only.enteredCardKey };
      }
      return hasVoid ? { kind: 'void' } : { kind: 'dead-end' };
    }

    if (pos.portal === 'ccw') {
      const prevEdge = ccwEdge(pos.worldEdge);
      return {
        kind: 'move',
        next: {
          pos: { cardKey: pos.cardKey, worldEdge: prevEdge, portal: 'cw' },
          facing: 'in',
        },
        enteredCardKey: null,
      };
    }

    // portal === 'cw'
    const nextEdge = cwEdge(pos.worldEdge);
    return {
      kind: 'move',
      next: {
        pos: { cardKey: pos.cardKey, worldEdge: nextEdge, portal: 'ccw' },
        facing: 'in',
      },
      enteredCardKey: null,
    };
  }

  // facing === 'in': move across sector interior to the other portal(s)
  const others = getSectorPortals(tileType).filter((p) => p !== pos.portal);
  if (others.length === 1) {
    return {
      kind: 'move',
      next: {
        pos: { cardKey: pos.cardKey, worldEdge: pos.worldEdge, portal: others[0]! },
        facing: 'out',
      },
      enteredCardKey: null,
    };
  }

  if (others.length === 2) {
    return {
      kind: 'choice',
      options: others.map((branch) => ({
        branch,
        next: {
          pos: { cardKey: pos.cardKey, worldEdge: pos.worldEdge, portal: branch },
          facing: 'out',
        },
        enteredCardKey: null,
      })),
    };
  }

  return { kind: 'dead-end' };
};

export const getPathConnectedNeighbors = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
  key: CoordKey,
  playmatRadius: number | null = null,
): CoordKey[] => {
  const placed = board[key];
  if (!placed) return [];

  const connected: CoordKey[] = [];
  for (const edge of ALL_EDGES) {
    const myType = getWorldTileType(placed, cardsById, edge);
    if (!hasOuterPortal(myType)) continue;

    for (const resolved of resolveOuterNeighbors(placed.coord, edge, playmatRadius)) {
      const nKey = coordKey(resolved.coord);
      const neighbor = board[nKey];
      if (!neighbor) continue;

      const nType = getWorldTileType(neighbor, cardsById, resolved.targetEdge);
      if (hasOuterPortal(nType) && !connected.includes(nKey)) {
        connected.push(nKey);
      }
    }
  }
  return connected;
};

/**
 * Fast zero-allocation check: does `cardId` placed at `coord` with `rotation` connect
 * by path to at least one neighboring card on `board` (ignoring optional `excludedKey`)?
 */
export const hasAnyPathConnectionAt = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
  cardId: number,
  coord: HexCoord,
  rotation: EdgeIdx,
  excludedKey?: CoordKey,
  override?: { readonly key: CoordKey; readonly cardId: number; readonly rotation: EdgeIdx },
  playmatRadius: number | null = null,
): boolean => {
  const card = cardsById[cardId]!;
  for (const edge of ALL_EDGES) {
    const myType = card.tiles[worldToLocalEdge(edge, rotation)];
    if (!hasOuterPortal(myType)) continue;

    for (const resolved of resolveOuterNeighbors(coord, edge, playmatRadius)) {
      const nKey = coordKey(resolved.coord);
      if (nKey === excludedKey) continue;

      let nCardId: number;
      let nRot: EdgeIdx;
      if (override && nKey === override.key) {
        nCardId = override.cardId;
        nRot = override.rotation;
      } else {
        const neighbor = board[nKey];
        if (!neighbor) continue;
        nCardId = neighbor.cardId;
        nRot = neighbor.rotation;
      }

      const nType = cardsById[nCardId]!.tiles[worldToLocalEdge(resolved.targetEdge, nRot)];
      if (hasOuterPortal(nType)) {
        return true;
      }
    }
  }
  return false;
};

export const getBoardCoordKeys = (board: Readonly<Record<CoordKey, PlacedCard>>): CoordKey[] =>
  Object.values(board).map((placed) => coordKey(placed.coord));

export const isBoardConnectivityValid = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
  touchedKeys: readonly CoordKey[],
  mode: RulesetConfig['connectivityMode'],
  playmatRadius: number | null = null,
): boolean => {
  const allKeys = getBoardCoordKeys(board);
  if (allKeys.length <= 1) return true;

  if (mode === 'touched-only') {
    for (const key of touchedKeys) {
      if (!board[key]) continue;
      if (getPathConnectedNeighbors(board, cardsById, key, playmatRadius).length === 0) {
        return false;
      }
    }
    return true;
  }

  if (mode === 'all-cards') {
    // Only the touched keys and their direct neighbors could have had their connection count drop.
    const checkSet = new Set<CoordKey>();
    for (const key of touchedKeys) {
      if (board[key]) checkSet.add(key);
      const base = parseCoordKey(key);
      for (const edge of ALL_EDGES) {
        for (const resolved of resolveOuterNeighbors(base, edge, playmatRadius)) {
          const nKey = coordKey(resolved.coord);
          if (board[nKey]) checkSet.add(nKey);
        }
      }
    }
    const targets = checkSet.size > 0 ? checkSet : allKeys;
    for (const key of targets) {
      if (getPathConnectedNeighbors(board, cardsById, key, playmatRadius).length === 0) {
        return false;
      }
    }
    return true;
  }

  // single-component
  const visited = new Set<CoordKey>();
  const queue: CoordKey[] = [allKeys[0]!];
  visited.add(allKeys[0]!);
  while (queue.length > 0) {
    const curr = queue.shift()!;
    for (const next of getPathConnectedNeighbors(board, cardsById, curr, playmatRadius)) {
      if (!visited.has(next)) {
        visited.add(next);
        queue.push(next);
      }
    }
  }
  return visited.size === allKeys.length;
};

/**
 * Returns candidate coordinates where a new card may legally be placed:
 * - Empty board: `[(0, 0)]`
 * - Standard mode: empty hexes adjacent to at least one existing card (respecting optional `boardRadiusLimit`)
 * - Skyscraper mode: if `boardRadiusLimit` is set and no empty hex within radius remains,
 *   returns uninhabited board card coordinates where cards can be stacked.
 */
export const getCandidatePlacementCoords = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  inhabitedKeys: ReadonlySet<CoordKey>,
  boardRadiusLimit: number | null,
): { readonly coords: HexCoord[]; readonly isSkyscraper: boolean } => {
  const placedList = Object.values(board);
  if (placedList.length === 0) {
    return { coords: [{ q: 0, r: 0 }], isSkyscraper: false };
  }

  const origin: HexCoord = { q: 0, r: 0 };
  const candidateMap = new Map<CoordKey, HexCoord>();

  for (const placed of placedList) {
    for (const edge of ALL_EDGES) {
      const nCoord = neighborCoord(placed.coord, edge);
      if (boardRadiusLimit !== null && hexDistance(origin, nCoord) > boardRadiusLimit) {
        continue;
      }
      const key = coordKey(nCoord);
      if (!board[key]) {
        candidateMap.set(key, nCoord);
      }
    }
  }

  if (candidateMap.size > 0) {
    return { coords: Array.from(candidateMap.values()), isSkyscraper: false };
  }

  if (boardRadiusLimit !== null) {
    // Check if any empty space within radius exists at all (e.g. after Armageddon micro-mazes)
    const emptyInBounds = getCoordsWithinRadius(boardRadiusLimit).filter(
      (c) => !board[coordKey(c)],
    );
    if (emptyInBounds.length > 0) {
      return { coords: emptyInBounds, isSkyscraper: false };
    }

    // No empty void left within board bounds -> Skyscraper mode!
    const stackable = placedList
      .filter((p) => !inhabitedKeys.has(coordKey(p.coord)))
      .map((p) => p.coord);
    return { coords: stackable, isSkyscraper: true };
  }

  return { coords: [], isSkyscraper: false };
};

type WhiteNode = {
  readonly cardKey: CoordKey;
  readonly worldEdge: EdgeIdx;
};

const whiteNodeKey = (w: WhiteNode): string => `${w.cardKey}:${w.worldEdge}`;
const hasWhiteRegion = (t: TileType): boolean => t !== 'fork';
const whiteTouchesOuter = (t: TileType): boolean => t === 'wall' || t === 'loop';
const whiteTouchesCcw = (t: TileType): boolean => t === 'wall' || t === 'east';
const whiteTouchesCw = (t: TileType): boolean => t === 'wall' || t === 'west';

export type StealthShortcutOptions = {
  /** Whether a single STEALTH shortcut may cross through the same card more than once (default true). */
  readonly allowRevisitCard?: boolean;
};

/**
 * Computes all valid STEALTH shortcuts through unmarked white space adjacent to `startPos`.
 */
export const getStealthShortcuts = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
  startPos: TilePos,
  options: StealthShortcutOptions = {},
): StealthDestination[] => {
  const allowRevisitCard = options.allowRevisitCard ?? true;
  const startPlaced = board[startPos.cardKey];
  if (!startPlaced) return [];

  const startType = getWorldTileType(startPlaced, cardsById, startPos.worldEdge);
  const initialWhites: Array<{ node: WhiteNode; entered: CoordKey[] }> = [];

  // 1. White region in the explorer's own sector (for loop, west, east)
  if (hasWhiteRegion(startType)) {
    initialWhites.push({
      node: { cardKey: startPos.cardKey, worldEdge: startPos.worldEdge },
      entered: [],
    });
  }

  // 2. White region directly across the outer edge if explorer stands on an 'outer' portal
  if (startPos.portal === 'outer') {
    const nKey = coordKey(neighborCoord(startPlaced.coord, startPos.worldEdge));
    const neighbor = board[nKey];
    if (neighbor) {
      const opp = oppositeEdge(startPos.worldEdge);
      const nType = getWorldTileType(neighbor, cardsById, opp);
      if (whiteTouchesOuter(nType)) {
        initialWhites.push({
          node: { cardKey: nKey, worldEdge: opp },
          entered: [nKey],
        });
      }
    }
  }

  const visitedWhite = new Set<string>();
  const queue: Array<{ node: WhiteNode; entered: CoordKey[] }> = [];
  for (const item of initialWhites) {
    const wk = whiteNodeKey(item.node);
    if (!visitedWhite.has(wk)) {
      visitedWhite.add(wk);
      queue.push(item);
    }
  }

  const destMap = new Map<string, StealthDestination>();
  const recordDest = (dest: TilePos, entered: readonly CoordKey[]): void => {
    if (tilePosEqual(dest, startPos)) return;
    const dk = tilePosKey(dest);
    if (!destMap.has(dk)) {
      destMap.set(dk, { dest, enteredCardKeys: entered });
    }
  };

  while (queue.length > 0) {
    const { node, entered } = queue.shift()!;
    const placed = board[node.cardKey]!;
    const t = getWorldTileType(placed, cardsById, node.worldEdge);

    // Adjacent gray tiles in THIS sector
    for (const portal of getSectorPortals(t)) {
      recordDest({ cardKey: node.cardKey, worldEdge: node.worldEdge, portal }, entered);
    }

    // Radial neighbors within same card
    if (whiteTouchesCcw(t)) {
      const prev = ccwEdge(node.worldEdge);
      const prevType = getWorldTileType(placed, cardsById, prev);
      if (whiteTouchesCw(prevType)) {
        const nextNode: WhiteNode = { cardKey: node.cardKey, worldEdge: prev };
        const wk = whiteNodeKey(nextNode);
        if (!visitedWhite.has(wk)) {
          visitedWhite.add(wk);
          queue.push({ node: nextNode, entered });
        }
      }
    }

    if (whiteTouchesCw(t)) {
      const next = cwEdge(node.worldEdge);
      const nextType = getWorldTileType(placed, cardsById, next);
      if (whiteTouchesCcw(nextType)) {
        const nextNode: WhiteNode = { cardKey: node.cardKey, worldEdge: next };
        const wk = whiteNodeKey(nextNode);
        if (!visitedWhite.has(wk)) {
          visitedWhite.add(wk);
          queue.push({ node: nextNode, entered });
        }
      }
    }

    // Cross outer edge to neighboring card
    if (whiteTouchesOuter(t)) {
      const nKey = coordKey(neighborCoord(placed.coord, node.worldEdge));
      const neighbor = board[nKey];
      if (neighbor) {
        const isRevisit =
          !allowRevisitCard && (nKey === startPos.cardKey || entered.includes(nKey));
        if (!isRevisit) {
          const opp = oppositeEdge(node.worldEdge);
          const nType = getWorldTileType(neighbor, cardsById, opp);
          const nextEntered = entered[entered.length - 1] === nKey ? entered : [...entered, nKey];
          if (whiteTouchesOuter(nType)) {
            const nextNode: WhiteNode = { cardKey: nKey, worldEdge: opp };
            const wk = whiteNodeKey(nextNode);
            if (!visitedWhite.has(wk)) {
              visitedWhite.add(wk);
              queue.push({ node: nextNode, entered: nextEntered });
            }
          } else if (hasOuterPortal(nType)) {
            recordDest({ cardKey: nKey, worldEdge: opp, portal: 'outer' }, nextEntered);
          }
        }
      }
    }
  }

  return Array.from(destMap.values());
};

/**
 * Pure card-local SVG anchor coordinates & rotation angle (degrees, 0 = pointing right)
 * for rendering an explorer token directly on its gray stepping-stone tile.
 */
export const getTileVisualAnchor = (
  worldEdge: EdgeIdx,
  portal: Portal,
  facing: Facing,
  innerRadius: number,
): { readonly x: number; readonly y: number; readonly angleDeg: number } => {
  const sectorDeg = -90 + worldEdge * 60;
  let posDeg = sectorDeg;
  let dist = innerRadius * 0.72;
  let outDeg = sectorDeg;

  if (portal === 'outer') {
    posDeg = sectorDeg;
    dist = innerRadius * 0.72;
    outDeg = sectorDeg;
  } else if (portal === 'ccw') {
    posDeg = sectorDeg - 19;
    dist = innerRadius * 0.56;
    outDeg = sectorDeg - 120;
  } else {
    posDeg = sectorDeg + 19;
    dist = innerRadius * 0.56;
    outDeg = sectorDeg + 120;
  }

  const rad = (posDeg * Math.PI) / 180;
  const angleDeg = facing === 'out' ? outDeg : (outDeg + 180) % 360;
  return {
    x: Math.cos(rad) * dist,
    y: Math.sin(rad) * dist,
    angleDeg,
  };
};
