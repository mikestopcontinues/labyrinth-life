// import

import type { PackCardData } from 'model/packCardData';
import {
  createCardBack,
  createCardBleed,
  createCardFront,
  createCardMask,
  createCardSvg,
  createGroup,
  type DrawCardOpts,
} from './drawBaseCard';
import { Circle, Path, type G, type Svg } from '@svgdotjs/svg.js';
import { loadMazeDrawGrid, type MazeDrawGrid, type MazeDrawPath } from './drawMazeCardGrid';
import { getFill, getStroke } from './svgStyles';
import type { Point } from './geometry';
import { edgeToDir, type CardColorSelect } from 'db';
import chroma from 'chroma-js';
import { getHexPoints } from './svgShapes';

// vars

const STROKE_RATIO = 0.01875;

// fns

const getPathPoints = (opts: DrawCardOpts, path: MazeDrawPath): [Point, Point] => {
  const mult = opts.card.innerRadius / 24;
  const tile1 = path.tile1;
  const grid = tile1.grid;
  const tile2 = grid.neighborOf(tile1, edgeToDir(path.edge1));

  const p1: Point = [tile1.x * mult, tile1.y * mult];
  const p2: Point = [tile2.x * mult, tile2.y * mult];

  return [p1, p2];
};

const createMazePaths = (opts: DrawCardOpts, grid: MazeDrawGrid): G => {
  const group = createGroup('maze-paths');
  const strokeWidth = opts.card.innerRadius * STROKE_RATIO * 1.5;
  const stroke = getStroke(opts.mazePath.fill, strokeWidth);
  const segments: string[] = [];

  for (const path of grid.genPaths()) {
    const [p1, p2] = getPathPoints(opts, path);
    segments.push(`M ${p1[0]} ${p1[1]} L ${p2[0]} ${p2[1]}`);
  }

  if (segments.length > 0) {
    group.add(new Path().plot(segments.join(' ')).fill(getFill()).stroke(stroke));
  }

  return group;
};

const createMazeChips = (
  opts: DrawCardOpts,
  grid: MazeDrawGrid,
  cardColorById: Map<number, CardColorSelect>,
): G => {
  const group = createGroup('maze-chips');
  const hexGap = opts.card.innerRadius / 24;
  const radius = (hexGap * 2) / 3;
  const points = getHexPoints(hexGap * 21);

  for (const [i, point] of points.entries()) {
    const chip = grid.mazeChipLoop[i]!;
    const color = cardColorById.get(chip.color_id)!;
    const lch = chroma.oklch(0.75, color.oklch_c, color.oklch_h).hex();

    const circle = new Circle()
      .id(`maze-chip-${i}`)
      .center(...point)
      .fill(getFill(lch))
      .radius(radius);

    group.add(circle);
  }

  return group;
};

// export

export const drawMazeCard = (opts: DrawCardOpts, data: PackCardData): Svg => {
  const card = createCardSvg(opts);
  const cardMask = createCardMask(opts);
  const grid = loadMazeDrawGrid(
    data.mazeCard,
    data.mazeCardChips,
    data.layoutTileById,
    data.mazeCardTiles(),
    data.mazeCardPathsByTileId(),
  );

  return card
    .add(cardMask)
    .add(createCardBack(opts))
    .add(
      createGroup('maze')
        .maskWith(cardMask)
        .add(createMazePaths(opts, grid))
        .add(createMazeChips(opts, grid, data.cardColorById)),
    )
    .add(createCardFront(opts))
    .add(createCardBleed(opts));
};
