// import

import { G, Mask, Path, Rect, Symbol, type Svg, type ViewBoxLike } from '@svgdotjs/svg.js';
import { createSvg } from './svg';
import { createHex, createRoundedHex } from './svgShapes';
import { BLACK, getFill, getStroke, PATH_COLOR, TRANSPARENT, WHITE } from './svgStyles';

// types

type Pixels = number;
type Ratio = number;
type Color = string;

export type DrawCardOpts = {
  card: {
    /** Radius to card corners in px. */
    radius: Pixels;

    /** Radius to corner for non-border in px. */
    innerRadius: Pixels;

    /** Ratio of border width to card radius. */
    borderRatio: Ratio;

    /** Ratio of inner border corner fillet radius to innerRadius (1× maze path turn radius). */
    innerCornerRatio: Ratio;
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

export const drawCardOpts = {
  card: {
    radius: 90_090,
    innerRadius: 84_084,
    borderRatio: 2 / 30,
    // 1× card-back maze path turn radius (half of mazePath strokeWidth = 0.01875 * 1.5 / 2)
    innerCornerRatio: (0.01875 * 1.5) / 2,
  },

  game: {
    fill: WHITE,
    border: BLACK,
    hexSizeRatio: 0.75,
    hexBorderRatio: 0.025,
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

const getViewbox = (opts: DrawCardOpts): ViewBoxLike => {
  const buffer = 1 + opts.card.borderRatio; // 0.25"
  const width = opts.card.radius * buffer * 2;
  const height = opts.card.radius * buffer * Math.sqrt(3);
  const x = width / -2;
  const y = height / -2;

  return { x, y, width, height };
};

const getInnerCornerRadius = (opts: DrawCardOpts): Pixels => {
  return opts.card.innerRadius * opts.card.innerCornerRatio;
};

export const createGroup = (id: string) => {
  return new G().id(id);
};

export const createCardMask = (opts: DrawCardOpts) => {
  const hex = createRoundedHex(opts.card.innerRadius, getInnerCornerRadius(opts)).fill(
    getFill(WHITE),
  );

  return new Mask().id('card_mask').add(hex);
};

export const createCardSvg = (opts: DrawCardOpts) => {
  return createSvg().viewbox(getViewbox(opts)).attr('overflow', 'visible');
};

export const createCardBack = (opts: DrawCardOpts) => {
  const group = createGroup('card_back');
  const hex = createRoundedHex(opts.card.innerRadius, getInnerCornerRadius(opts)).fill(
    getFill(opts.game.fill),
  );
  group.add(hex);

  return group;
};

export const createCardFront = (opts: DrawCardOpts) => {
  const borderSize = opts.card.radius * opts.card.borderRatio * 0.875;
  const cornerRadius = getInnerCornerRadius(opts) + borderSize / 2;

  return createGroup('card_front').add(
    createRoundedHex((opts.card.radius * 29) / 30, cornerRadius)
      .stroke(getStroke(opts.game.border, borderSize))
      .fill(getFill()),
  );
};

export const createCardBleed = (opts: DrawCardOpts) => {
  const borderSize = opts.card.radius * opts.card.borderRatio * 1.75;
  const cornerRadius = getInnerCornerRadius(opts) + borderSize / 2;

  return createGroup('card_front').add(
    createRoundedHex(opts.card.radius, cornerRadius)
      .stroke(getStroke(opts.game.border, borderSize))
      .fill(getFill()),
  );
};

export const createCardTemplate = (opts: DrawCardOpts): Symbol => {
  const viewbox = getViewbox(opts);

  const fill = getFill(TRANSPARENT);
  const frac = opts.card.radius / 30;
  const stroke = {
    trim: getStroke('#f00', 500),
    border: getStroke('#f0f', 500),
    margin: getStroke('#0ff', 500),
    svg: getStroke('#0f0', 500),
  };

  const symbol = new Symbol()
    .id('template')
    .attr('overflow', 'visible')
    .viewbox(viewbox)
    .add(
      new Rect()
        .move(viewbox.x, viewbox.y)
        .width(viewbox.width)
        .height(viewbox.height)
        .fill(fill)
        .stroke(stroke.svg),
    )
    .add(
      createHex(frac * 26)
        .fill(fill)
        .stroke(stroke.margin),
    )
    .add(
      createHex(frac * 28)
        .fill(fill)
        .stroke(stroke.border),
    )
    .add(
      createHex(frac * 30)
        .fill(fill)
        .stroke(stroke.trim),
    )
    .add(
      createHex(frac * 32)
        .fill(fill)
        .stroke(stroke.border),
    );

  return symbol;
};

export const insertCardTemplate = (card: Svg, opts: DrawCardOpts): Svg => {
  const tmpl = createCardTemplate(opts);

  card.add(tmpl).use(tmpl).move(card.viewbox().x, card.viewbox().y);

  return card;
};

export const createRawTemplate = () => {
  const trans = getFill(TRANSPARENT);
  const color = '#ff3';
  const fill = getFill(color, 2 / 3);
  const stroke = getStroke(color, 2 / 3);

  return new Symbol()
    .id('raw')
    .viewbox(0, 0, 288, 252)
    .add(
      new Path()
        .plot(
          'M0,-0.25 L0,251.75 L288,251.75 L288,-0.25 Z M85.406,241.903 c-4.641,0-10.336-3.288-12.658-7.307 L13.691,132.351 c-2.321-4.019-2.321-10.595,0-14.613 L72.748,15.49 c2.321-4.018,8.017-7.306,12.658-7.306 h118.129 c4.641,0,10.337,3.288,12.657,7.306 l59.059,102.248 c2.32,4.018,2.32,10.594,0,14.613 l-59.059,102.246 c-2.32,4.019-8.017,7.307-12.657,7.307 H85.406 Z',
        )
        .fill(fill),
    )
    .add(
      new Path()
        .plot(
          'M85.406,241.903c-4.641,0-10.336-3.288-12.658-7.307 L13.691,132.351 c-2.321-4.019-2.321-10.595,0-14.613 L72.748,15.49 c2.321-4.018,8.017-7.306,12.658-7.306 h118.129 c4.641,0,10.337,3.288,12.657,7.306 l59.059,102.248 c2.32,4.018,2.32,10.594,0,14.613 l-59.059,102.246 c-2.32,4.019-8.017,7.307-12.657,7.307 H85.406z',
        )
        .fill(trans)
        .stroke(stroke),
    )
    .add(
      new Path()
        .plot(
          'M90.09,234.113 c-4.949,0-11.023-3.506-13.499-7.791l-53.997-93.486c-2.475-4.285-2.476-11.298,0-15.583 l53.997-93.486 c2.476-4.285,8.549-7.792,13.499-7.792 h108.007 c4.949,0,11.023,3.506,13.498,7.792 l53.999,93.486 c2.475,4.285,2.475,11.298,0,15.583 l-53.999,93.486 c-2.475,4.285-8.549,7.791-13.498,7.791 H90.09z',
        )
        .fill(trans)
        .stroke(stroke),
    )
    .add(
      new Path()
        .plot('M241.955,156.161 c-5.345,7.799-8.841,16.665-14.043,24.55 h60.088 v-24.55 H241.955 z')
        .fill(fill),
    );
};

export const insertRawTemplate = (card: Svg): Svg => {
  const tmpl = createRawTemplate();

  card.add(tmpl).use(tmpl).move(card.viewbox().x, card.viewbox().y);

  return card;
};
