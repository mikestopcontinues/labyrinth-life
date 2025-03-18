// import

import { createSVGWindow } from 'svgdom';
import { G, Line, Mask, Path, Polygon, registerWindow, Svg, type FillData, type PointArrayAlias, type StrokeData } from '@svgdotjs/svg.js';
import fs from 'node:fs/promises';
import { optimize } from 'svgo';
import { format } from 'prettier';
import { edges, gameTileNames, joints } from 'db';
import { mapToObj, randomItem } from 'utils/rambo';
import { SvgPath } from 'utils/svgPath';
import { degToRad, getUnknownSide, pointDistance, pointInterpolate, pointMean, pointsExtendTo, type Point } from 'utils/geometry';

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

  // add paths
  for (const [i, point] of points.entries()) {
    const nextPoint = points.at((i + 1) % points.length)!;
    const triangle = [origin, point, nextPoint] satisfies Point[];
    const stroke = getStroke('#fff', radius * 0.01875);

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
    const adj = 1 / Math.sqrt(3);
    const buffer = 1.0625;
    const middle = pointMean(triangle);
    const triangleEdge = pointDistance(origin, point);
    const triangleHalf = triangleEdge / 2;
    const triangleLeg = getUnknownSide(triangleHalf, undefined, triangleEdge);
    const triangleMidLeg = getUnknownSide(triangleHalf, undefined, pointDistance(origin, middle));
    const hexToPoint = radius * adj * 0.75;

    for (const [p1, p2] of [[origin, point], [point, nextPoint], [nextPoint, origin]] as const) {
      const rightP1 = pointsExtendTo(p1, middle, triangleMidLeg);
      const rightP2 = pointsExtendTo(p2, middle, triangleMidLeg);

      const buffer = 1.0625;
      const widthPoints = getPathWidthPoints(p1, p2, radius);

      const path = new SvgPath()
        .moveTo(...widthPoints[0])
        .lineTo(...widthPoints[1])
        .lineTo(...pointInterpolate(p2, rightP2, (hexToPoint * buffer) / triangleLeg))
        .lineTo(...middle)
        .lineTo(...pointInterpolate(p1, rightP1, (hexToPoint * buffer) / triangleLeg))
        .closePath();
      const poly = new Path()
        .plot(path.toString())
        .fill(getFill('#ccc'));
      tiles.fork.add(poly);
    }

    for (const p of triangle) {
      tiles.fork.add(new Line().plot([p, middle]).stroke(stroke));
    }

    // add loop, west, and east lines
    for (const [i, type] of (['loop', 'west', 'east'] as const).entries()) {
      const [p, pr, pl] = triangle.slice(i)
        .concat(triangle.slice(0, i)) as [Point, Point, Point];
      const e = pointMean([pr, pl]);
      const widthPointsR = getPathWidthPoints(p, pr, radius);
      const widthPointsL = getPathWidthPoints(p, pl, radius);

      const edgePoint = pointsExtendTo(p, middle, triangleMidLeg);
      const distance = pointDistance(p, widthPointsR[1]) / Math.sin(degToRad(60));

      const rightP1 = pointsExtendTo(pl, middle, triangleMidLeg);
      const rightP2 = pointsExtendTo(pr, middle, triangleMidLeg);

      // const path = new SvgPath()
      //   .moveTo(...widthPointsR[0])
      //   .lineTo(...widthPointsR[1])
      //   .lineTo(...pointInterpolate(p, edgePoint, distance / triangleLeg))
      //   .lineTo(...widthPointsL[1])
      //   .lineTo(...widthPointsL[0])
      //   .lineTo(...pointInterpolate(p, edgePoint, (hexToPoint * buffer) / triangleLeg))
      //   .closePath();
      const path = new SvgPath()
        .moveTo(...widthPointsR[0])
        .lineTo(...widthPointsR[1])
        .lineTo(...pointInterpolate(pr, rightP2, (hexToPoint * buffer) / triangleLeg))
        .quadraticBezierCurveTo(
          ...pointInterpolate(p, edgePoint, distance / triangleLeg),
          ...pointInterpolate(pl, rightP1, (hexToPoint * buffer) / triangleLeg),
        )
        .lineTo(...widthPointsL[1])
        .lineTo(...widthPointsL[0])
        .lineTo(...pointInterpolate(p, edgePoint, (hexToPoint * buffer) / triangleLeg))
        .closePath();
      const poly = new Path()
        .plot(path.toString())
        .fill(getFill('#ccc'));
      tiles[type].add(poly);

      tiles[type].add(new Line().plot([p, e]).stroke(stroke));
    }

    const pick = randomItem(Object.values(tiles));
    for (const tile of Object.values(tiles)) {
      if (tile !== pick) {
        tile.attr('style', 'display: none');
      }
    }
  }

  return pathGroup;
};

const getPathWidthPoints = (
  p1: Point,
  p2: Point,
  radius: number,
) => {
  const buffer = 1.0625;
  const adj = 1 / Math.sqrt(3);
  const hexToPoint = radius * adj * 0.75;
  const hexToEdge = hexToPoint * (Math.sqrt(3) / 2);
  const triangleEdge = pointDistance(p1, p2);

  return [
    pointInterpolate(p1, p2, (hexToEdge * buffer) / triangleEdge),
    pointInterpolate(p2, p1, (hexToEdge * buffer) / triangleEdge),
  ] as const;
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
