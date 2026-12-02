// import

import { describe, test, expect } from 'vitest';
import {
  pickExtraCards,
  pairGameCardRoles,
  createCleanLoops,
  createCleanRoles,
  tryFirstPass,
} from './pairGameCardRoles';
import { createRandom } from 'utils/random';
import { PowerLoopMap, RolePowerHeap, type Loop } from './pairGameCardModels';
import { createGameTiles } from 'commands/seed/seedGameTiles';
import { createGameCards } from 'commands/seed/seedGameCards';
import { GAME_LOOPS, PACK_CARDS } from 'db';
import { groupBy, indexBy } from 'utils/rambo';
import { createGamePowers } from 'commands/seed/seedGamePowers';
import { createGameRoles } from 'commands/seed/seedGameRoles';
import { createCardColors } from 'commands/seed/seedCardColors';
import { getCardValue } from './getCardValue';

// vars

const loops = [
  { id: 1, value: 1 },
  { id: 2, value: 2 },
  { id: 3, value: 3 },
  { id: 4, value: 4 },
  { id: 5, value: 5 },
] as Loop[];

const gameTiles = createGameTiles().map((tile, id) => ({ ...tile, id }));
const gameCards = createGameCards(gameTiles).map((card, id) => ({ ...card, id }));
const cardColors = createCardColors().map((color, id) => ({ ...color, id }));
const gamePowers = createGamePowers(cardColors).map((power, id) => ({ ...power, id }));
const gameRoles = createGameRoles(gamePowers).map((role, id) => ({ ...role, canon: true, id }));

// test

describe('pickExtraCards()', () => {
  type Test = { seed: string; res: number[] };

  test.each([
    { seed: 'a', res: [3, 4, 2] },
    { seed: 'b', res: [4, 2, 5] },
    { seed: 'c', res: [4, 2, 3] },
  ] as Test[])('seed "$seed" => $res', ({ seed, res }) => {
    const random = createRandom(seed);
    const extraCards = pickExtraCards(loops, 3, random);
    expect(extraCards.map((card) => card.id)).toEqual(res);
  });

  test('returns max all loops when count too high', () => {
    expect(pickExtraCards(loops, 100)).toHaveLength(loops.length);
  });
});

describe('createCleanLoops()', () => {
  test('basic test', () => {
    const cleanLoops = createCleanLoops(gameCards, gameTiles);
    const cleanLoops2 = createCleanLoops(gameCards, gameTiles);

    expect(cleanLoops).toHaveLength(PACK_CARDS);
    expect(cleanLoops.some((loop, i) => loop.id !== cleanLoops2[i]!.id)).toBe(true);

    const byId = Object.values(groupBy(cleanLoops, 'id'));
    byId.forEach((group) => {
      expect(group.length).toBeGreaterThanOrEqual(2);
      expect(group.length).toBeLessThanOrEqual(3);
    });
  });
});

describe('createCleanRoles()', () => {
  test('basic test', () => {
    const roles = createCleanRoles(gameRoles, gamePowers);

    expect(roles).toHaveLength(PACK_CARDS);
    roles.forEach((role) => {
      expect(role.power1.id).toBe(role.power_1_id);
      expect(role.power2.id).toBe(role.power_2_id);
    });
  });
});

describe('tryFirstPass()', () => {
  test('basic test', () => {
    const cleanLoops = createCleanLoops(gameCards, gameTiles);
    const powerLoopMap = new PowerLoopMap(gamePowers);
    const roles = createCleanRoles(gameRoles, gamePowers);
    const rolePowerHeap = new RolePowerHeap(roles);

    const cards = tryFirstPass(cleanLoops, powerLoopMap, rolePowerHeap);
    expect(cards).toHaveLength(PACK_CARDS);
    expect(
      Object.values(
        groupBy(
          cards.map((card) => card.role),
          'id',
        ),
      ),
    ).toHaveLength(PACK_CARDS);

    const byId = Object.values(
      groupBy(
        cards.map((card) => card.loop),
        'id',
      ),
    );
    expect(byId).toHaveLength(GAME_LOOPS);
    byId.forEach((group) => {
      expect(group.length).toBeGreaterThanOrEqual(2);
      expect(group.length).toBeLessThanOrEqual(3);
    });

    const powerValues = rolePowerHeap.powerHeap.toArray();
    const delta = powerValues.at(-1)!.value - powerValues.at(0)!.value;
    expect(delta).toBeLessThan(10);

    expect(() => {
      for (let i = 0; i < 100; i++) {
        powerLoopMap.clear();
        rolePowerHeap.clear();
        tryFirstPass(cleanLoops, powerLoopMap, rolePowerHeap);
      }
    }).not.toThrowError();
  });
});

describe('pairGameCardRoles()', () => {
  test('balances true power sums within maxDelta and enforces unique (power, card) combos', () => {
    const tilesById = indexBy(gameTiles, 'id');

    for (let i = 0; i < 10; i++) {
      const cards = pairGameCardRoles(gameCards, gameRoles, gamePowers, gameTiles);
      expect(cards).toHaveLength(PACK_CARDS);

      const powerTotals = new Map<number, number>();
      const seenPowerCards = new Set<string>();

      for (const { card, role } of cards) {
        const value = getCardValue(card, tilesById);
        for (const powerId of [role.power_1_id, role.power_2_id]) {
          powerTotals.set(powerId, (powerTotals.get(powerId) ?? 0) + value);
          const comboKey = `${powerId}:${card.id}`;
          expect(seenPowerCards.has(comboKey)).toBe(false);
          seenPowerCards.add(comboKey);
        }
      }

      const totals = [...powerTotals.values()];
      const delta = Math.max(...totals) - Math.min(...totals);
      expect(delta).toBeLessThanOrEqual(1);
    }
  });
});
