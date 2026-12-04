// import

import { defineHex, Direction, Grid, Orientation } from 'honeycomb-grid';
import { toSpin, type Chip, type ChipLoop, type ChipLoopInc, type Spin } from './chipLoopRegistry';
import {
  edges,
  edgeToDir,
  flipEdge,
  HEX_JOINTS,
  joints,
  jointToDirs,
  type Edge,
  type EdgeType,
  type Joint,
  type LayoutCardSelect,
  type LayoutTileSelect,
  type MazeSelect,
} from 'db';
import { unseeded, type Random } from 'utils/random';
import {
  doesSegmentIntersectLogoCutout,
  isPointInLogoCutout,
  type CutoutPoint,
} from './logoCutout';
import { requireTileDirection } from './tileDirection';

// vars

const LocalLayoutHex = defineHex({ orientation: Orientation.FLAT });

const EDGE_QRS_DELTA: Record<Edge, readonly [number, number]> = {
  nn: [0, -1],
  ne: [1, -1],
  se: [1, 0],
  ss: [0, 1],
  sw: [-1, 1],
  nw: [-1, 0],
};

const getLocalTilePoint = (layoutTile: LayoutTileSelect): CutoutPoint => {
  const local = new LocalLayoutHex({
    q: layoutTile.qrs_q,
    r: layoutTile.qrs_r,
    s: layoutTile.qrs_s,
  });
  return [local.x, local.y];
};

const getLocalNeighborPoint = (layoutTile: LayoutTileSelect, edge: Edge): CutoutPoint => {
  const [dq, dr] = EDGE_QRS_DELTA[edge];
  const q = layoutTile.qrs_q + dq;
  const r = layoutTile.qrs_r + dr;
  const local = new LocalLayoutHex({ q, r, s: -q - r });
  return [local.x, local.y];
};

// fns

export const getMazeTileDir = (hex: MazeTileHex): Direction.N | Direction.S => {
  return requireTileDirection({
    offset: hex.offset,
    isPointy: hex.isPointy,
    q: hex.layoutTile.qrs_q,
    r: hex.layoutTile.qrs_r,
  });
};

// classes

export class MazeCardHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  #grid!: MazeCardGrid;
  #layoutCard!: LayoutCardSelect;

  readonly tiles = new Set<MazeTileHex>();
  readonly joints = new Map<Joint, Chip>();
  private chips?: { loop: ChipLoop; spin: Spin };
  #logoSpin: Spin = 0;

  id?: number;

  get logoSpin(): Spin {
    return this.#logoSpin;
  }

  get logoRotDeg(): number {
    return this.#logoSpin * 60;
  }

  setLogoSpin(spin: Spin): void {
    this.#logoSpin = spin;
  }

  get grid(): MazeCardGrid {
    return this.#grid;
  }

  get layoutCard(): LayoutCardSelect {
    return this.#layoutCard;
  }

  static create(grid: MazeCardGrid, layoutCard: LayoutCardSelect): MazeCardHex {
    const hex = new MazeCardHex({
      q: layoutCard.qrs_q,
      r: layoutCard.qrs_r,
      s: layoutCard.qrs_s,
    });

    hex.#grid = grid;
    hex.#layoutCard = layoutCard;

    return hex;
  }

  *genNeighbors(): Generator<MazeCardHex> {
    for (const edge of edges) {
      const dir = edgeToDir(edge);
      const neighbor = this.#grid.neighborOf(this, dir, { allowOutside: false });
      if (neighbor) yield neighbor;
    }
  }

  setChipLoop(loop: ChipLoop, spin: Spin): void {
    this.chips = { loop, spin };
  }

  resetChipLoop(): void {
    this.chips = undefined;
  }

  getChipAt(joint: Joint): Chip | undefined {
    if (this.chips) {
      const chipAt = toSpin(joints.indexOf(joint));

      return this.chips.loop.at((HEX_JOINTS + chipAt - this.chips.spin) % HEX_JOINTS);
    }

    return this.joints.get(joint);
  }

  private resolveChipAt(joint: Joint): Chip | undefined {
    const direct = this.getChipAt(joint);
    if (direct) return direct;

    for (const [dir, neighborJoint] of jointToDirs(joint)) {
      const found = this.#grid
        .neighborOf(this, dir, { allowOutside: false })
        ?.getChipAt(neighborJoint);
      if (found) return found;
    }

    return undefined;
  }

  getChipLoop(): ChipLoopInc {
    return [
      this.resolveChipAt(joints[0]),
      this.resolveChipAt(joints[1]),
      this.resolveChipAt(joints[2]),
      this.resolveChipAt(joints[3]),
      this.resolveChipAt(joints[4]),
      this.resolveChipAt(joints[5]),
    ];
  }

  resetChips(): void {
    this.chips = undefined;
    this.joints.clear();
  }

  getEntryTiles(): MazeTileHex[] {
    const entries: MazeTileHex[] = [];
    for (const tile of this.tiles) {
      if (tile.edgeType === 'entry') entries.push(tile);
    }
    return entries;
  }

  getExitTiles(): MazeTileHex[] {
    const exits: MazeTileHex[] = [];
    for (const tile of this.tiles) {
      if (tile.edgeType === 'exit') exits.push(tile);
    }
    return exits;
  }
}

