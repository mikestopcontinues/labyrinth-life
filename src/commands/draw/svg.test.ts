// import

import { describe, test, expect, vi } from 'vitest';
import { createSvg, stringifySvg, writeSvg } from './svg';
import { Svg } from '@svgdotjs/svg.js';
import fs from 'node:fs/promises';

// test

vi.mock('node:fs/promises', () => {
  return {
    default: {
      writeFile: vi.fn(),
      mkdir: vi.fn(),
      rm: vi.fn(),
    },
  };
});

describe('createSvg()', () => {
  test('basic test', () => {
    const svg = createSvg();
    expect(svg).instanceOf(Svg);
  });
});

describe('stringifySvg()', () => {
  test('optimizes svg', async () => {
    const svg = createSvg();
    svg.rect(100.11111, 100.11111).fill('red');
    const opts = { optimize: true, format: false };

    await expect(stringifySvg(svg, opts))
      .resolves.toMatchInlineSnapshot(`"<svg xmlns="http://www.w3.org/2000/svg"><path fill="red" d="M0 0h100v100H0z"/></svg>"`);
  });

  test('formats svg', async () => {
    const svg = createSvg();
    svg.rect(100.11111, 100.11111).fill('red');
    const opts = { optimize: false, format: true };

    await expect(stringifySvg(svg, opts))
      .resolves.toMatchInlineSnapshot(`
      "<svg
        xmlns="http://www.w3.org/2000/svg"
        version="1.1"
        xmlns:xlink="http://www.w3.org/1999/xlink"
      >
        <rect width="100.11111" height="100.11111" fill="red"></rect>
      </svg>
      "
    `);
  });

  test('returns raw svg by default (no optimize or format)', async () => {
    const svg = createSvg();
    svg.rect(100.11111, 100.11111).fill('red');

    await expect(stringifySvg(svg))
      .resolves.toMatchInlineSnapshot(`"<svg xmlns="http://www.w3.org/2000/svg" version="1.1" xmlns:xlink="http://www.w3.org/1999/xlink"><rect width="100.11111" height="100.11111" fill="red"></rect></svg>"`);
  });

  test('optimizes and formats svg when both enabled', async () => {
    const svg = createSvg();
    svg.rect(100.11111, 100.11111).fill('red');

    await expect(stringifySvg(svg, { optimize: true, format: true }))
      .resolves.toMatchInlineSnapshot(`
        "<svg xmlns="http://www.w3.org/2000/svg">
          <path fill="red" d="M0 0h100v100H0z" />
        </svg>
        "
      `);
  });
});

describe('writeSvg()', () => {
  test('writes raw svg by default', async () => {
    await writeSvg('./test.svg', createSvg());
    const spy = vi.mocked(fs.writeFile);

    expect(spy).toBeCalledWith(
      './test.svg',
      `<svg xmlns="http://www.w3.org/2000/svg" version="1.1" xmlns:xlink="http://www.w3.org/1999/xlink"></svg>`,
    );
  });

  test('writes optimized svg when requested', async () => {
    await writeSvg('./test.svg', createSvg(), { optimize: true });
    const spy = vi.mocked(fs.writeFile);

    expect(spy).toBeCalledWith(
      './test.svg',
      `<svg xmlns="http://www.w3.org/2000/svg"/>`,
    );
  });
});
