// import

import { G, Line, Path, Symbol, Text, type Svg } from '@svgdotjs/svg.js';
import { edges, joints, type CardColorSelect, type GamePowerSelect } from 'db';
import { SvgPath } from './svgPath';
import { degToRad, getPythagorean, pointDistance, pointTravel, pointMean, lineExtendBy, type Point } from './geometry';
import { getFill, getStroke } from './svgStyles';
import { getHexPoints, createHex, createHexBadge } from './svgShapes';
import { createCardSvg, createCardMask, createCardBack, createCardFront, type DrawCardOpts, createGroup, createCardTemplate, createRawTemplate, insertCardTemplate, createCardBleed } from './drawBaseCard';
import type { GameTileLoop, PackCardData } from 'model/packCardData';
import chroma from 'chroma-js';

// vars

const strokeX = 0.01875;
const adj = 1 / Math.sqrt(3);
const buffer = 1.0625;

// fns

const spinTileLoop = (loop: GameTileLoop, spin: number): GameTileLoop => {
  return loop.slice(-spin).concat(loop.slice(0, -spin)) as GameTileLoop;
};

const createGameTiles = (opts: DrawCardOpts, data: PackCardData): G => {
  const radius = opts.card.innerRadius;
  const tileLoop = spinTileLoop(data.gameTiles, data.gameCardSpin.spin);
  const group = new G().id('tiles');

  const origin: [number, number] = [0, 0];
  const points = getHexPoints(radius);

  // add paths
  for (const [i, point] of points.entries()) {
    const tileName = tileLoop[i]!.name;
    const nextPoint = points.at((i + 1) % points.length)!;
    const triangle = [origin, point, nextPoint] satisfies Point[];
    const stroke = getStroke(opts.gamePath.flood, radius * strokeX);

    const middle = pointMean(...triangle);
    const triEdge = pointDistance(origin, point);
    const triHalf = triEdge / 2;
    const triLeg = getPythagorean(triHalf, undefined, triEdge);
    const triMidLeg = getPythagorean(triHalf, undefined, pointDistance(origin, middle));
    const hexToPoint = radius * adj * 0.75;

    const tile = new G().id(`tile_${edges[i]}`);
    group.add(tile);

    if (tileName === 'wall') continue;

    if (tileName === 'fork') {
      for (const [p1, p2] of [[origin, point], [point, nextPoint], [nextPoint, origin]] as const) {
        const rightP1 = lineExtendBy(p1, middle, triMidLeg);
        const rightP2 = lineExtendBy(p2, middle, triMidLeg);

        const buffer = 1.0625;
        const widthPoints = getPathWidthPoints(p1, p2, radius);

        const path = new SvgPath()
          .moveTo(...widthPoints[0])
          .lineTo(...widthPoints[1])
          .lineTo(...pointTravel(p2, rightP2, (hexToPoint * buffer) / triLeg))
          .lineTo(...middle)
          .lineTo(...pointTravel(p1, rightP1, (hexToPoint * buffer) / triLeg))
          .closePath();
        const poly = new Path()
          .plot(path.toString())
          .fill(getFill(opts.gamePath.fill));
        tile.add(poly);
      }

      for (const p of triangle) {
        tile.add(new Line().plot([p, middle]).stroke(stroke));
      }

      continue;
    }

    // add loop, west, and east lines
    for (const [i, type] of (['loop', 'west', 'east'] as const).entries()) {
      if (tileName !== type) continue;

      const [p, pr, pl] = triangle.slice(i)
        .concat(triangle.slice(0, i)) as [Point, Point, Point];
      const e = pointMean(pr, pl);
      const widthPointsR = getPathWidthPoints(p, pr, radius);
      const widthPointsL = getPathWidthPoints(p, pl, radius);

      const edgePoint = lineExtendBy(p, middle, triMidLeg);
      const distance = pointDistance(p, widthPointsR[1]) / Math.sin(degToRad(60));

      const rightP1 = lineExtendBy(pl, middle, triMidLeg);
      const rightP2 = lineExtendBy(pr, middle, triMidLeg);

      const path = new SvgPath()
        .moveTo(...widthPointsR[0])
        .lineTo(...widthPointsR[1])
        .lineTo(...pointTravel(pr, rightP2, (hexToPoint * buffer) / triLeg))
        .quadraticBezierCurveTo(
          ...pointTravel(p, edgePoint, distance / triLeg),
          ...pointTravel(pl, rightP1, (hexToPoint * buffer) / triLeg),
        )
        .lineTo(...widthPointsL[1])
        .lineTo(...widthPointsL[0])
        .lineTo(...pointTravel(p, edgePoint, (hexToPoint * buffer) / triLeg))
        .closePath();
      const poly = new Path()
        .plot(path.toString())
        .fill(getFill(opts.gamePath.fill));
      tile.add(poly);

      tile.add(new Line().plot([p, e]).stroke(stroke));
    }
  }

  return group;
};

const createGameTileLines = (opts: DrawCardOpts): G => {
  const radius = opts.card.innerRadius;
  const group = new G().id('lines');

  const origin: [number, number] = [0, 0];
  const points = getHexPoints(radius);

  for (const [i, point] of points.entries()) {
    const stroke = getStroke(opts.gamePath.flood, radius * strokeX);

    const line = new Line().plot([origin, point]).stroke(stroke)
      .id(`line_${joints.at(i)}`);
    group.add(line);
  }

  return group;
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
  const triEdge = pointDistance(p1, p2);

  return [
    pointTravel(p1, p2, (hexToEdge * buffer) / triEdge),
    pointTravel(p2, p1, (hexToEdge * buffer) / triEdge),
  ] as const;
};

