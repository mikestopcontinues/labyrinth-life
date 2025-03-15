// import

import { createSVGWindow } from 'svgdom';
import { G, Mask, Polygon, registerWindow, Svg } from '@svgdotjs/svg.js';
import fs from 'node:fs/promises';
import { optimize } from 'svgo';
import { format } from 'prettier';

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
  const start = pointyTop ? Math.PI / 6 : 0;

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
  hex.fill({ color: '#fff' });

  return hex;
};

const createCardFront = (radius: number) => {
  const hex = createHex(radius * 1.025);
  hex.fill({ color: 'transparent' });
  hex.stroke({
    color: '#000',
    width: radius * 0.05,
    linecap: 'round',
    linejoin: 'round',
  });

  return hex;
};

const createCardMask = (radius: number) => {
  const hex = createHex(radius).fill('#fff');

  return new Mask().id('card_mask').add(hex);
};

const drawGameHexes = (draw: Svg, radius: number, mask: Mask) => {
  const powerHexes = draw.group();
  powerHexes.maskWith(mask);

  const roleHex = createHex(radius * 0.45, true);
  roleHex.fill({ color: '#fff' });
  roleHex.stroke({
    color: '#000',
    width: radius * 0.0125,
    linecap: 'round',
    linejoin: 'round'
  });
  powerHexes.add(roleHex);

  for (const [x, y] of getHexPoints(radius)) {
    const powerHex = createHex(radius * 0.45, true);
    powerHex.fill({ color: '#fff' });
    powerHex.stroke({
      color: '#000',
      width: radius * 0.0125,
      linecap: 'round',
      linejoin: 'round'
    });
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
  card.add(drawGameHexes(card, radius, cardMask));
  card.add(createCardFront(radius));

  await writeSvg('./temp.svg', card);
};

await drawGameCard();
