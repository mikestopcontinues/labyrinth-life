// import

import type { GamePowerSelect, GameRoleSelect, GameCardSelect, GameTileSelect } from 'db';
import { unseeded, type Random } from 'utils/random';
import { IndexedMinHeap } from './indexedMinHeap';

// types

export type Tile = GameTileSelect;
export type Power = GamePowerSelect;
export type Card = { loop: Loop; role: Role };
export type Loop = GameCardSelect & { value: number };
export type Role = GameRoleSelect & {
  power1: Power;
  power2: Power;
};

// class

export class PowerLoopMap extends Map<Power, Set<Loop>> {
  private powers: readonly Power[];

  constructor(powers: readonly Power[]) {
    super();
    this.powers = powers;

    for (const power of this.powers) {
      this.set(power, new Set());
    }
  }

  hasRoleLoop(role: Role, loop: Loop): boolean {
    return this.get(role.power1)!.has(loop) || this.get(role.power2)!.has(loop);
  }

  setRoleLoop(role: Role, loop: Loop): void {
    this.get(role.power1)!.add(loop);
    this.get(role.power2)!.add(loop);
  }

  deletePowerLoop(power: Power, loop: Loop): void {
    this.get(power)!.delete(loop);
  }

  setPowerLoop(power: Power, loop: Loop): void {
    this.get(power)!.add(loop);
  }

  hasPowerLoop(power: Power, loop: Loop): boolean {
    return this.get(power)!.has(loop);
  }

  override clear(): void {
    for (const power of this.powers) {
      this.get(power)!.clear();
    }
  }
}

export class PowerCardsMap extends Map<Power, Set<Card>> {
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

export class RolePowerHeap {
  roleHeap: IndexedMinHeap<Role>;
  powerHeap: IndexedMinHeap<Power>;
  private powerRoleMap = new Map<Power, Set<Role>>();
  private roles: Role[];
  private rng: Random;

  constructor(roles: Role[], rng: Random = unseeded) {
    this.rng = rng;
    this.roles = this.rng.shuffle(roles);

    this.roleHeap = new IndexedMinHeap([], this.rng);
    this.powerHeap = new IndexedMinHeap([], this.rng);

    for (const role of this.roles) {
      this.insert(role);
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
    return this.roleHeap.toArray().map((n) => n.item);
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

    this.roleHeap.insert(role, this.powerHeap.get(role.power1)! + this.powerHeap.get(role.power2)!);

    this.powerRoleMap.set(role.power1, (this.powerRoleMap.get(role.power1) ?? new Set()).add(role));

    this.powerRoleMap.set(role.power2, (this.powerRoleMap.get(role.power2) ?? new Set()).add(role));
  }

  adjust(role: Role, value: number) {
    if (!this.roleHeap.has(role)) throw new Error('Key does not exist');

    for (const power of [role.power1, role.power2]) {
      this.powerHeap.adjust(power, value);

      for (const linkedRole of this.powerRoleMap.get(power)!) {
        if (this.roleHeap.has(linkedRole)) {
          this.roleHeap.update(
            linkedRole,
            this.powerHeap.get(linkedRole.power1)! + this.powerHeap.get(linkedRole.power2)!,
          );
        }
      }
    }
  }

  remove(role: Role) {
    if (!this.roleHeap.has(role)) throw new Error('Key does not exist');

    this.roleHeap.remove(role);
  }

  clear() {
    this.roles = this.rng.shuffle(this.roles);

    this.roleHeap = new IndexedMinHeap([], this.rng);
    this.powerHeap = new IndexedMinHeap([], this.rng);
    this.powerRoleMap.clear();

    for (const role of this.roles) {
      this.insert(role);
    }
  }
}
