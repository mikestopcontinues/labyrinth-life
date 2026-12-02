// import

import { describe, test, expect } from 'vitest';
import {
  PowerCardsMap,
  PowerLoopMap,
  RolePowerHeap,
  type Card,
  type Loop,
  type Power,
  type Role,
} from './pairGameCardModels';

// vars

const powers = [
  { id: 0, name: 'brawn', blurb: '', color_id: 0 },
  { id: 1, name: 'charm', blurb: '', color_id: 0 },
  { id: 2, name: 'command', blurb: '', color_id: 0 },
] satisfies [Power, Power, Power];

const role01 = { id: 0, power1: powers[0], power2: powers[1] } as Role;
const role02 = { id: 1, power1: powers[0], power2: powers[2] } as Role;
const role12 = { id: 2, power1: powers[1], power2: powers[2] } as Role;

const role10 = { id: 3, power1: powers[1], power2: powers[0] } as Role;

const loops = [
  { id: 0, value: 1 },
  { id: 1, value: 2 },
  { id: 2, value: 3 },
] as [Loop, Loop, Loop];

// test

describe('PowerLoopMap', () => {
  test('basic test', () => {
    const map = new PowerLoopMap(powers);

    expect(map.hasRoleLoop(role01, loops[0])).toBe(false);
    map.setRoleLoop(role01, loops[0]);
    expect(map.hasRoleLoop(role01, loops[0])).toBe(true);
    expect(map.hasRoleLoop(role10, loops[0])).toBe(true);
    expect(map.hasRoleLoop(role02, loops[0])).toBe(true);
  });
});

describe('PowerCardsMap', () => {
  test('basic test', () => {
    const cards = [
      { loop: loops[0], role: role01 },
      { loop: loops[1], role: role02 },
    ] satisfies [Card, Card];
    const map = new PowerCardsMap(cards);

    expect(map.get(powers[0])!.size).toBe(2);
    expect(map.get(powers[1])!.size).toBe(1);
    expect(map.get(powers[2])!.size).toBe(1);

    map.addCard(powers[1], { loop: loops[2], role: role12 });
    map.removeCard(powers[2], cards[1]);

    expect(map.get(powers[0])!.size).toBe(2);
    expect(map.get(powers[1])!.size).toBe(2);
    expect(map.get(powers[2])!.size).toBe(0);
  });
});

describe('RolePowerHeap', () => {
  test('basic test', () => {
    const heap = new RolePowerHeap([role01, role02, role12]);
    expect(heap.size).toBe(3);
    expect(heap.has(role01)).toBe(true);
    expect(heap.get(role01)).toBe(0);

    heap.remove(role01);
    expect(heap.size).toBe(2);
    expect(() => heap.adjust(role01, 1)).toThrowError();
    expect(() => heap.remove(role01)).toThrowError();

    heap.insert(role01);
    heap.adjust(role01, 1);
    heap.adjust(role02, 2);
    expect(heap.peek()).toBe(role12);
    expect(() => heap.insert(role01)).toThrowError();

    const ids = heap.toArray().map((role) => role.id);
    expect(ids).toEqual([role12.id, role01.id, role02.id]);
  });
});
