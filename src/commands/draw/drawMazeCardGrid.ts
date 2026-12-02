// import

import {
  edges,
  edgeToDir,
  flipEdge,
  type Edge,
  type LayoutTileSelect,
  type MazeCardSelect,
  type MazePathSelect,
  type MazeTileSelect,
} from 'db';
import { defineHex, Direction, Grid, Orientation } from 'honeycomb-grid';
import { requireTileDirection } from 'maze/tileDirection';
import type { MazeChipLoop } from 'model/packCardData';

// class

export class MazeDrawHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  #grid!: MazeDrawGrid;
  #mazeTile!: MazeTileSelect;
  #layoutTile!: LayoutTileSelect;
  #direction!: Direction.N | Direction.S;

  readonly paths = new Map<Edge, MazeDrawPath>();

  get grid(): MazeDrawGrid {
    return this.#grid;
  }

  get mazeTile(): MazeTileSelect {
    return this.#mazeTile;
  }

  get layoutTile(): LayoutTileSelect {
    return this.#layoutTile;
  }

  get direction(): Direction.N | Direction.S {
    return this.#direction;
  }

  static load(
    grid: MazeDrawGrid,
    mazeTile: MazeTileSelect,
    layoutTile: LayoutTileSelect,
  ): MazeDrawHex {
    const hex = new MazeDrawHex({
      q: layoutTile.qrs_q,
      r: layoutTile.qrs_r,
      s: layoutTile.qrs_s,
    });

    hex.#grid = grid;
    hex.#mazeTile = mazeTile;
    hex.#layoutTile = layoutTile;
    hex.#direction = requireTileDirection({
      offset: hex.offset,
      isPointy: hex.isPointy,
      q: layoutTile.qrs_q,
      r: layoutTile.qrs_r,
    });

    return hex;
  }

  initialize(mazePaths: Set<MazePathSelect>): void {
    const remainingPaths = new Set(mazePaths);
    const edgeMod = this.#direction === Direction.N ? 0 : 1;
    // skip disabled edges based on tile direction
    const theseEdges = new Set(edges.filter((_, i) => i % 2 === edgeMod));

    // first handle paths to same-card tiles
    for (const edge of theseEdges.values()) {
      const neighbor = this.getNeighbor(edgeToDir(edge));
      if (!neighbor) continue;

      // reuse the path if it exists on neighbor tile
      const flipPath = neighbor.paths.get(flipEdge(edge));
      if (flipPath) {
        this.paths.set(edge, flipPath);
        theseEdges.delete(edge);
        remainingPaths.delete(flipPath.mazePath);
        continue;
      }

      // otherwise, create a new path
      for (const path of remainingPaths) {
        if (neighbor.#mazeTile.id === path.tile_1_id || neighbor.#mazeTile.id === path.tile_2_id) {
          const newPath = new MazeDrawPath(path, this, edge, neighbor);
          this.paths.set(edge, newPath);
          theseEdges.delete(edge);
          remainingPaths.delete(path);
          break;
        }
      }
    }

    // if all paths accounted for, exit
    if (!remainingPaths.size) return;

    // finally, match the path off-card, if any
    const offCardEdge = [...theseEdges].find(
      (candidate) =>
        !this.#grid.neighborOf(this, edgeToDir(candidate), {
          allowOutside: true,
        })?.mazeTile,
    )!;

    const newPath = new MazeDrawPath(
      remainingPaths.values().next().value!,
      this,
      offCardEdge,
      undefined,
    );
    this.paths.set(offCardEdge, newPath);
  }

  getNeighbor(dir: Direction): MazeDrawHex | undefined {
    return this.#grid.neighborOf(this, dir, { allowOutside: false });
  }
}

export class MazeDrawPath {
  readonly mazePath: MazePathSelect;

  readonly tile1: MazeDrawHex;
  readonly edge1: Edge;

  readonly tile2?: MazeDrawHex;
  readonly edge2?: Edge;

  constructor(
    mazePath: MazePathSelect,
    tile1: MazeDrawHex,
    edge1: Edge,
    tile2: MazeDrawHex | undefined,
  ) {
    if (tile1 === tile2) {
      throw new Error('Tiles must be different');
    }

    this.mazePath = mazePath;

    this.tile1 = tile1;
    this.edge1 = edge1;
    this.tile2 = tile2;
    this.edge2 = tile2 ? flipEdge(edge1) : undefined;
  }

  getTiles(): [MazeDrawHex, MazeDrawHex | undefined] {
    return [this.tile1, this.tile2];
  }

  getOther(tile?: MazeDrawHex): MazeDrawHex | undefined {
    if (tile === this.tile1) return this.tile2;
    if (tile === this.tile2) return this.tile1;
    throw new Error('Tile not part of this path');
  }
}

export class MazeDrawGrid extends Grid<MazeDrawHex> {
  #mazeCard!: MazeCardSelect;
  #mazeChipLoop!: MazeChipLoop;

  get mazeCard(): MazeCardSelect {
    return this.#mazeCard;
  }

  get mazeChipLoop(): MazeChipLoop {
    return this.#mazeChipLoop;
  }

  static load(
    mazeCard: MazeCardSelect,
    mazeChipLoop: MazeChipLoop,
    layoutTileById: Map<number, LayoutTileSelect>,
    mazeTiles: readonly MazeTileSelect[],
    mazePathsByTileId: Map<number, Set<MazePathSelect>>,
  ): MazeDrawGrid {
    const grid = new MazeDrawGrid();

    grid.#mazeCard = mazeCard;
    grid.#mazeChipLoop = mazeChipLoop;

    grid.setHexes(
      mazeTiles.map((mazeTile) =>
        MazeDrawHex.load(grid, mazeTile, layoutTileById.get(mazeTile.layout_tile_id)!),
      ),
    );

    for (const hex of grid) {
      hex.initialize(mazePathsByTileId.get(hex.mazeTile.id)!);
    }

    return grid;
  }

  constructor() {
    super(MazeDrawHex);
  }

  *genPaths(): Generator<MazeDrawPath> {
    const seen = new Set<MazeDrawPath>();
    for (const tile of this) {
      for (const path of tile.paths.values()) {
        if (!seen.has(path)) {
          seen.add(path);
          yield path;
        }
      }
    }
  }
}

// export

export const loadMazeDrawGrid = (
  mazeCard: MazeCardSelect,
  mazeChipLoop: MazeChipLoop,
  layoutTileById: Map<number, LayoutTileSelect>,
  mazeTiles: readonly MazeTileSelect[],
  mazePathsByTileId: Map<number, Set<MazePathSelect>>,
): MazeDrawGrid => {
  return MazeDrawGrid.load(mazeCard, mazeChipLoop, layoutTileById, mazeTiles, mazePathsByTileId);
};