const getGameHexSizes = (opts: DrawCardOpts) => {
  const adj = 1 / Math.sqrt(3);
  const radius = opts.card.innerRadius * adj * opts.game.hexSizeRatio;
  const border = radius * opts.game.hexBorderRatio;

  return { radius, border };
};

const createGameRole = (opts: DrawCardOpts, data: PackCardData) => {
  const group = new G().id('game_role');

  const hexSizes = getGameHexSizes(opts);
  const fill = getFill(opts.gameRole.fill);
  const stroke = getStroke(opts.gameRole.border, hexSizes.border);
  const roleHex = createHex(hexSizes.radius, true).fill(fill).stroke(stroke);
  group.add(roleHex);

  const fontSize = hexSizes.radius * 0.21875;
  const lineHeight = fontSize * 1.125;
  const lines = data.gameRole.name.split('\n');
  // account for lowercase perceptual height
  const height = (lines.length + 0.25) * lineHeight;
  const roleText = new Text()
    .ax('0')
    .y(height / -2)
    .fill(getFill(opts.gameRole.text))
    .font({
      'font-size': fontSize,
      'text-anchor': 'middle',
      'dominant-baseline': 'text-before-edge',
      'font-family': 'Avenir, Century Gothic, sans-serif',
    })
    .text((add) => {
      lines.forEach((line, i) => {
        add.tspan(line.trim()).ax('0').dy(i ? lineHeight : 0);
      });
    });
  group.add(roleText);

  return group;
};

export const createGamePower = (
  opts: DrawCardOpts,
  power: GamePowerSelect,
  color: CardColorSelect,
  mask = false,
): G => {
  const l = power.color_id % 2 === 0 ? 0.8125 : 0.9375;
  const col = chroma.oklch(l, 0.095, color.oklch_h);
  const fill = getFill(col.css('oklch'));

  const hexSizes = getGameHexSizes(opts);
  const stroke = getStroke(opts.gamePower.border, hexSizes.border);

  const powerFontSize = hexSizes.radius * 0.21875 * 0.71875;
  const powerLineHeight = powerFontSize * 1.125;
  const powerOffset = powerLineHeight * -3.625;

  const blurbFontSize = hexSizes.radius * 0.21875 * 0.75 * 0.875;
  const blurbLineHeight = blurbFontSize * 1.125;
  const blurbOffset1 = blurbLineHeight * -2.875;
  const blurbOffset2 = blurbOffset1 + blurbLineHeight;

  const blurbLines = power.blurb.trim().toLocaleLowerCase()
    .replace(/( +)([^ ]+)$/i, '\n$2').split('\n');

  return createGroup(`game_power_${power.name}`)
    .add(
      mask
        ? createHexBadge(hexSizes.radius)
            .fill(fill).stroke(stroke)
        : createHex(hexSizes.radius, false)
            .fill(fill).stroke(stroke)
    )
    .add(
      new Text()
        .cy(powerOffset)
        .fill(getFill(opts.gamePower.text))
        .font({
          'text-anchor': 'middle',
          'dominant-baseline': 'middle',
          'font-family': 'Avenir, Century Gothic, sans-serif',
          'font-size': Math.round(powerFontSize),
          'font-weight': '600',
        })
        .text(power.name.trim().toLocaleUpperCase())
    )
    .add(
      new Text()
        .cy(blurbOffset1)
        .fill(getFill(opts.gamePower.text))
        .font({
          'text-anchor': 'middle',
          'dominant-baseline': 'middle',
          'font-family': 'Avenir, Century Gothic, sans-serif',
          'font-size': Math.round(blurbFontSize),
        })
        .text(blurbLines[0]!)
    )
    .add(
      new Text()
        .cy(blurbOffset2)
        .fill(getFill(opts.gamePower.text))
        .font({
          'text-anchor': 'middle',
          'dominant-baseline': 'middle',
          'font-family': 'Avenir, Century Gothic, sans-serif',
          'font-size': Math.round(blurbFontSize),
        })
        .text(blurbLines[1]!)
    );
};

const createGamePowers = (opts: DrawCardOpts, data: PackCardData) => {
  const powers = data.gameRoleSpin.spin % 2 === 0
    ? data.gamePowers
    : data.gamePowers.reverse();
  const group = createGroup('game_powers');
  const p1_group = createGroup('game_power_a');
  const p2_group = createGroup('game_power_b');
  group.add(p1_group).add(p2_group);

  for (const [i, [x, y]] of getHexPoints(opts.card.innerRadius).entries()) {
    const { color, ...power } = powers[i % 2]!;
    const group = createGamePower(opts, power, color, false)
      .rotate(30 + 120 + (i * 60), x, y);

    const powerGroup = i % 2 === 0 ? p1_group : p2_group;
    powerGroup.add(group.center(x, y));
  }

  return group;
};

// export

export const drawGameCard = (opts: DrawCardOpts, data: PackCardData): Svg => {
  const card = createCardSvg(opts);
  const cardMask = createCardMask(opts);

  card
    .add(cardMask)
    .add(createCardBack(opts))
    .add(
      createGroup('game')
        .maskWith(cardMask)
        .add(createGameTiles(opts, data))
        .add(createGameTileLines(opts))
        .add(createGameRole(opts, data))
        .add(createGamePowers(opts, data))
    )
    .add(createCardFront(opts))
    .add(createCardBleed(opts));

  // insertCardTemplate(card, opts);

  return card;
};
