// import

import { defineHex, Direction, Grid, hexToOffset, Orientation } from 'honeycomb-grid';
import type { Chip, ChipLoop, ChipLoopInc, Spin } from './chipLoopRegistry';
import { edges, edgeToDir, flipEdge, HEX_JOINTS, joints, jointToDirs, type Edge, type EdgeType, type Joint, type LayoutCardSelect, type LayoutTileSelect, type MazeSelect } from 'db';
import { unseeded } from 'utils/random';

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
};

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

  getEntryTiles() {
    return [...this.tiles].filter(tile => tile.edgeType === 'entry');
  }

  getExitTiles() {
    return [...this.tiles].filter(tile => tile.edgeType === 'exit');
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

  edgeType?: EdgeType;
  paths = new Map<Edge, MazePath>();
  entryPath?: MazePath;
  exitPath?: MazePath;

  id?: number;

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

    card.tiles.add(hex);

    return hex;
  }

  initialize() {
    const edgeMod = getMazeTileDir(this) === Direction.N ? 0 : 1;

    for (const [i, edge] of edges.entries()) {
      if (i % 2 !== edgeMod) continue;

      const neighbor = this.grid.neighborOf(this, edgeToDir(edge), { allowOutside: false });
      const edgeType = this.card.layoutCard[`edge_${edge}`];
      if (!neighbor && !edgeType) continue;

      // reuse the path if it exists on neighbor tile
      const flipPath = neighbor?.paths.get(flipEdge(edge));

      if (flipPath) {
        this.paths.set(edge, flipPath);
        continue;
      }

      // create a new path if it doesn't exist
      const path = new MazePath(this, edge, neighbor ?? edgeType!);
      this.paths.set(edge, path);

      // store special edge and path
      this.edgeType ??= neighbor ? undefined : edgeType ?? undefined;
      switch (edgeType) {
        case 'entry':
          this.entryPath = path;
          break;
        case 'exit':
          this.exitPath = path;
          break;
      }
    }
  }

  getUnvisitedPaths() {
    return [...this.paths.values()].filter(path => path.status === undefined);
  }
}

export class MazePath {
  tile1: MazeTileHex;
  edge1: Edge;

  tile2?: MazeTileHex;
  edge2?: Edge;

  status: 'path' | 'wall' | undefined;
  type: EdgeType | undefined;

  id?: number;

  constructor(
    tile1: MazeTileHex,
    edge1: Edge,
    tile2OrType: MazeTileHex | EdgeType,
  ) {
    const [tile2, type] = tile2OrType instanceof MazeTileHex
      ? [tile2OrType, undefined]
      : [undefined, tile2OrType];

    if (tile1 && tile2 && tile1 === tile2) {
      throw new Error('Tiles must be different');
    }

    this.tile1 = tile1;
    this.edge1 = edge1;
    this.tile2 = tile2;
    this.edge2 = flipEdge(edge1);
    this.type = type;
  }

  getTiles() {
    return [this.tile1, this.tile2];
  }

  getOther(tile?: MazeTileHex): MazeTileHex | undefined {
    if (tile === this.tile1) return this.tile2;
    if (tile === this.tile2) return this.tile1;
    throw new Error('Tile not part of this path');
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

    tileGrid.forEach((tile) => {
      tile.initialize();
    });

    return tileGrid;
  }

  constructor() {
    super(MazeTileHex);
  }

  getEntryTiles() {
    return this.toArray().filter(tile => tile.edgeType === 'entry');
  }

  getExitTiles() {
    return this.toArray().filter(tile => tile.edgeType === 'exit');
  }

  getPaths() {
    const visited: Set<MazePath> = new Set();

    for (const tile of this.toArray()) {
      for (const path of tile.paths.values()) {
        if (path.status !== 'path') continue;
        visited.add(path);
      }
    }

    return [...visited];
  }
}

export class MazeWalker {
  readonly grid: MazeTileGrid;
  trace: Array<MazeTileHex | undefined> = [];
  exits = new Map<MazeTileHex, number>();

  constructor(grid: MazeTileGrid) {
    this.grid = grid;
  }

  getCurrent() {
    return this.trace.at(-1);
  }

  make() {
    this.start();
    while (this.walk()) {
      continue;
    }
    this.end();
  }

  resetMaze() {
    this.grid.forEach((tile) => {
      tile.paths.forEach((path) => {
        path.status = undefined;
      });
    });

    this.exits.clear();
    this.trace = [];
  }

  private start(): void {
    const entryTiles = this.grid.getEntryTiles();
    this.trace.push(unseeded.ensureItem([...entryTiles]));
    const curr = this.getCurrent();

    // mark selected entry and block others
    for (const entry of entryTiles) {
      const entryPath = entry.entryPath!;
      entryPath.status = entry === curr ? 'path' : 'wall';
    }
  }

  private walk(): boolean {
    if (!this.getCurrent()) {
      this.markExit();
    }

    return this.stepForward() || this.stepBack();
  }

  private stepForward(): boolean {
    // pick a random possible path
    const paths = this.getCurrent()?.getUnvisitedPaths();
    if (!paths) return false;
    const path = unseeded.item(paths);
    if (!path) return false;

    // advance to the next tile
    path.status = 'path';
    this.trace.push(path.getOther(this.getCurrent()));

    return true;
  }

  private stepBack(): boolean {
    // backtrack until we find a tile with unvisited paths...
    for (let i = this.trace.length - 1; i >= 0; i--) {
      const tile = this.trace[i];
      if (!tile) continue;

      if (tile.getUnvisitedPaths().length > 0) {
        this.trace.splice(i + 1);
        return true;
      }
    }

    // or until we reach the start tile
    return false;
  }

  private markExit(): void {
    // record this exit
    this.trace.pop();
    const curr = this.getCurrent()!;
    this.exits.set(curr, this.trace.length);

    // block other exits on this card
    const exitPath = curr.exitPath!;
    for (const exitTile of curr.card.getExitTiles()) {
      const otherExitPath = exitTile.exitPath!;

      if (exitPath !== otherExitPath) {
        otherExitPath.status = 'wall';
      }
    }
  }

  private end(): void {
    // sorts exits by distance, longest first
    const [exit, ...others] = [...this.exits.entries()]
      .sort((a, b) => b[1] - a[1]);

    // closes shorter exit paths
    for (const [other] of others) {
      const otherPath = other.exitPath!;
      otherPath.status = 'wall';
    }
  }
}

// export

export const createMazeCardGrid = (
  maze: MazeSelect,
  layoutCards: LayoutCardSelect[],
) => {
  return MazeCardGrid.create(maze, layoutCards);
};

export const createMazeTileGrid = (
  cardGrid: MazeCardGrid,
  layoutTiles: LayoutTileSelect[],
) => {
  return MazeTileGrid.create(cardGrid, layoutTiles);
};
