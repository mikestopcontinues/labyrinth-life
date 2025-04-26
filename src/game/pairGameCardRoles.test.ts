// import

import type { GameCardSelect, GameTileSelect } from 'db';
import { describe, test, expect } from 'vitest';
import { getCardValue, pickExtraCards, type TileValueOpts } from './pairGameCardRoles';
import { indexBy } from 'utils/rambo';
import { createRandom, Random } from 'utils/random';

// vars

const tiles = [
  { id: 1, name: 'wall', path_nn: false, path_se: false, path_sw: false },
  { id: 2, name: 'loop', path_nn: false, path_se: true, path_sw: true },
  { id: 3, name: 'west', path_nn: true, path_se: false, path_sw: true },
  { id: 4, name: 'east', path_nn: true, path_se: true, path_sw: false },
  { id: 5, name: 'fork', path_nn: true, path_se: true, path_sw: true },
] satisfies GameTileSelect[];
const tilesById = indexBy(tiles, 'id');

const tileValueOpts: TileValueOpts = {
  exit: 1.5,
  span: 1,
};

const cards = [
  {
    id: 0, // value
    allowed: true,
    tile_ne_id: 1,
    tile_nw_id: 1,
    tile_nn_id: 1,
    tile_se_id: 1,
    tile_sw_id: 1,
    tile_ss_id: 1,
  },
  {
    id: 12, // value
    allowed: true,
    tile_ne_id: 2,
    tile_nw_id: 2,
    tile_nn_id: 2,
    tile_se_id: 2,
    tile_sw_id: 2,
    tile_ss_id: 2,
  },
  {
    id: 15, // value
    allowed: true,
    tile_ne_id: 3,
    tile_nw_id: 3,
    tile_nn_id: 3,
    tile_se_id: 3,
    tile_sw_id: 3,
    tile_ss_id: 3,
  },
  {
    id: 15, // value
    allowed: true,
    tile_ne_id: 4,
    tile_nw_id: 4,
    tile_nn_id: 4,
    tile_se_id: 4,
    tile_sw_id: 4,
    tile_ss_id: 4,
  },
  {
    id: 21, // value
    allowed: true,
    tile_ne_id: 5,
    tile_nw_id: 5,
    tile_nn_id: 5,
    tile_se_id: 5,
    tile_sw_id: 5,
    tile_ss_id: 5,
  },
] satisfies GameCardSelect[];

const loops = cards.map((card) => {
  return { ...card, value: getCardValue(card, tilesById, tileValueOpts) };
});

// test

describe('getCardValue()', () => {
  type Test = { card: GameCardSelect; value: number };

  test.each([
    { card: cards[0], value: cards[0]!.id },
    { card: cards[1], value: cards[1]!.id },
    { card: cards[2], value: cards[2]!.id },
    { card: cards[3], value: cards[3]!.id },
    { card: cards[4], value: cards[4]!.id },
  ] as Test[])('$card => $value', ({ card, value }) => {
    expect(getCardValue(card, tilesById, tileValueOpts)).toEqual(value);
  });
});

describe('pickExtraCards()', () => {
  type Test = { seed: string; res: number[] };

  test.each([
    { seed: 'a', res: [15, 15, 12] },
    { seed: 'b', res: [15, 12, 21] },
    { seed: 'c', res: [15, 12, 15] },
  ] as Test[])('seed "$seed" => $res', ({ seed, res }) => {
    const random = createRandom(seed);
    const extraCards = pickExtraCards(loops, 3, random);
    expect(extraCards.map(card => card.id)).toEqual(res);
  });

  test('returns max all loops when count too high', () => {
    expect(pickExtraCards(loops, 100)).toHaveLength(loops.length);
  });
});
