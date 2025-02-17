// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import type { gameCard, GameCardIns, GameTile } from './schema';
import { ansi } from './colors';
import cli from 'ansi-styles';

// types

type GameTileLoop = [
  GameTile, GameTile, GameTile,
  GameTile, GameTile, GameTile,
];

// fns

const printLoop = (loop: GameTileLoop, repeat = false) => {
  const chars: Record<GameTile['name'], string> = {
    wall: '   ',
    loop: '━━━',
    fork: '━┻━',
    east: ' ┗━',
    west: '━┛ ',
  };

  const base = loop.map(t => chars[t.name]).join('');

  return repeat
    ? ansi(cli.gray)(base) + base + ansi(cli.gray)(base)
    : base;
};

const indexBy = <T, U extends string>(
  list: T[],
  fn: (item: T) => U,
): Record<U, T> => {
  const obj = {} as Record<U, T>;

  for (const item of list) {
    const key = fn(item);
    obj[key] = item;
  }

  return obj;
};

const loopEqual = (a: GameTile[], b: GameTile[]): boolean => {
  if (a.length !== b.length) return false;

  return a.concat(a).map(t => t.name).join('-')
    .includes(b.map(t => t.name).join('-'));
};

const isFullLoop = (arr: Array<GameTile>): arr is GameTileLoop => {
  return arr.length === 6;
};

const isAllowedTileLoop = (loop: GameTile[]): boolean => {
  let allWall = true;
  let allSpan = true;

  for (let x = 0; x < 6; x++) {
    const curr = loop[x]!;
    if (curr.name !== 'wall') allWall = false;
    if (curr.name !== 'loop') allSpan = false;
  }

  return !allWall && !allSpan;
};

const getLoopFreq = (loop: GameTileLoop): number => {
  let freq = 0;
  const value: Record<GameTile['name'], number> = {
    wall: 1,
    loop: 10,
    fork: 100,
    east: 1000,
    west: 10000,
  };

  for (const tile of loop) {
    freq += value[tile.name];
  }

  return freq;
};

const createGameCards = (gameTiles: Array<GameTile>): Array<GameCardIns> => {
  const loopStack: Array<GameTile[]> = gameTiles.map(t => [t]);
  const loopFreqMap = new Map<number, GameTileLoop[]>();

  const tileByName = indexBy(gameTiles, t => t.name);
  const validPairs: Record<GameTile['name'], GameTile[]> = {
    wall: [tileByName.wall, tileByName.east],
    loop: [tileByName.loop, tileByName.west, tileByName.fork],
    east: [tileByName.loop, tileByName.west, tileByName.fork],
    west: [tileByName.wall, tileByName.east],
    fork: [tileByName.loop, tileByName.west, tileByName.fork],
  };

  dfs: while (loopStack.length > 0) {
    const loop = loopStack.pop()!;

    // if the loop is too short, extend it with valid path combos
    if (!isFullLoop(loop)) {
      const curr = loop.at(-1)!;
      const first = loop.at(0)!;

      for (const next of validPairs[curr.name]) {
        if (loop.length === 5 && !validPairs[next.name].includes(first)) {
          continue;
        }
        // console.log('good?', printLoop(loop.concat(next) as GameTileLoop, true));
        loopStack.push([...loop, next]);
      }
      continue;
    }

    const freq = getLoopFreq(loop);
    const foundLoops = loopFreqMap.get(freq) ?? [];

    // avoid duplicate loops, only looking in loops of the same value
    for (const foundLoop of foundLoops) {
      if (loopEqual(loop, foundLoop)) continue dfs;
    }

    foundLoops.push(loop);
    loopFreqMap.set(freq, foundLoops);
  }

  return Array.from(loopFreqMap.values()).flat(1)
    .sort((a, b) => getLoopFreq(a) - getLoopFreq(b))
    .map((card, i) => {
      console.info(i.toString().padStart(2, ' '), printLoop(card, true));

      return {
        allowed: isAllowedTileLoop(card),
        tile_nn_id: card[0].id,
        tile_ne_id: card[1].id,
        tile_se_id: card[2].id,
        tile_ss_id: card[3].id,
        tile_sw_id: card[4].id,
        tile_nw_id: card[5].id,
      };
    });
};

// export

export const seedGameCards = async (
  db: LibSQLDatabase,
  table: typeof gameCard,
  gameTiles: GameTile[],
) => {
  return db.insert(table)
    .values(createGameCards(gameTiles))
    .returning();
};
