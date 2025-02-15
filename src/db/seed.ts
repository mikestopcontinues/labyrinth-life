// import

import { db } from './client';
import { gameTile, gameCard, rolePower, type GameTile, type GameCardIns } from './schema';

// types

type GameTileLoop = [GameTile, GameTile, GameTile, GameTile, GameTile, GameTile];

// fns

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

function gameTileLoopEqual(a: GameTile[], b: GameTile[]): boolean {
  if (a.length !== b.length) return false;

  return a.concat(a).map(t => t.name).join('-')
    .includes(b.map(t => t.name).join('-'));
}

function isGameTileLoop(
  arr: Array<GameTile>,
): arr is GameTileLoop {
  return arr.length === 6;
}

// run

await seed();

async function seed() {
  await db.insert(rolePower).values([
    { name: 'philosophy', blurb: 'choose goal', hue: 25 },
    { name: 'brawn', blurb: 'move maze card', hue: 45 },
    { name: 'logic', blurb: 'rotate maze card', hue: 59 },
    { name: 'luck', blurb: 'replace hand', hue: 69 },
    { name: 'wit', blurb: 'use maze power', hue: 92 },
    { name: 'greed', blurb: 'play again', hue: 125 },
    { name: 'gusto', blurb: 'move again', hue: 128 },
    { name: 'creativity', blurb: 'replace maze card', hue: 173 },
    { name: 'know-how', blurb: 'remove maze card', hue: 210 },
    { name: 'command', blurb: 'move other', hue: 217 },
    { name: 'stealth', blurb: 'take shortcut', hue: 260 },
    { name: 'curiosity', blurb: 'reorient self', hue: 279 },
    { name: 'faith', blurb: 'use goal power', hue: 315 },
    { name: 'lust', blurb: 'use hand power', hue: 327 },
    { name: 'charm', blurb: 'reorient other', hue: 340 },
    { name: 'deviance', blurb: 'swap maze cards', hue: 357 },
    // { name: 'void', blurb: '???', hue: 0 },
  ]);

  const gameTiles = await db.insert(gameTile).values([
    { name: 'wall', path_nn: false, path_se: false, path_sw: false },
    { name: 'loop', path_nn: false, path_se: true, path_sw: true },
    { name: 'east', path_nn: true, path_se: true, path_sw: false },
    { name: 'west', path_nn: true, path_se: false, path_sw: true },
    { name: 'fork', path_nn: true, path_se: true, path_sw: true },
  ]).returning();

  await db.insert(gameCard).values(createGameCards(gameTiles));
}

function createGameCards(gameTiles: Array<typeof gameTile.$inferSelect>): Array<GameCardIns> {
  const nodes = gameTiles;
  const stack: Array<GameTile[]> = [[]];
  const gameCards: Array<{ allowed: boolean; card: GameTileLoop }> = [];

  while (stack.length > 0) {
    const current = stack.pop()!;

    if (!isGameTileLoop(current)) {
      for (const node of nodes) {
        stack.push([...current, node]);
      }

      continue;
    }

    let keep = true;
    let allWall = true;
    let allSpan = true;

    for (let x = 0; x < 6; x++) {
      const curr = current[x]!;
      const next = current[(x + 1) % 6]!;

      if (
        ['wall', 'east'].includes(curr.name)
        && ['east', 'loop', 'fork'].includes(next.name)
      ) {
        keep = false;
        break;
      }

      if (
        ['west', 'loop', 'fork'].includes(curr.name)
        && ['wall', 'west'].includes(next.name)
      ) {
        keep = false;
        break;
      }

      if (curr.name !== 'wall') allWall = false;
      if (curr.name !== 'loop') allSpan = false;
    }

    // big O is terrible for this...
    if (gameCards.some(({ card }) => gameTileLoopEqual(card, current))) {
      keep = false;
    }

    if (keep) {
      gameCards.push({
        allowed: !allWall && !allSpan,
        card: current,
      });
    }
  }

  return gameCards.map(({ allowed, card }) => ({
    allowed,
    tile_nn_id: card[0].id,
    tile_ne_id: card[1].id,
    tile_se_id: card[2].id,
    tile_ss_id: card[3].id,
    tile_sw_id: card[4].id,
    tile_nw_id: card[5].id,
  }));
}
