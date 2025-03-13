// import

import { defineHex, Direction, Grid, hexToOffset, Orientation } from 'honeycomb-grid';
import type { Chip, ChipLoop, ChipLoopInc, Spin } from './chipLoopRegistry';
import { edges, edgeToDir, HEX_JOINTS, joints, jointToDirs, type Edge, type EdgeType, type Joint, type LayoutCardSelect, type LayoutTileSelect, type MazeSelect } from 'db';
import { randomItem } from 'utils/rambo';

// fns

const getMazeTileDir = (hex: MazeTileHex): Direction.N | Direction.S => {
  const { col: x, row: y } = hexToOffset({
    offset: hex.offset,
    isPointy: hex.isPointy,
    q: hex.layoutTile.qrs_q,
    r: hex.layoutTile.qrs_r,
  });
  const xMod = (x + 222_222_222) % 2;
  const yMod = (y + 333_333_333) % 3;

  if (xMod === 0) {
    switch (yMod) {
      case 1: return Direction.S;
      case 2: return Direction.N;
      default: throw new Error('Impossible tile');
    }
  } else {
    switch (yMod) {
      case 0: return Direction.N;
      case 2: return Direction.S;
      default: throw new Error('Impossible tile');
    }
  }
}

// classes

export class MazeCardHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  grid!: MazeCardGrid;
  layoutCard!: LayoutCardSelect;
  id?: number;

  joints = new Map<Joint, Chip>();
  chips?: { loop: ChipLoop; spin: Spin };

  tiles = new Set<MazeTileHex>();

  static create(
    grid: MazeCardGrid,
    layoutCard: LayoutCardSelect,
  ) {
    const hex = new MazeCardHex({
      q: layoutCard.qrs_q,
      r: layoutCard.qrs_r,
      s: layoutCard.qrs_s,
    });

    hex.grid = grid;
    hex.layoutCard = layoutCard;

    return hex;
  }

  getChipAt(joint: Joint): Chip | undefined {
    if (this.chips) {
      const chipAt = joints.indexOf(joint) as Spin;

      return this.chips.loop.at(
        (HEX_JOINTS + chipAt - this.chips.spin) % HEX_JOINTS,
      );
    }

    return this.joints.get(joint);
  }

  setChipLoop(loop: ChipLoop, spin: Spin): void {
    this.chips = { loop, spin };
  }

  getChipLoop(): ChipLoopInc {
    return joints.map((joint): Chip | undefined => {
      if (this.getChipAt(joint)) {
        return this.getChipAt(joint);
      }

      for (const [dir, j] of jointToDirs(joint)) {
        const found = this.grid
          .neighborOf(this, dir, { allowOutside: false })
          ?.getChipAt(j);
        if (!found) continue;

        this.joints.set(joint, found);
        break;
      }

      return this.getChipAt(joint);
    }) as ChipLoopInc;
  }

  resetChips() {
    this.chips = undefined;
    this.joints.clear();
  }
}

export class MazeCardGrid extends Grid<MazeCardHex> {
  maze: MazeSelect;

  static create(
    maze: MazeSelect,
    layoutCards: LayoutCardSelect[],
  ): MazeCardGrid {
    const cardGrid = new MazeCardGrid(maze);
  
    cardGrid.setHexes(
      layoutCards.map(layoutCard => MazeCardHex.create(cardGrid, layoutCard)),
    );
  
    return cardGrid;
  }

  constructor(maze: MazeSelect) {
    super(MazeCardHex);
    this.maze = maze;
  }

  resetChips() {
    this.forEach(hex => hex.resetChips());
  }
}

export class MazeTileHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  grid!: MazeTileGrid;
  card!: MazeCardHex;
  layoutTile!: LayoutTileSelect;

  edges = new Map<Edge, EdgeType | null>();
  edgeDir!: Direction.N | Direction.S;
  edgeType?: EdgeType;

  static create(
    grid: MazeTileGrid,
    card: MazeCardHex,
    layoutTile: LayoutTileSelect,
  ) {
    const mult = 24;
    const hex = new MazeTileHex({
      q: layoutTile.qrs_q + (card.q * mult),
      r: layoutTile.qrs_r + (card.r * mult),
      s: layoutTile.qrs_s + (card.s * mult),
    });
    hex.grid = grid;
    hex.card = card;
    hex.layoutTile = layoutTile;

    hex.edgeDir = getMazeTileDir(hex);
    const edgeMod = hex.edgeDir === Direction.N ? 0 : 1;

    for (const [i, edge] of edges.entries()) {
      if (i % 2 !== edgeMod) continue;

      const edgeType = card.layoutCard[`edge_${edge}`];
      const neighbor = grid.neighborOf(hex, edgeToDir(edge), {allowOutside: false});

      if (edgeType && !neighbor) {
        hex.edges.set(edge, edgeType);
        hex.edgeType = edgeType;
      } else {
        hex.edges.set(edge, null);
      }
    }

    card.tiles.add(hex);

    return hex;
  }
}

export class MazePath {
  tile1: MazeTileHex;
  tile2: MazeTileHex | null;
  status: 'path' | 'wall' | undefined;

  constructor(tile1: MazeTileHex, tile2: MazeTileHex | null) {
    if (!tile1 && !tile2) {
      throw new Error('At least one tile must be defined');
    }
    if (tile1 && tile2 && tile1 === tile2) {
      throw new Error('Tiles must be different');
    }

    this.tile1 = tile1;
    this.tile2 = tile2;
  }

  get tiles() {
    return [this.tile1, this.tile2];
  }
}

export class MazeTileGrid extends Grid<MazeTileHex> {
  static create(
    cardGrid: MazeCardGrid,
    layoutTiles: LayoutTileSelect[],
  ): MazeTileGrid {
    const tileGrid = new MazeTileGrid();

    tileGrid.setHexes(cardGrid.toArray().flatMap((cardHex) => {
      return layoutTiles.map((layoutTile) => {
        return MazeTileHex.create(tileGrid, cardHex, layoutTile);
      });
    }));
  
    return tileGrid;
  }

  constructor() {
    super(MazeTileHex);
  }

  get entryTiles() {
    return this.filter(tile => tile.edgeType === 'entry');
  }

  get exitTiles() {
    return this.filter(tile => tile.edgeType === 'exit');
  }
}

export class MazeWalker {
  readonly grid: MazeTileGrid;
  trace: MazeTileHex[] = [];
  exits = new Map<MazeTileHex, number>();

  constructor(grid: MazeTileGrid) {
    this.grid = grid;
  }

  get current() {
    return this.trace.at(-1);
  }

  get previous() {
    return this.trace.at(-2);
  }

  make() {
    this.start();
    while (this.walk()) {
      continue;
    }
    this.end();
  }

  private start() {
    const entryTiles = this.grid.entryTiles;
    this.trace.push(randomItem([...entryTiles]));
    const curr = this.current;

    for (const entry of entryTiles) {
      for (const [edge, type] of entry.edges.entries()) {
        if (entry === curr && type === 'entry') {
          // set active
        } else {
          // set inactive
        }
      }
    }

    // mark the path
  }

  private walk(): boolean {
    return false;
  }

  private end() {}
}

// export

export const createMazeCardGrid = (
  maze: MazeSelect,
  layoutCards: LayoutCardSelect[],
) => {
  return MazeCardGrid.create(maze, layoutCards);
}

export const createMazeTileGrid = (
  cardGrid: MazeCardGrid,
  layoutTiles: LayoutTileSelect[],
) => {
  return MazeTileGrid.create(cardGrid, layoutTiles);
}
