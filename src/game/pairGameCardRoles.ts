// import

import assert from 'node:assert';
import type { GameRoleSelect, GameCardSelect } from 'db';
import { unseeded, type Random } from 'utils/random';
import { weightedPick } from 'utils/weighted';
import { indexBy } from 'utils/rambo';
import { getCardValue } from './getCardValue';
import {
  type Loop,
  type Card,
  type Power,
  type Tile,
  type Role,
  PowerCardsMap,
  PowerLoopMap,
  RolePowerHeap,
} from './pairGameCardModels';

// types

type PairGameCardOpts = {
  maxDelta: number;
  maxTries: number;
  rng?: Random;
};

// fns

const generateCardWeights = (loops: readonly Loop[]): number[] => {
  const values = loops.map((obj) => obj.value);
  const mu = values.reduce((a, b) => a + b, 0) / values.length;
  const sigma = Math.sqrt(values.reduce((a, b) => a + (b - mu) ** 2, 0) / values.length);

  return values.map(
    (value) => Math.exp(-0.5 * ((value - mu) / sigma) ** 2) / (sigma * Math.sqrt(2 * Math.PI)),
  );
};

export const pickExtraCards = (
  loops: readonly Loop[],
  count = 4,
  random = unseeded.random,
): Loop[] => {
  const weights = generateCardWeights(loops);
  const pick = weightedPick(loops, weights, { unique: true, random });
  const res: Loop[] = [];

  while (res.length < count && pick.values) {
    res.push(pick()!);
  }

  return res;
};

export const createCleanLoops = (
  gameCards: readonly GameCardSelect[],
  tiles: readonly Tile[],
  rng: Random = unseeded,
): Loop[] => {
  const tilesById = indexBy(tiles, 'id');
  const loops: Loop[] = gameCards
    .filter((c) => c.allowed)
    .map((loop) => ({ ...loop, value: getCardValue(loop, tilesById) }));

  return rng
    .shuffle(loops)
    .flatMap((c) => [c, c])
    .concat(pickExtraCards(loops, 4, rng.random))
    .toSorted((a, b) => b.value - a.value);
};

export const createCleanRoles = (
  gameRoles: readonly GameRoleSelect[],
  powers: readonly Power[],
): Role[] => {
  const powersById = indexBy(powers, 'id');

  return gameRoles.map((role): Role => ({
    ...role,
    power1: powersById[role.power_1_id]!,
    power2: powersById[role.power_2_id]!,
  }));
};

export const tryFirstPass = (
  packLoops: readonly Loop[],
  powerLoopMap: PowerLoopMap,
  rolePowerHeap: RolePowerHeap,
): Card[] => {
  const cards: Card[] = [];

  for (const loop of packLoops) {
    const roles = rolePowerHeap.toArray();

    for (const role of roles) {
      if (!powerLoopMap.hasRoleLoop(role, loop)) {
        powerLoopMap.setRoleLoop(role, loop);
        cards.push({ role, loop });
        rolePowerHeap.adjust(role, loop.value);
        rolePowerHeap.remove(role);
        break;
      }
    }

    assert(cards.at(-1)?.loop === loop, `Couldn't match all loops with roles`);
  }

  return cards;
};

const getOtherPower = ({ role }: Card, power: Power): Power => {
  return role.power1 === power ? role.power2 : role.power1;
};

// export

export const pairGameCardRoles = (
  gameCards: readonly GameCardSelect[],
  gameRoles: readonly GameRoleSelect[],
  gamePowers: readonly Power[],
  gameTiles: readonly Tile[],
  opts: PairGameCardOpts = { maxDelta: 1, maxTries: 10 },
): Array<{ card: GameCardSelect; role: GameRoleSelect }> => {
  const rng = opts.rng ?? unseeded;
  const loops = createCleanLoops(gameCards, gameTiles, rng);
  const powerLoopMap = new PowerLoopMap(gamePowers);
  const roles = createCleanRoles(gameRoles, gamePowers);
  const rolePowerHeap = new RolePowerHeap(roles, rng);

  // from large to small, assign loops to the lowest value role
  let cards: Card[] = [];
  while (cards.length === 0) {
    try {
      cards = tryFirstPass(loops, powerLoopMap, rolePowerHeap);
    } catch {
      powerLoopMap.clear();
      rolePowerHeap.clear();
    }
  }

  // balance the powers by looking for role/loop swaps
  const powerCardsMap = new PowerCardsMap(cards);
  roles.forEach((role) => rolePowerHeap.insert(role));
  let powerValues = rolePowerHeap.powerHeap.toArray();
  let delta = powerValues.at(-1)!.value - powerValues.at(0)!.value;
  let last: { lowPower?: Power; highPower?: Power; delta?: number } = {};

  while (delta !== 0) {
    const lowPower = powerValues.at(0)!.item;
    const highPower = powerValues.at(-1)!.item;

    if (last.lowPower === lowPower && last.highPower === highPower && last.delta === delta) {
      break;
    }
    last = { lowPower, highPower, delta };

    // compare each loop associated with high power with the loops associated
    // with low power where the two roles share a common third power
    const lowPowerCards = powerCardsMap.get(lowPower)!;
    const highPowerCards = powerCardsMap.get(highPower)!;
    const highPowerCardsByPower = new Map<Power, Card>();

    for (const highPowerCard of highPowerCards) {
      const otherPower = getOtherPower(highPowerCard, highPower);
      highPowerCardsByPower.set(otherPower, highPowerCard);
    }

    for (const lowPowerCard of lowPowerCards) {
      const otherPower = getOtherPower(lowPowerCard, lowPower);
      const highPowerCard = highPowerCardsByPower.get(otherPower);
      if (!highPowerCard) continue; // when otherPower === highPower

      const { role: lowPowerRole, loop: lowPowerLoop } = lowPowerCard;
      const { role: highPowerRole, loop: highPowerLoop } = highPowerCard;

      // check if the swap violates the unique-combo rule
      if (
        powerLoopMap.hasPowerLoop(lowPower, highPowerLoop) ||
        powerLoopMap.hasPowerLoop(highPower, lowPowerLoop)
      ) {
        continue;
      }

      // swapping raises lowPower by gain and lowers highPower by gain (gap shrinks by 2 * gain)
      const gain = highPowerLoop.value - lowPowerLoop.value;
      if (gain <= 0 || gain >= delta) continue;

      // swap the loops between the two cards (roles stay bound to their powers)
      lowPowerCard.loop = highPowerLoop;
      highPowerCard.loop = lowPowerLoop;

      // update power values for next iteration (otherPower nets +gain - gain = 0)
      rolePowerHeap.adjust(lowPowerRole, gain);
      rolePowerHeap.adjust(highPowerRole, -gain);

      // maintain exact (power, loop) uniqueness map
      powerLoopMap.deletePowerLoop(lowPower, lowPowerLoop);
      powerLoopMap.setPowerLoop(lowPower, highPowerLoop);
      powerLoopMap.deletePowerLoop(highPower, highPowerLoop);
      powerLoopMap.setPowerLoop(highPower, lowPowerLoop);

      break;
    }

    // refresh
    powerValues = rolePowerHeap.powerHeap.toArray();
    delta = powerValues.at(-1)!.value - powerValues.at(0)!.value;
  }

  if (delta > opts.maxDelta && opts.maxTries > 0) {
    return pairGameCardRoles(gameCards, gameRoles, gamePowers, gameTiles, {
      ...opts,
      maxTries: opts.maxTries - 1,
    });
  }

  return cards.map((card) => ({
    card: card.loop,
    role: card.role,
  }));
};
