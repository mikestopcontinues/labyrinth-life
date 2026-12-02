// import

import { isNum } from 'utils/rambo';
import { unseeded, type Random } from 'utils/random';

// types

type HeapNode<T> = {
  readonly item: T;
  value: number;
};

// class

export class IndexedMinHeap<T> {
  private heap: Array<HeapNode<T>> = [];
  private map: Map<T, number> = new Map();
  private rng: Random;

  constructor(items: T[] = [], rng: Random = unseeded) {
    this.rng = rng;
    items.forEach(item => this.insert(item, 0));
  }

  get size(): number {
    return this.map.size;
  }

  has(item: T): boolean {
    return this.map.has(item);
  }

  get(item: T): number | undefined {
    const index = this.map.get(item)!;
    return this.heap[index]?.value;
  }

  toArray(): HeapNode<T>[] {
    return this.rng.shuffle(this.heap.slice())
      .sort((a, b) => a.value - b.value);
  }

  peek(): HeapNode<T> | undefined {
    return this.heap[0] ? { ...this.heap[0] } : undefined;
  }

  pop(): HeapNode<T> | undefined {
    if (this.heap.length === 0) return undefined;

    const min = this.heap[0]!;
    const last = this.heap.pop()!;
    this.map.delete(min.item);

    if (this.heap.length > 0) {
      this.heap[0] = last;
      this.map.set(last.item, 0);
      this.heapifyDown(0);
    }

    return min;
  }

  insert(item: T, value: number): void {
    if (this.map.has(item)) throw new Error('Key already exists');

    const index = this.heap.length;
    this.heap.push({ item, value });
    this.map.set(item, this.heap.length - 1);
    this.heapifyUp(index);
  }

  update(item: T, value: number): void {
    const index = this.map.get(item);
    if (!isNum(index)) throw new Error('Key does not exist');

    const oldValue = this.heap[index]!.value;
    this.heap[index]!.value = value;

    if (value < oldValue) {
      this.heapifyUp(index);
    } else if (value > oldValue) {
      this.heapifyDown(index);
    }
  }

  adjust(item: T, value: number) {
    const index = this.map.get(item);
    if (!isNum(index)) throw new Error('Key does not exist');

    const oldValue = this.heap[index]!.value;
    this.heap[index]!.value += value;

    if (this.heap[index]!.value < oldValue) {
      this.heapifyUp(index);
    } else {
      this.heapifyDown(index);
    }
  }

  remove(item: T): void {
    const index = this.map.get(item);
    if (!isNum(index)) throw new Error('Key does not exist');

    const lastIdx = this.heap.length - 1;

    if (index === lastIdx) {
      this.heap.pop();
      this.map.delete(item);
      return;
    }

    this.swap(index, lastIdx);
    this.heap.pop();
    this.map.delete(item);

    const entry = this.heap[index];
    this.heapifyUp(index);

    if (this.heap[index] === entry) {
      this.heapifyDown(index);
    }
  }

  private heapifyUp(index: number) {
    while (index > 0) {
      const parent = Math.floor((index - 1) / 2);
      if (this.heap[index]!.value >= this.heap[parent]!.value) break;

      this.swap(index, parent);
      index = parent;
    }
  }

  private heapifyDown(index: number) {
    const n = this.heap.length;

    while (true) {
      let smallest = index;
      const left = 2 * index + 1;
      const right = 2 * index + 2;

      if (left < n && this.heap[left]!.value < this.heap[smallest]!.value) {
        smallest = left;
      }

      if (right < n && this.heap[right]!.value < this.heap[smallest]!.value) {
        smallest = right;
      }

      if (smallest === index) break;

      this.swap(index, smallest);
      index = smallest;
    }
  }

  private swap(i: number, j: number) {
    [this.heap[i], this.heap[j]] = [this.heap[j]!, this.heap[i]!];
    this.map.set(this.heap[i].item, i);
    this.map.set(this.heap[j].item, j);
  }
}
