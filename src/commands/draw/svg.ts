// import

import { createSVGWindow } from 'svgdom';
import { registerWindow, Svg } from '@svgdotjs/svg.js';
import fs from 'node:fs/promises';
import { optimize } from 'svgo';
import { format } from 'prettier';
import path from 'node:path';

// types

type SvgOpts = {
  optimize?: boolean;
  format?: boolean;
};

// vars

let svgWindowRegistered = false;

const ensureSvgWindow = (): void => {
  if (!svgWindowRegistered) {
    const window = createSVGWindow();
    registerWindow(window, window.document);
    svgWindowRegistered = true;
  }
};

// fns

export const createSvg = (): Svg => {
  ensureSvgWindow();
  return new Svg();
};

export const stringifySvg = async (svg: Svg, opts?: SvgOpts): Promise<string> => {
  opts = {
    optimize: false,
    format: false,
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
      htmlWhitespaceSensitivity: 'strict',
    });
  }

  return flat;
};

export const writeSvg = async (file: string, svg: Svg, opts?: SvgOpts): Promise<void> => {
  const parsed = path.parse(path.resolve(process.cwd(), file));
  await fs.mkdir(parsed.dir, { recursive: true });
  await fs.writeFile(file, await stringifySvg(svg, opts));
};
