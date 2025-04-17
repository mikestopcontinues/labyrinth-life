// import

import { G, Line, Path } from '@svgdotjs/svg.js';
import { db, edges, gameTileNames, joints, type GamePowerSelect, type GameRoleSelect } from 'db';
import { mapToObj } from 'utils/rambo';
import { SvgPath } from 'utils/svgPath';
import { degToRad, getPythagorean, pointDistance, pointTravel, pointMean, lineExtendBy, type Point } from 'utils/geometry';
import { unseeded } from 'utils/random';
import { writeSvg } from 'utils/svg';
import { getFill, getStroke, PATH_COLOR, WHITE } from 'utils/svgStyles';
import { getHexPoints, createHex } from 'utils/svgShapes';
import { createCardSvg, createCardMask, createCardBack, createCardFront, type DrawCardOpts, CARD_RADIUS, createGroup, drawCardOpts } from './drawBaseCard';
import { PackData } from './packData';

// types

// fns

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

const getGameHexSizes = (opts: DrawCardOpts) => {
  const adj = 1 / Math.sqrt(3);
  const radius = opts.card.radius * adj * opts.game.hexSizeRatio;
  const border = radius * opts.game.hexBorderRatio;

  return { radius, border };
};

const createGameRole = (
  opts: DrawCardOpts,
  role: GameRoleSelect,
) => {
  const hexSizes = getGameHexSizes(opts);
  const fill = getFill(opts.gameRole.fill);
  const stroke = getStroke(opts.gameRole.border, hexSizes.border);
  const roleHex = createHex(hexSizes.radius, true).fill(fill).stroke(stroke);

  const group = new G().id('game_role');
  group.add(roleHex);

  return group;
};

const createGamePowers = (
  opts: DrawCardOpts,
  power1: GamePowerSelect,
  power2: GamePowerSelect,
) => {
  const group = createGroup('game_powers');
  const p1_group = createGroup('game_power_1');
  const p2_group = createGroup('game_power_2');
  group.add(p1_group).add(p2_group);

  const hexSizes = getGameHexSizes(opts);
  const fill = getFill('yellow');
  const stroke = getStroke(opts.gamePower.border, hexSizes.border);

  for (const [i, [x, y]] of getHexPoints(opts.card.radius).entries()) {
    const powerGroup = i % 2 === 0 ? p1_group : p2_group;
    const powerHex = createHex(hexSizes.radius, true)
      .fill(fill).stroke(stroke);
    powerGroup.add(powerHex.center(x, y));
  }

  return group;
};

// export

export const drawGameCard = async (roleId: number, data: PackData) => {
  const opts = drawCardOpts;

  const role = data.gameRoleById.get(roleId);
  if (!role) throw new Error(`Role ${roleId} not found`);
  const power1 = data.gamePowerById.get(role.power_1_id);
  if (!power1) throw new Error(`Power 1 ${role.power_1_id} not found`);
  const power2 = data.gamePowerById.get(role.power_2_id);
  if (!power2) throw new Error(`Power 2 ${role.power_2_id} not found`);

  const card = createCardSvg(opts);
  const cardMask = createCardMask(opts);

  card
    .add(cardMask)
    .add(createCardBack(opts))
    .add(
      createGroup('game')
        .maskWith(cardMask)
        .add(createGameTiles(CARD_RADIUS))
        .add(createGameRole(opts, role))
        .add(createGamePowers(opts, power1, power2))
    )
    .add(createCardFront(opts));

  await writeSvg('./temp.svg', card, { optimize: false });
};

await main();
async function main() {
  const data = await PackData.fromPackId(0, db);
  const role = data.gameRoles[0]!;

  await drawGameCard(role.id, data);
}
