// import

import { G, Line, Mask, Path, Polygon, Svg } from '@svgdotjs/svg.js';
import { edges, gameTileNames, joints } from 'db';
import { mapToObj } from 'utils/rambo';
import { SvgPath } from 'utils/svgPath';
import { degToRad, getPythagorean, pointDistance, pointTravel, pointMean, lineExtendBy, type Point } from 'utils/geometry';
import { unseeded } from 'utils/random';
import { createSvg, writeSvg } from 'utils/svg';
import { BLACK, getFill, getStroke, PATH_COLOR, WHITE } from 'utils/svgStyles';

// fns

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
    const stroke = getStroke(WHITE, radius * 0.01875);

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
    const middle = pointMean(...triangle);
    const triangleEdge = pointDistance(origin, point);
    const triangleHalf = triangleEdge / 2;
    const triangleLeg = getPythagorean(triangleHalf, undefined, triangleEdge);
    const triangleMidLeg = getPythagorean(triangleHalf, undefined, pointDistance(origin, middle));
    const hexToPoint = radius * adj * 0.75;

    for (const [p1, p2] of [[origin, point], [point, nextPoint], [nextPoint, origin]] as const) {
      const rightP1 = lineExtendBy(p1, middle, triangleMidLeg);
      const rightP2 = lineExtendBy(p2, middle, triangleMidLeg);

      const buffer = 1.0625;
      const widthPoints = getPathWidthPoints(p1, p2, radius);

      const path = new SvgPath()
        .moveTo(...widthPoints[0])
        .lineTo(...widthPoints[1])
        .lineTo(...pointTravel(p2, rightP2, (hexToPoint * buffer) / triangleLeg))
        .lineTo(...middle)
        .lineTo(...pointTravel(p1, rightP1, (hexToPoint * buffer) / triangleLeg))
        .closePath();
      const poly = new Path()
        .plot(path.toString())
        .fill(getFill(PATH_COLOR));
      tiles.fork.add(poly);
    }

    for (const p of triangle) {
      tiles.fork.add(new Line().plot([p, middle]).stroke(stroke));
    }

    // add loop, west, and east lines
    for (const [i, type] of (['loop', 'west', 'east'] as const).entries()) {
      const [p, pr, pl] = triangle.slice(i)
        .concat(triangle.slice(0, i)) as [Point, Point, Point];
      const e = pointMean(pr, pl);
      const widthPointsR = getPathWidthPoints(p, pr, radius);
      const widthPointsL = getPathWidthPoints(p, pl, radius);

      const edgePoint = lineExtendBy(p, middle, triangleMidLeg);
      const distance = pointDistance(p, widthPointsR[1]) / Math.sin(degToRad(60));

      const rightP1 = lineExtendBy(pl, middle, triangleMidLeg);
      const rightP2 = lineExtendBy(pr, middle, triangleMidLeg);

      const path = new SvgPath()
        .moveTo(...widthPointsR[0])
        .lineTo(...widthPointsR[1])
        .lineTo(...pointTravel(pr, rightP2, (hexToPoint * buffer) / triangleLeg))
        .quadraticBezierCurveTo(
          ...pointTravel(p, edgePoint, distance / triangleLeg),
          ...pointTravel(pl, rightP1, (hexToPoint * buffer) / triangleLeg),
        )
        .lineTo(...widthPointsL[1])
        .lineTo(...widthPointsL[0])
        .lineTo(...pointTravel(p, edgePoint, (hexToPoint * buffer) / triangleLeg))
        .closePath();
      const poly = new Path()
        .plot(path.toString())
        .fill(getFill(PATH_COLOR));
      tiles[type].add(poly);

      tiles[type].add(new Line().plot([p, e]).stroke(stroke));
    }

    const pick = unseeded.ensureItem(Object.values(tiles));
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
    pointTravel(p1, p2, (hexToEdge * buffer) / triangleEdge),
    pointTravel(p2, p1, (hexToEdge * buffer) / triangleEdge),
  ] as const;
};

const drawCard = (radius: number) => {
  const width = radius * 1.125 * 2;
  const height = radius * 1.125 * Math.sqrt(3);

  return createSvg()
    .attr('overflow', 'visible')
    .size(width, height)
    .viewbox(width / -2, height / -2, width, height);
};

const createCardBack = (radius: number) => {
  const hex = createHex(radius);
  hex.fill(getFill(WHITE));

  return hex;
};

const createCardFront = (radius: number) => {
  const borderRatio = 0.05;
  const borderSize = radius * borderRatio;
  const hex = createHex(radius + (borderSize / 2));
  hex.fill(getFill());
  hex.stroke(getStroke(BLACK, borderSize));

  return hex;
};

const createCardMask = (radius: number) => {
  const hex = createHex(radius).fill(getFill(WHITE));

  return new Mask().id('card_mask').add(hex);
};

const drawGameHexes = (draw: Svg, radius: number, mask: Mask) => {
  const powerHexes = draw.group();
  powerHexes.maskWith(mask);

  const adj = 1 / Math.sqrt(3);
  const innerRadius = radius * adj * 0.75;
  const fill = getFill(WHITE);
  const stroke = getStroke(BLACK, innerRadius * 0.025);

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
