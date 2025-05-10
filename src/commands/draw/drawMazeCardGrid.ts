// import

import { edges, edgeToDir, flipEdge, type Edge, type LayoutTileSelect, type MazeCardSelect, type MazePathSelect, type MazeTileSelect } from 'db';
import { defineHex, Direction, Grid, Orientation } from 'honeycomb-grid';
import { getMazeTileDir } from '../../maze/mazeGrid';
import type { MazeChipLoop } from 'model/packCardData';

// class

export class MazeDrawHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  readonly grid!: MazeDrawGrid;
  readonly mazeTile!: MazeTileSelect;
  readonly layoutTile!: LayoutTileSelect;
  readonly direction!: Direction.N | Direction.S;
  readonly paths = new Map<Edge, MazeDrawPath>();

  static load(
    grid: MazeDrawGrid,
    mazeTile: MazeTileSelect,
    layoutTile: LayoutTileSelect,
  ) {
    const hex = new MazeDrawHex({
      q: layoutTile.qrs_q,
      r: layoutTile.qrs_r,
      s: layoutTile.qrs_s,
    });

    // @ts-expect-error read-only
    hex.grid = grid;
    // @ts-expect-error read-only
    hex.mazeTile = mazeTile;
    // @ts-expect-error read-only
    hex.layoutTile = layoutTile;
    // @ts-expect-error read-only
    hex.direction = getMazeTileDir(hex);

    return hex;
  }

  initialize(
    mazePaths: Set<MazePathSelect>,
  ): void {
    mazePaths = new Set(mazePaths);
    const edgeMod = this.direction === Direction.N ? 0 : 1;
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
        mazePaths.delete(flipPath.mazePath);
        continue;
      }

      // otherwise, create a new path
      for (const path of mazePaths) {
        if (
          neighbor.mazeTile.id === path.tile_1_id
          || neighbor.mazeTile.id === path.tile_2_id
        ) {
          const newPath = new MazeDrawPath(path, this, edge, neighbor);
          this.paths.set(edge, newPath);
          theseEdges.delete(edge);
          mazePaths.delete(path);
          break;
        }
      }
    }

    // if all paths accounted for, exit
    if (!mazePaths.size) return;

    // finally, match the path off-card, if any
    const edge = [...theseEdges].find((edge) => {
      return !this.grid.neighborOf(this, edgeToDir(edge), {
        allowOutside: true,
      })?.mazeTile;
    })!;

    const newPath = new MazeDrawPath(
      mazePaths.values().next().value!,
      this,
      edge,
      undefined,
    );
    this.paths.set(edge, newPath);
  }

  getNeighbor(dir: Direction): MazeDrawHex | undefined {
    return this.grid.neighborOf(this, dir, { allowOutside: false });
  }
}

export class MazeDrawPath {
  readonly mazePath!: MazePathSelect;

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

  getTiles() {
    return [this.tile1, this.tile2];
  }

  getOther(tile?: MazeDrawHex): MazeDrawHex | undefined {
    if (tile === this.tile1) return this.tile2;
    if (tile === this.tile2) return this.tile1;
    throw new Error('Tile not part of this path');
  }
}

export class MazeDrawGrid extends Grid<MazeDrawHex> {
  readonly mazeCard!: MazeCardSelect;
  readonly mazeChipLoop!: MazeChipLoop;

  static load(
    mazeCard: MazeCardSelect,
    mazeChipLoop: MazeChipLoop,
    layoutTileById: Map<number, LayoutTileSelect>,
    mazeTiles: MazeTileSelect[],
    mazePathsByTileId: Map<number, Set<MazePathSelect>>,
  ): MazeDrawGrid {
    const grid = new MazeDrawGrid();

    // @ts-expect-error read-only
    grid.mazeCard = mazeCard;
    // @ts-expect-error read-only
    grid.mazeChipLoop = mazeChipLoop;

    grid.setHexes(mazeTiles.map((mazeTile) => {
      return MazeDrawHex.load(
        grid,
        mazeTile,
        layoutTileById.get(mazeTile.layout_tile_id)!,
      );
    }));

    grid.forEach((hex) => {
      hex.initialize(mazePathsByTileId.get(hex.mazeTile.id)!);
    });

    return grid;
  }

  constructor() {
    super(MazeDrawHex);
  }

  * genPaths(): Generator<MazeDrawPath> {
    for (const tile of this) {
      for (const path of tile.paths.values()) {
        yield path;
      }
    }
  }
}

// export

export const loadMazeDrawGrid = (
  mazeCard: MazeCardSelect,
  mazeChipLoop: MazeChipLoop,
  layoutTileById: Map<number, LayoutTileSelect>,
  mazeTiles: MazeTileSelect[],
  mazePathsByTileId: Map<number, Set<MazePathSelect>>,
): MazeDrawGrid => {
  return MazeDrawGrid.load(
    mazeCard,
    mazeChipLoop,
    layoutTileById,
    mazeTiles,
    mazePathsByTileId,
  );
};
