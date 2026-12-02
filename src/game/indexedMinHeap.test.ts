// import

import { describe, test, expect } from 'vitest';
import { IndexedMinHeap } from './indexedMinHeap';

// test

describe('IndexedMinHeap', () => {
  test('constructs empty', () => {
    const heap = new IndexedMinHeap<string>();
    expect(heap.size).toBe(0);
    expect(heap.peek()).toBeUndefined();
    expect(heap.pop()).toBeUndefined();
  });

  test('constructs with items', () => {
    const heap = new IndexedMinHeap(['a', 'b', 'c']);
    expect(heap.size).toBe(3);
    expect(heap.has('a')).toBe(true);
    expect(heap.get('a')).toBe(0);
    expect(heap.get('b')).toBe(0);
    expect(heap.get('c')).toBe(0);
  });

  test('insert and pop maintains min-heap', () => {
    const heap = new IndexedMinHeap<string>();
    heap.insert('a', 5);
    heap.insert('b', 2);
    heap.insert('c', 8);
    heap.insert('d', 1);

    expect(heap.size).toBe(4);
    expect(heap.peek()?.item).toBe('d');
    expect(heap.pop()?.item).toBe('d');
    expect(heap.pop()?.item).toBe('b');
    expect(heap.pop()?.item).toBe('a');
    expect(heap.pop()?.item).toBe('c');
    expect(heap.pop()).toBeUndefined();
    expect(heap.size).toBe(0);
  });

  test('peek() returns min without removing', () => {
    const heap = new IndexedMinHeap<string>();
    heap.insert('a', 5);
    heap.insert('b', 2);
    heap.insert('d', 1);

    expect(heap.peek()?.item).toBe('d');
  });

  test('insert throws on duplicate', () => {
    const heap = new IndexedMinHeap<string>();
    heap.insert('a', 1);
    expect(() => heap.insert('a', 2)).toThrowError();
  });

  test('update changes value and reorders', () => {
    const heap = new IndexedMinHeap<string>();
    heap.insert('a', 5);
    heap.insert('b', 2);
    heap.insert('c', 8);

    heap.update('c', 1);
    expect(heap.peek()?.item).toBe('c');
    heap.update('c', 10);
    expect(heap.peek()?.item).toBe('b');
  });

  test('update throws if item not present', () => {
    const heap = new IndexedMinHeap<string>();
    expect(() => heap.update('x', 1)).toThrowError();
  });

  test('adjust increases and decreases value', () => {
    const heap = new IndexedMinHeap<string>();
    heap.insert('a', 5);
    heap.insert('b', 2);

    heap.adjust('a', -4); // a: 1
    expect(heap.peek()?.item).toBe('a');
    heap.adjust('a', 10); // a: 11
    expect(heap.peek()?.item).toBe('b');
  });

  test('adjust throws if item not present', () => {
    const heap = new IndexedMinHeap<string>();
    expect(() => heap.adjust('x', 1)).toThrowError();
  });

  test('remove deletes item and reorders', () => {
    const heap = new IndexedMinHeap<string>();
    heap.insert('a', 5);
    heap.insert('b', 2);
    heap.insert('c', 8);

    heap.remove('b');
    expect(heap.size).toBe(2);
    expect(heap.has('b')).toBe(false);
    expect(heap.peek()?.item).toBe('a');
    heap.remove('a');
    expect(heap.peek()?.item).toBe('c');
    heap.remove('c');
    expect(heap.size).toBe(0);
  });

  test('remove throws if item not present', () => {
    const heap = new IndexedMinHeap<string>();
    expect(() => heap.remove('x')).toThrowError();
  });

  test('toArray returns all nodes in value order', () => {
    const heap = new IndexedMinHeap<string>();
    heap.insert('a', 5);
    heap.insert('b', 2);
    heap.insert('c', 8);
    heap.insert('d', 1);

    const ordered = heap.toArray();
    const values = ordered.map((n) => n.value);
    expect(values).toEqual([1, 2, 5, 8]);
    const items = ordered.map((n) => n.item);
    expect(items).toContain('a');
    expect(items).toContain('b');
    expect(items).toContain('c');
    expect(items).toContain('d');
  });

  test('has and get work as expected', () => {
    const heap = new IndexedMinHeap<string>();
    heap.insert('a', 5);
    expect(heap.has('a')).toBe(true);
    expect(heap.has('b')).toBe(false);
    expect(heap.get('a')).toBe(5);
    expect(heap.get('b')).toBeUndefined();
  });
});
