// import

import assert from 'assert';
import type { GamePowerSelect, GameRoleSelect, GameCardSelect, GameTileSelect } from 'db';
import { unseeded } from 'utils/random';
import { weightedPick } from 'utils/weighted';
import { IndexedMinHeap } from './indexedMinHeap';
import { indexBy, type ObjIndex } from 'utils/rambo';

// types

type Card = { loop: Loop; role: Role };
type Loop = GameCardSelect & { value: number };
type Role = GameRoleSelect & {
  power1: Power;
  power2: Power;
};
type Power = GamePowerSelect;
type Tile = GameTileSelect;

export type TileValueOpts = {
  span?: number;
  exit?: number;
};

// vars

const PATH_VALUE = 1;
const EXIT_VALUE = 1.5;

// fns

const getTileValue = (tile: GameTileSelect, opts: TileValueOpts = {}) => {
  const { span = PATH_VALUE, exit = EXIT_VALUE } = opts;

  return (tile.path_nn ? exit : 0)
    + (tile.path_se ? span : 0)
    + (tile.path_sw ? span : 0);
};

export const getCardValue = (
  loop: GameCardSelect,
  tilesById: ObjIndex<GameTileSelect>,
  opts: TileValueOpts = {},
) => {
  return [
    tilesById[loop.tile_nn_id]!,
    tilesById[loop.tile_ne_id]!,
    tilesById[loop.tile_se_id]!,
    tilesById[loop.tile_ss_id]!,
    tilesById[loop.tile_sw_id]!,
    tilesById[loop.tile_nw_id]!,
  ]
    .map(tile => getTileValue(tile, opts))
    .reduce((a, b) => a + b, 0);
};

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

class RolePowerHeap {
  roleHeap: IndexedMinHeap<Role>;
  powerHeap: IndexedMinHeap<Power>;
  private powerRoleMap = new Map<Power, Set<Role>>();

  constructor(
    roles: Role[],
    powers: Power[],
  ) {
    roles = unseeded.shuffle(roles);
    powers = unseeded.shuffle(powers);

    this.roleHeap = new IndexedMinHeap(roles);
    this.powerHeap = new IndexedMinHeap(powers);

    for (const role of roles) {
      this.powerRoleMap.set(role.power1, (
        this.powerRoleMap.get(role.power1) ?? new Set()
      ).add(role));
      this.powerRoleMap.set(role.power2, (
        this.powerRoleMap.get(role.power2) ?? new Set()
      ).add(role));
    }
  }

  get size(): number {
    return this.roleHeap.size;
  }

  has(role: Role): boolean {
    return this.roleHeap.has(role);
  }

  get(role: Role): number | undefined {
    return this.roleHeap.get(role);
  }

  toArray(): Role[] {
    return this.roleHeap.toArray().map(n => n.item);
  }

  peek(): Role | undefined {
    return this.roleHeap.peek()?.item;
  }

  insert(role: Role) {
    if (this.roleHeap.has(role)) throw new Error('Key already exists');

    if (!this.powerHeap.has(role.power1)) {
      this.powerHeap.insert(role.power1, 0);
    }

    if (!this.powerHeap.has(role.power2)) {
      this.powerHeap.insert(role.power2, 0);
    }

    this.roleHeap.insert(
      role,
      this.powerHeap.get(role.power1)!
      + this.powerHeap.get(role.power2)!,
    );
  }

  update(role: Role, value: number) {
    if (!this.roleHeap.has(role)) throw new Error('Key does not exist');

    for (const power of [role.power1, role.power2]) {
      this.powerHeap.adjust(power, value);

      for (const role of this.powerRoleMap.get(power) ?? []) {
        if (this.roleHeap.has(role)) {
          this.roleHeap.update(
            role,
            this.powerHeap.get(role.power1)!
            + this.powerHeap.get(role.power2)!,
          );
        }
      }
    }
  }

  remove(role: Role) {
    if (!this.roleHeap.has(role)) throw new Error('Key does not exist');

    this.roleHeap.remove(role);
  }
}

class PowerLoopMap extends Map<Power, Set<Loop>> {
  constructor(powers: Power[]) {
    super();

    for (const power of powers) {
      this.set(power, new Set());
    }
  }

  hasRoleLoop(role: Role, loop: Loop): boolean {
    return this.get(role.power1)!.has(loop)
      || this.get(role.power2)!.has(loop);
  }

  setRoleLoop(role: Role, loop: Loop): void {
    this.get(role.power1)!.add(loop);
    this.get(role.power2)!.add(loop);
  }
}

class PowerCardsMap extends Map<Power, Set<Card>> {
  constructor(cards: Card[]) {
    super();

    for (const card of cards) {
      const power1 = card.role.power1;
      const power2 = card.role.power2;

      if (!this.has(power1)) {
        this.set(power1, new Set());
      }

      if (!this.has(power2)) {
        this.set(power2, new Set());
      }

      this.get(power1)!.add(card);
      this.get(power2)!.add(card);
    }
  }

  addCard(power: Power, card: Card): void {
    this.get(power)!.add(card);
  }

  removeCard(power: Power, card: Card): void {
    this.get(power)!.delete(card);
  }
}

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
