//! Generic O(log n) indexed min-heap supporting priority updates, adjustments, and removals.

use std::collections::HashMap;
use std::hash::Hash;

#[derive(Debug, Clone)]
struct HeapEntry<K> {
    key: K,
    priority: i32,
}

#[derive(Debug, Clone)]
pub struct IndexedMinHeap<K> {
    heap: Vec<HeapEntry<K>>,
    index_by_key: HashMap<K, usize>,
}

impl<K: Eq + Hash + Clone> Default for IndexedMinHeap<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Hash + Clone> IndexedMinHeap<K> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            heap: Vec::new(),
            index_by_key: HashMap::new(),
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.heap.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    #[must_use]
    pub fn contains(&self, key: &K) -> bool {
        self.index_by_key.contains_key(key)
    }

    #[must_use]
    pub fn get(&self, key: &K) -> Option<i32> {
        let &idx = self.index_by_key.get(key)?;
        self.heap.get(idx).map(|e| e.priority)
    }

    pub fn insert(&mut self, key: K, priority: i32) -> bool {
        if self.index_by_key.contains_key(&key) {
            return false;
        }
        let idx = self.heap.len();
        self.index_by_key.insert(key.clone(), idx);
        self.heap.push(HeapEntry { key, priority });
        self.sift_up(idx);
        true
    }

    pub fn pop(&mut self) -> Option<(K, i32)> {
        if self.heap.is_empty() {
            return None;
        }
        let min = self.heap.swap_remove(0);
        self.index_by_key.remove(&min.key);
        if let Some(first) = self.heap.first() {
            self.index_by_key.insert(first.key.clone(), 0);
            self.sift_down(0);
        }
        Some((min.key, min.priority))
    }

    pub fn adjust(&mut self, key: &K, delta: i32) -> bool {
        let Some(&idx) = self.index_by_key.get(key) else {
            return false;
        };
        let old = self.heap[idx].priority;
        let next = old.saturating_add(delta);
        self.heap[idx].priority = next;
        if next < old {
            self.sift_up(idx);
        } else if next > old {
            self.sift_down(idx);
        }
        true
    }

    pub fn remove(&mut self, key: &K) -> Option<i32> {
        let idx = self.index_by_key.remove(key)?;
        let last_idx = self.heap.len() - 1;
        let removed = self.heap.swap_remove(idx);
        if idx < last_idx {
            let moved_key = self.heap[idx].key.clone();
            self.index_by_key.insert(moved_key, idx);
            let old_idx = idx;
            let up_idx = self.sift_up(idx);
            if up_idx == old_idx {
                self.sift_down(idx);
            }
        }
        Some(removed.priority)
    }

    fn sift_up(&mut self, mut idx: usize) -> usize {
        while idx > 0 {
            let parent = (idx - 1) / 2;
            if self.heap[idx].priority >= self.heap[parent].priority {
                break;
            }
            self.swap_entries(idx, parent);
            idx = parent;
        }
        idx
    }

    fn sift_down(&mut self, mut idx: usize) {
        let n = self.heap.len();
        loop {
            let left = 2 * idx + 1;
            let right = 2 * idx + 2;
            let mut smallest = idx;
            if left < n && self.heap[left].priority < self.heap[smallest].priority {
                smallest = left;
            }
            if right < n && self.heap[right].priority < self.heap[smallest].priority {
                smallest = right;
            }
            if smallest == idx {
                break;
            }
            self.swap_entries(idx, smallest);
            idx = smallest;
        }
    }

    fn swap_entries(&mut self, i: usize, j: usize) {
        self.heap.swap(i, j);
        self.index_by_key.insert(self.heap[i].key.clone(), i);
        self.index_by_key.insert(self.heap[j].key.clone(), j);
    }
}
