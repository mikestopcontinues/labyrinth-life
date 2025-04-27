// import

import assert from 'assert';
import type { GameRoleSelect, GameCardSelect } from 'db';
import { unseeded } from 'utils/random';
import { weightedPick } from 'utils/weighted';
import { indexBy } from 'utils/rambo';
import { getCardValue } from './getCardValue';
import { type Loop, type Card, type Power, type Tile, type Role, PowerCardsMap, PowerLoopMap, RolePowerHeap } from './pairGameCardModels';

// fns

const generateCardWeights = (
  loops: Loop[],
): number[] => {
  const values = loops.map(obj => obj.value);
  const mu = values.reduce((a, b) => a + b, 0) / values.length;
  const sigma = Math.sqrt(values.reduce((a, b) => {
    return a + (b - mu) ** 2;
  }, 0) / values.length);

  return values.map((value) => {
    return Math.exp(-0.5 * ((value - mu) / sigma) ** 2)
      / (sigma * Math.sqrt(2 * Math.PI));
  });
};

export const pickExtraCards = (
  loops: Loop[],
  count = 4,
  random = unseeded.random,
): Loop[] => {
  const weights = generateCardWeights(loops);
  const pick = weightedPick(loops, weights, { unique: true, random });
  const res: Loop[] = [];

  while (res.length < count) {
    const loop = pick();

    if (!loop) {
      break;
    }

    res.push(loop);
  }

  return res;
};

const createPackLoops = (loops: Loop[]): Loop[] => {
  loops = unseeded.shuffle(loops);

  const packLoops: Loop[] = loops
    .flatMap(c => [c, c])
    .concat(...pickExtraCards(loops, 4))
    .sort((a, b) => b.value - a.value);

  return packLoops;
};

export function tryFirstPass(
  rolePowerHeap: RolePowerHeap,
  packLoops: Loop[],
  powerLoopMap: PowerLoopMap,
): Card[] {
  const cards: Card[] = [];
  let unmatchedCards = 0;

  for (const loop of packLoops) {
    const roles = rolePowerHeap.toArray();

    for (const role of roles) {
      if (!powerLoopMap.hasRoleLoop(role, loop)) {
        powerLoopMap.setRoleLoop(role, loop);
        cards.push({ role, loop });
        rolePowerHeap.update(role, loop.value);
        rolePowerHeap.remove(role);
        break;
      }
    }

    if (cards.at(-1)!.loop !== loop) {
      unmatchedCards++;
    }
  }

  // TODO: Use backtracking to always find a solution
  assert(
    unmatchedCards === 0,
    `Couldn't match all loops with roles`,
  );

  return cards;
};

// export

export function pairGameCardRoles(
  gameCards: GameCardSelect[],
  gameRoles: GameRoleSelect[],
  powers: Power[],
  tiles: Tile[],
): Array<{ card: GameCardSelect; role: GameRoleSelect }> {
  const tilesById = indexBy(tiles, 'id');
  const powersById = indexBy(powers, 'id');

  const loops: Loop[] = gameCards.map((loop) => {
    return { ...loop, value: getCardValue(loop, tilesById) };
  });
  const roles: Role[] = gameRoles.map((role) => {
    return {
      ...role,
      power1: powersById[role.power_1_id]!,
      power2: powersById[role.power_2_id]!,
    };
  });

  const rolePowerHeap = new RolePowerHeap(roles, powers);
  const powerLoopMap = new PowerLoopMap(powers);
  const packLoops = createPackLoops(loops);

  // from large to small, assign loops to the lowest value role
  let cards: Card[] = [];
  while (cards.length === 0) {
    try {
      cards = tryFirstPass(rolePowerHeap, packLoops, powerLoopMap);
    } catch (err) {
      console.log(err);
    }
  }

  // balance the powers by looking for role/loop swaps
  const powerCardsMap = new PowerCardsMap(cards);
  let powerValues = rolePowerHeap.powerHeap.toArray();
  let currentDelta = powerValues.at(-1)!.value - powerValues.at(0)!.value;

  while (currentDelta >= 1) {
    console.log(`Current delta: ${currentDelta}`);

    // get the lowest and the highest
    const low = powerValues.at(0)!;
    const high = powerValues.at(-1)!;
    const lowPower = low.item;
    const highPower = high.item;

    // compare each loop associated with high power
    // with the loops associated with low power
    // where the two loops share a common power
    const lowPowerCards = powerCardsMap.get(lowPower)!;
    const highPowerCards = powerCardsMap.get(highPower)!;
    const highPowerCardsByPower = new Map<Power, Card>();

    for (const highPowerCard of highPowerCards) {
      const otherPower = highPowerCard.role.power1 === highPower
        ? highPowerCard.role.power2
        : highPowerCard.role.power1;

      if (otherPower === lowPower) continue;
      highPowerCardsByPower.set(otherPower, highPowerCard);
    }

    for (const lowPowerCard of lowPowerCards) {
      const otherPower = lowPowerCard.role.power1 === lowPower
        ? lowPowerCard.role.power2
        : lowPowerCard.role.power1;
      const highPowerCard = highPowerCardsByPower.get(otherPower);
      if (!highPowerCard) continue;

      const lowPowerLoop = lowPowerCard.loop;
      const highPowerLoop = highPowerCard.loop;
      const lowPowerRole = lowPowerCard.role;
      const highPowerRole = highPowerCard.role;

      // check if the swap violates the unique-combo rule
      if (
        powerLoopMap.hasRoleLoop(lowPowerRole, highPowerLoop)
        || powerLoopMap.hasRoleLoop(highPowerRole, lowPowerLoop)
      ) {
        continue;
      }

      // check if swapping the two cards makes the powers more balanced
      const lowHighDelta = lowPowerLoop.value - highPowerLoop.value;
      const newDelta = currentDelta - lowHighDelta; // CHECK ME!

      if (newDelta > currentDelta) {
        continue;
      }

      // swap the loops between the two cards
      lowPowerCard.loop = highPowerLoop;
      highPowerCard.loop = lowPowerLoop;

      // ensure we can grab the right powers next loop
      powerCardsMap.removeCard(lowPower, lowPowerCard);
      powerCardsMap.addCard(lowPower, highPowerCard);
      powerCardsMap.removeCard(highPower, highPowerCard);
      powerCardsMap.addCard(highPower, lowPowerCard);

      // update power values for next loop
      rolePowerHeap.update(lowPowerCard.role, lowHighDelta);
      rolePowerHeap.update(highPowerCard.role, -lowHighDelta);

      // ensure unique-combo rule is still valid
      powerLoopMap.setRoleLoop(lowPowerRole, highPowerLoop);
      powerLoopMap.setRoleLoop(highPowerRole, lowPowerLoop);

      break;
    }

    // refresh
    powerValues = rolePowerHeap.powerHeap.toArray();
    currentDelta = powerValues.at(-1)!.value - powerValues.at(0)!.value;
  }

  return cards.map((card) => {
    return {
      card: card.loop,
      role: card.role,
    };
  });
}
