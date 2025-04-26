// import

import { unseeded } from 'utils/random';

// types

type HeapNode<T> = {
  item: T;
  value: number;
  index: number;
};

// class

export class IndexedMinHeap<T> {
  private heap: Array<HeapNode<T>> = [];
  private map: Map<T, HeapNode<T>> = new Map();

  constructor(items: T[] = []) {
    items.forEach(item => this.insert(item, 0));
  }

  get size(): number {
    return this.map.size;
  }

  has(item: T): boolean {
    return this.map.has(item);
  }

  get(item: T): number | undefined {
    return this.map.get(item)?.value;
  }

  peek(n = 0): HeapNode<T> | undefined {
    if (this.heap.length === 0) return undefined;

    if (n === 0) {
      // easy case
      return { ...this.heap[0]! };
    }

    let last;
    const found = [];

    for (let i = 0; i < n && !!this.size; i++) {
      found.push(this.pop()!);
      last = found.at(-1);
    }

    for (const item of found) {
      this.insert(item.item, item.value);
    }

    return last;
  }

  pop(): HeapNode<T> | undefined {
    if (this.heap.length === 0) return undefined;
    const min = this.heap[0]!;
    const last = this.heap.length - 1;

    if (last > 0) {
      this.swap(0, last);
      this.heapifyDown(0);
    }

    this.map.delete(min.item);
    return min;
  }

  getOrdered(): HeapNode<T>[] {
    return unseeded.shuffle(this.heap.slice())
      .sort((a, b) => a.value - b.value);
  }

  insert(item: T, value: number) {
    if (this.map.has(item)) throw new Error('Key already exists');
    const index = this.heap.length;
    const node: HeapNode<T> = { item, value, index };
    this.heap.push(node);
    this.map.set(item, node);
    this.heapifyUp(index);
  }

  update(item: T, value: number) {
    const entry = this.map.get(item);
    if (!entry) throw new Error('Key does not exist');
    const index = entry.index;
    const oldValue = this.heap[index]!.value;
    this.heap[index]!.value = value;
    entry.value = value;

    if (value < oldValue) {
      this.heapifyUp(index);
    } else {
      this.heapifyDown(index);
    }
  }

  adjust(item: T, value: number) {
    const entry = this.map.get(item);
    if (!entry) throw new Error('Key does not exist');
    const index = entry.index;
    const oldValue = this.heap[index]!.value;
    this.heap[index]!.value += value;
    entry.value += value;

    if (value < oldValue) {
      this.heapifyUp(index);
    } else {
      this.heapifyDown(index);
    }
  }

  remove(item: T) {
    const entry = this.map.get(item);
    if (!entry) throw new Error('Key does not exist');
    const index = entry.index;
    const last = this.heap.length - 1;

    if (index !== last) {
      this.swap(index, last);
    }

    const value = this.heap.pop();
    this.map.delete(item);

    if (index !== last) {
      this.heapifyUp(index);
      this.heapifyDown(index);
    }

    return value;
  }

  private swap(i: number, j: number) {
    const temp = this.heap[i]!;
    this.heap[i] = this.heap[j]!;
    this.heap[j] = temp;
    this.map.get(this.heap[i].item)!.index = i;
    this.map.get(this.heap[j].item)!.index = j;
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
      if (left < n && this.heap[left]!.value < this.heap[smallest]!.value) smallest = left;
      if (right < n && this.heap[right]!.value < this.heap[smallest]!.value) smallest = right;
      if (smallest === index) break;
      this.swap(index, smallest);
      index = smallest;
    }
  }
}
