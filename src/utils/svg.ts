// import

import { createSVGWindow } from 'svgdom';
import { registerWindow, Svg } from '@svgdotjs/svg.js';
import fs from 'node:fs/promises';
import { optimize } from 'svgo';
import { format } from 'prettier';

// types

type SvgOpts = {
  optimize?: boolean;
  format?: boolean;
};

// fns

export const createSvg = (): Svg => {
  const window = createSVGWindow();
  const document = window.document;
  registerWindow(window, document);

  return new Svg(document.documentElement);
};

export const stringifySvg = async (
  svg: Svg,
  opts?: SvgOpts,
): Promise<string> => {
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

  return flat;
};

export const writeSvg = async (
  file: string,
  svg: Svg,
  opts?: SvgOpts,
): Promise<void> => {
  await fs.writeFile(file, await stringifySvg(svg, opts));
};
