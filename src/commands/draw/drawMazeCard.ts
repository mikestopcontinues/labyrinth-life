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
import { getHexPoints } from './svgShapes';
import { chipToMazeHex, createMazeLogo, doesSegmentIntersectLogoCutout } from './mazeLogo';

// vars

const STROKE_RATIO = 0.01875;

// fns

const getLatticePathPoints = (path: MazeDrawPath): [Point, Point] => {
  const tile1 = path.tile1;
  const grid = tile1.grid;
  const tile2 = grid.neighborOf(tile1, edgeToDir(path.edge1));

  return [
    [tile1.x, tile1.y],
    [tile2.x, tile2.y],
  ];
};

const createMazePaths = (opts: DrawCardOpts, grid: MazeDrawGrid, logoRotDeg: number): G => {
  const group = createGroup('maze-paths');
  const mult = opts.card.innerRadius / 24;
  const strokeWidth = opts.card.innerRadius * STROKE_RATIO * 1.5;
  const stroke = getStroke(opts.mazePath.fill, strokeWidth);
  const segments: string[] = [];

  for (const path of grid.genPaths()) {
    const [u1, u2] = getLatticePathPoints(path);
    if (doesSegmentIntersectLogoCutout(u1, u2, logoRotDeg)) {
      continue;
    }
    segments.push(`M ${u1[0] * mult} ${u1[1] * mult} L ${u2[0] * mult} ${u2[1] * mult}`);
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
    const lch = chipToMazeHex(color);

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
  const logoRotDeg = data.mazeCardSpin.spin * 60;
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
        .add(createMazePaths(opts, grid, logoRotDeg))
        .add(createMazeChips(opts, grid, data.cardColorById))
        .add(
          createMazeLogo(
            opts,
            data.data.mazeChips,
            grid.mazeChipLoop,
            data.cardColorById,
            logoRotDeg,
          ),
        ),
    )
    .add(createCardFront(opts))
    .add(createCardBleed(opts));
};
