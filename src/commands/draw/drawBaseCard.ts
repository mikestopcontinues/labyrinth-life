// import

import { G, Mask } from '@svgdotjs/svg.js';
import { createSvg } from './svg';
import { createHex } from './svgShapes';
import { BLACK, getFill, getStroke, PATH_COLOR, WHITE } from './svgStyles';

// types

type Pixels = number;
type Ratio = number;
type Color = string;

export type DrawCardOpts = {
  card: {
    /** Radius to card corners in px. */
    radius: Pixels;

    /** Ratio of svg size to card size. */
    bufferRatio: Ratio;

    /** Ratio of border width to card radius. */
    borderRatio: Ratio;
  };

  game: {
    fill: Color;
    border: Color;

    /** Ratio of role/power hex to flush tiling. */
    hexSizeRatio: Ratio;

    /** Ratio of border width to role/power hex size. */
    hexBorderRatio: Ratio;
  };
  gameRole: {
    fill: Color;
    border: Color;
    text: Color;
  };
  gamePower: {
    border: Color;
    text: Color;
  };
  gamePath: {
    fill: Color;
    flood: Color;
  };

  maze: {
    fill: Color;
    border: Color;
  };
  mazeChip: {
    border: Color;
  };
  mazePath: {
    fill: Color;
    flood: Color;
  };
};

// vars

export const CARD_RADIUS = 90_090;
export const CARD_SVG_BUFFER = 1.125;
export const CARD_BORDER_RATIO = 0.05;
export const GAME_HEX_SIZE_RATIO = 0.75;
export const GAME_HEX_BORDER_RATIO = 0.025;

export const drawCardOpts = {
  card: {
    radius: CARD_RADIUS,
    bufferRatio: CARD_SVG_BUFFER,
    borderRatio: CARD_BORDER_RATIO,
  },

  game: {
    fill: WHITE,
    border: BLACK,
    hexSizeRatio: GAME_HEX_SIZE_RATIO,
    hexBorderRatio: GAME_HEX_BORDER_RATIO,
  },
  gameRole: {
    fill: WHITE,
    border: BLACK,
    text: BLACK,
  },
  gamePower: {
    border: BLACK,
    text: BLACK,
  },
  gamePath: {
    fill: PATH_COLOR,
    flood: WHITE,
  },

  maze: {
    fill: WHITE,
    border: BLACK,
  },
  mazeChip: {
    border: BLACK,
  },
  mazePath: {
    fill: PATH_COLOR,
    flood: WHITE,
  },
} satisfies DrawCardOpts;

// fns

export const createGroup = (id: string) => {
  return new G().id(id);
};

export const createCardMask = (opts: DrawCardOpts) => {
  const hex = createHex(opts.card.radius).fill(getFill(WHITE));

  return new Mask().id('card_mask').add(hex);
};

export const createCardSvg = (opts: DrawCardOpts) => {
  const width = opts.card.radius * opts.card.bufferRatio * 2;
  const height = opts.card.radius * opts.card.bufferRatio * Math.sqrt(3);

  return createSvg()
    .attr('xml:space', 'preserve')
    .attr('overflow', 'visible')
    .size(width, height)
    .viewbox(width / -2, height / -2, width, height);
};

export const createCardBack = (opts: DrawCardOpts) => {
  const group = createGroup('card_back');
  const hex = createHex(opts.card.radius).fill(getFill(opts.game.fill));
  group.add(hex);

  return group;
};

export const createCardFront = (opts: DrawCardOpts) => {
  const group = createGroup('card_front');
  const borderSize = opts.card.radius * opts.card.borderRatio;
  const hex = createHex(opts.card.radius + (borderSize / 2))
    .fill(getFill()).stroke(getStroke(opts.game.border, borderSize));
  group.add(hex);

  return group;
};
