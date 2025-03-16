// import

import { createSVGWindow } from 'svgdom';
import { G, Line, Mask, Polygon, registerWindow, Svg, type FillData, type PointArrayAlias, type StrokeData } from '@svgdotjs/svg.js';
import fs from 'node:fs/promises';
import { optimize } from 'svgo';
import { format } from 'prettier';
import { edges, gameTileNames, joints } from 'db';
import { mapToObj } from 'utils/rambo';

// fns

const writeSvg = async (
  file: string,
  svg: Svg,
  opts?: { optimize?: boolean; format?: boolean },
): Promise<void> => {
  opts = {
    optimize: true,
    format: true,
    ...opts,
  };
  let flat = svg.svg();

  if (opts.optimize) {
    flat = optimize(flat, {
      floatPrecision: 0,
      multipass: true,
    }).data;
  }

  if (opts.format) {
    flat = await format(flat, {
      parser: 'html',
      htmlWhitespaceSensitivity: 'ignore',
    });
  }

  await fs.writeFile(file, flat);
};

const getHexPoints = (
  radius: number,
  pointyTop = false,
): Array<[number, number]> => {
  const points: Array<[number, number]> = [];
  // not sure about pointyTop
  const start = pointyTop
    ? Math.PI / 6
    : Math.PI * 4 / 3;

  for (let i = 0; i < 6; i++) {
    const angle = start + (i * Math.PI) / 3;
    const x = radius * Math.cos(angle);
    const y = radius * Math.sin(angle);
    points.push([x, y]);
  }

  return points;
};

const createHex = (radius: number, pointyTop = false): Polygon => {
  return new Polygon().plot(getHexPoints(radius, pointyTop));
};

function meanPoints(
  points: Array<[number, number]>,
): [number, number] {
  const result: [number, number] = [0, 0];

  for (const point of points) {
    result[0] += point[0];
    result[1] += point[1];
  }

  result[0] /= points.length;
  result[1] /= points.length;

  return result;
}

const getFill = (color: string = 'transparent', opacity?: number): FillData => {
  return {
    color,
    opacity,
  };
};

const getStroke = (
  color: string = 'transparent',
  width?: number,
  opacity?: number,
): StrokeData => {
  return {
    color,
    width,
    opacity,
    linecap: 'round',
    linejoin: 'round',
  };
};

const createGameTiles = (radius: number): G => {
  const pathGroup = new G().id('paths');
  const tileGroup = new G().id('tiles');
  const linesGroup = new G().id('lines');
  pathGroup.add(tileGroup);
  pathGroup.add(linesGroup);

  const origin: [number, number] = [0, 0];
  const points = getHexPoints(radius);
  const adj = 1 / Math.sqrt(3);

  // add paths
  for (const [i, point] of points.entries()) {
    const nextPoint = points.at((i + 1) % points.length)!;
    const triangle = [origin, point, nextPoint] satisfies PointArrayAlias;
    const stroke = getStroke('#ccc', radius * 0.01875);

    const line = new Line().plot([origin, point]).stroke(stroke)
      .id(`line_${joints.at(i)}`);
    linesGroup.add(line);

    const tile = new G().id(`tile_${edges[i]}`);
    tileGroup.add(tile);

    const tiles = mapToObj(gameTileNames, (type) => {
      const g = new G().id(`tile_${edges[i]}_${type}`);
      tile.add(g);
      return g;
    });

    // add fork lines
    const middle = meanPoints(triangle);
    for (const p of triangle) {
      tiles.fork.add(new Line().plot([p, middle]).stroke(stroke));
    }

    // add loop, west, and east lines
    for (const [i, type] of (['loop', 'west', 'east'] as const).entries()) {
      const [p, ...rest] = triangle.slice(i).concat(triangle.slice(0, i));
      const e = meanPoints(rest);

      tiles[type].add(new Line().plot([p!, e]).stroke(stroke));
    }
  }

  return pathGroup;
};

const drawCard = (radius: number) => {
  const window = createSVGWindow();
  const document = window.document;

  const width = radius * 1.125 * 2;
  const height = radius * 1.125 * Math.sqrt(3);

  registerWindow(window, document);
  const card = new Svg(document.documentElement)
    .attr('overflow', 'visible')
    .size(width, height)
    .viewbox(width / -2, height / -2, width, height);

  return card;
};

const createCardBack = (radius: number) => {
  const hex = createHex(radius);
  hex.fill(getFill('#fff'));

  return hex;
};

const createCardFront = (radius: number) => {
  const borderRatio = 0.05;
  const borderSize = radius * borderRatio;
  const hex = createHex(radius + (borderSize / 2));
  hex.fill(getFill());
  hex.stroke(getStroke('#000', borderSize));

  return hex;
};

const createCardMask = (radius: number) => {
  const hex = createHex(radius).fill(getFill('#fff'));

  return new Mask().id('card_mask').add(hex);
};

const drawGameHexes = (draw: Svg, radius: number, mask: Mask) => {
  const powerHexes = draw.group();
  powerHexes.maskWith(mask);

  const adj = 1 / Math.sqrt(3);
  const innerRadius = radius * adj * 0.75;
  const fill = getFill('#fff');
  const stroke = getStroke('#000', innerRadius * 0.025);

  const roleHex = createHex(innerRadius, true);
  roleHex.fill(fill);
  roleHex.stroke(stroke);
  powerHexes.add(roleHex);

  for (const [x, y] of getHexPoints(radius)) {
    const powerHex = createHex(innerRadius, true);
    powerHex.fill(fill);
    powerHex.stroke(stroke);
    powerHex.center(x, y);
    powerHexes.add(powerHex);
  }

  return powerHexes;
};

// export

export const drawGameCard = async () => {
  const radius = 720_720;
  const card = drawCard(radius);
  const cardMask = createCardMask(radius);
  card.add(cardMask);
  card.add(createCardBack(radius));
  card.add(createGameTiles(radius));
  card.add(drawGameHexes(card, radius, cardMask));
  card.add(createCardFront(radius));

  await writeSvg('./temp.svg', card, { optimize: false });
};

await drawGameCard();