export class MazeCardGrid extends Grid<MazeCardHex> {
  maze: MazeSelect;

  static create(maze: MazeSelect, layoutCards: readonly LayoutCardSelect[]): MazeCardGrid {
    const cardGrid = new MazeCardGrid(maze);

    cardGrid.setHexes(layoutCards.map((layoutCard) => MazeCardHex.create(cardGrid, layoutCard)));

    return cardGrid;
  }

  constructor(maze: MazeSelect) {
    super(MazeCardHex);
    this.maze = maze;
  }

  resetChips(): void {
    this.forEach((hex) => hex.resetChips());
  }
}

export class MazeTileHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  #grid!: MazeTileGrid;
  #card!: MazeCardHex;
  #layoutTile!: LayoutTileSelect;
  #direction!: Direction.N | Direction.S;
  #edgeType?: EdgeType;
  #entryPath?: MazePath;
  #exitPath?: MazePath;

  readonly paths = new Map<Edge, MazePath>();
  id?: number;

  get grid(): MazeTileGrid {
    return this.#grid;
  }

  get card(): MazeCardHex {
    return this.#card;
  }

  get layoutTile(): LayoutTileSelect {
    return this.#layoutTile;
  }

  get direction(): Direction.N | Direction.S {
    return this.#direction;
  }

  get edgeType(): EdgeType | undefined {
    return this.#edgeType;
  }

  get entryPath(): MazePath | undefined {
    return this.#entryPath;
  }

  get exitPath(): MazePath | undefined {
    return this.#exitPath;
  }

  static create(grid: MazeTileGrid, card: MazeCardHex, layoutTile: LayoutTileSelect): MazeTileHex {
    const mult = 24;
    const hex = new MazeTileHex({
      q: layoutTile.qrs_q + card.q * mult,
      r: layoutTile.qrs_r + card.r * mult,
      s: layoutTile.qrs_s + card.s * mult,
    });

    hex.#grid = grid;
    hex.#card = card;
    hex.#layoutTile = layoutTile;
    hex.#direction = getMazeTileDir(hex);

    card.tiles.add(hex);

    return hex;
  }

  initialize(): void {
    const edgeMod = this.#direction === Direction.N ? 0 : 1;

    const localPt = getLocalTilePoint(this.#layoutTile);

    for (const [i, edge] of edges.entries()) {
      // skip disabled edges based on tile direction
      if (i % 2 !== edgeMod) continue;

      // never allow an edge to enter or cross the card's rotated logo cutout
      // (must run before card-edge detection so cutout rims are never mistaken for entry/exit edges)
      if (
        doesSegmentIntersectLogoCutout(
          localPt,
          getLocalNeighborPoint(this.#layoutTile, edge),
          this.#card.logoRotDeg,
        )
      ) {
        continue;
      }

      // only draw paths to neighbors or to entry/exits
      const neighbor = this.getNeighbor(edgeToDir(edge));
      const maybeEdge = this.#card.layoutCard[`edge_${edge}`] ?? undefined;
      const isCardEdge = !neighbor || this.#card !== neighbor.#card;
      const edgeType = isCardEdge ? maybeEdge : undefined;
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
      this.#edgeType ??= neighbor ? undefined : edgeType;
      if (edgeType === 'entry') {
        this.#entryPath = path;
      } else if (edgeType === 'exit') {
        this.#exitPath = path;
      }
    }
  }

  getNeighbor(dir: Direction): MazeTileHex | undefined {
    return this.#grid.neighborOf(this, dir, { allowOutside: false });
  }
}

export class MazePath {
  readonly tile1: MazeTileHex;
  readonly edge1: Edge;

  readonly tile2?: MazeTileHex;
  readonly edge2?: Edge;

  readonly type: EdgeType | undefined;
  status: 'path' | 'wall' | undefined;

  id?: number;

  constructor(tile1: MazeTileHex, edge1: Edge, tile2OrType: MazeTileHex | EdgeType) {
    const [tile2, type] =
      tile2OrType instanceof MazeTileHex ? [tile2OrType, undefined] : [undefined, tile2OrType];

    if (tile1 && tile2 && tile1 === tile2) {
      throw new Error('Tiles must be different');
    }

    this.tile1 = tile1;
    this.edge1 = edge1;
    this.tile2 = tile2;
    this.edge2 = flipEdge(edge1);
    this.type = type;
  }

  getTiles(): [MazeTileHex, MazeTileHex | undefined] {
    return [this.tile1, this.tile2];
  }

  getOther(tile?: MazeTileHex): MazeTileHex | undefined {
    if (tile === this.tile1) return this.tile2;
    if (tile === this.tile2) return this.tile1;
    throw new Error('Tile not part of this path');
  }
}

export class MazeTileGrid extends Grid<MazeTileHex> {
  static create(cardGrid: MazeCardGrid, layoutTiles: readonly LayoutTileSelect[]): MazeTileGrid {
    const tileGrid = new MazeTileGrid();
    const localPointByTileId = new Map<number, CutoutPoint>();
    for (const layoutTile of layoutTiles) {
      localPointByTileId.set(layoutTile.id, getLocalTilePoint(layoutTile));
    }

    const hexes: MazeTileHex[] = [];
    for (const cardHex of cardGrid) {
      const rotDeg = cardHex.logoRotDeg;
      for (const layoutTile of layoutTiles) {
        const localPt = localPointByTileId.get(layoutTile.id)!;
        if (isPointInLogoCutout(localPt, rotDeg)) {
          continue;
        }
        hexes.push(MazeTileHex.create(tileGrid, cardHex, layoutTile));
      }
    }

    tileGrid.setHexes(hexes);

    for (const tile of tileGrid) {
      tile.initialize();
    }

    return tileGrid;
  }

  constructor() {
    super(MazeTileHex);
  }

  getEntryTiles(): MazeTileHex[] {
    const entries: MazeTileHex[] = [];
    for (const tile of this) {
      if (tile.edgeType === 'entry') entries.push(tile);
    }
    return entries;
  }

  getExitTiles(): MazeTileHex[] {
    const exits: MazeTileHex[] = [];
    for (const tile of this) {
      if (tile.edgeType === 'exit') exits.push(tile);
    }
    return exits;
  }

  getPaths(status: 'path' | 'wall' | undefined): MazePath[] {
    const visited = new Set<MazePath>();

    for (const tile of this) {
      for (const path of tile.paths.values()) {
        if (path.status === status) {
          visited.add(path);
        }
      }
    }

    return [...visited];
  }
}

export class MazeWalker {
  readonly grid: MazeTileGrid;
  private readonly rng: Random;
  private readonly trace: Array<MazeTileHex | undefined> = [];
  private readonly visited = new Set<MazeTileHex>();
  private readonly exits = new Map<MazeTileHex, number>();

  constructor(grid: MazeTileGrid, rng: Random = unseeded) {
    this.grid = grid;
    this.rng = rng;
  }

  getCurrent(): MazeTileHex | undefined {
    return this.trace.at(-1);
  }

  make(): void {
    this.start();
    while (this.walk()) continue;
    this.end();
  }

  resetMaze(): void {
    for (const tile of this.grid) {
      for (const path of tile.paths.values()) {
        path.status = undefined;
      }
    }

    this.exits.clear();
    this.visited.clear();
    this.trace.length = 0;
  }

  private start(): void {
    const entryTiles = this.grid.getEntryTiles();
    const curr = this.rng.ensureItem(entryTiles);
    this.trace.push(curr);

    // mark selected entry and block others
    for (const entry of entryTiles) {
      entry.entryPath!.status = entry === curr ? 'path' : 'wall';
    }
  }

  private walk(): boolean {
    const curr = this.getCurrent();

    if (curr) {
      this.visited.add(curr);
    } else {
      this.markExit();
    }

    return this.stepForward() || this.stepBack();
  }

  private stepForward(): boolean {
    const current = this.getCurrent()!;

    // Inline weighted pick (same-card neighbor weight 2, cross-card/exit weight 1)
    // to avoid per-step array and closure allocations over ~46k tiles.
    let totalWeight = 0;
    let count = 0;
    let p0: MazePath | undefined;
    let p1: MazePath | undefined;
    let p2: MazePath | undefined;
    let w0 = 0;
    let w1 = 0;

    for (const candidate of current.paths.values()) {
      if (candidate.status) continue;
      const other = candidate.getOther(current);
      if (other && this.visited.has(other)) continue;

      const weight = other?.card === current.card ? 2 : 1;
      totalWeight += weight;

      if (count === 0) {
        p0 = candidate;
        w0 = weight;
      } else if (count === 1) {
        p1 = candidate;
        w1 = weight;
      } else {
        p2 = candidate;
      }
      count++;
    }

    if (count === 0) return false;

    let chosen: MazePath;
    if (count === 1) {
      chosen = p0!;
    } else {
      let target = this.rng.random() * totalWeight;
      if ((target -= w0) < 0) {
        chosen = p0!;
      } else if (count === 2 || (target -= w1) < 0) {
        chosen = p1!;
      } else {
        chosen = p2!;
      }
    }

    chosen.status = 'path';
    this.trace.push(chosen.getOther(current));

    return true;
  }

  private hasUnvisitedPath(tile: MazeTileHex): boolean {
    for (const candidate of tile.paths.values()) {
      if (candidate.status) continue;
      const other = candidate.getOther(tile);
      if (!other || !this.visited.has(other)) return true;
    }
    return false;
  }

  private stepBack(): boolean {
    // backtrack until we find a tile with unvisited paths...
    for (let i = this.trace.length - 1; i >= 0; i--) {
      const tile = this.trace[i]!;

      for (const candidate of tile.paths.values()) {
        if (!candidate.status) {
          const other = candidate.getOther(tile);
          if (other && this.visited.has(other)) {
            candidate.status = 'wall';
          }
        }
      }

      if (this.hasUnvisitedPath(tile)) {
        this.trace.length = i + 1;
        return true;
      }
    }

    // or until we reach the start tile
    return false;
  }

  getUnvisitedPathsOf(tile: MazeTileHex): MazePath[] {
    const unvisited: MazePath[] = [];
    for (const candidate of tile.paths.values()) {
      if (candidate.status) continue;
      const other = candidate.getOther(tile);
      if (!other || !this.visited.has(other)) {
        unvisited.push(candidate);
      }
    }
    return unvisited;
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
    const [, ...others] = [...this.exits.entries()].toSorted((a, b) => b[1] - a[1]);

    // closes shorter exit paths
    for (const [other] of others) {
      other.exitPath!.status = 'wall';
      this.exits.delete(other);
    }
  }
}

// export

export const createMazeCardGrid = (
  maze: MazeSelect,
  layoutCards: readonly LayoutCardSelect[],
): MazeCardGrid => {
  return MazeCardGrid.create(maze, layoutCards);
};

export const createMazeTileGrid = (
  cardGrid: MazeCardGrid,
  layoutTiles: readonly LayoutTileSelect[],
): MazeTileGrid => {
  return MazeTileGrid.create(cardGrid, layoutTiles);
};
