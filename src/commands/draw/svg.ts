// import

import { createSVGWindow } from 'svgdom';
import { registerWindow, Svg } from '@svgdotjs/svg.js';
import fs from 'node:fs/promises';
import { optimize } from 'svgo';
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
  const { optimize: shouldOptimize = false, format: shouldFormat = false } = opts ?? {};
  let flat = svg.svg();

  if (shouldOptimize || shouldFormat) {
    flat = optimize(flat, {
      ...(shouldOptimize
        ? {
            floatPrecision: 0,
            multipass: true,
          }
        : {
            plugins: [],
          }),
      ...(shouldFormat
        ? {
            js2svg: {
              pretty: true,
              indent: 2,
            },
          }
        : {}),
    }).data;
  }

  return Promise.resolve(flat);
};

export const writeSvg = async (file: string, svg: Svg, opts?: SvgOpts): Promise<void> => {
  const parsed = path.parse(path.resolve(process.cwd(), file));
  await fs.mkdir(parsed.dir, { recursive: true });
  await fs.writeFile(file, await stringifySvg(svg, opts));
};
