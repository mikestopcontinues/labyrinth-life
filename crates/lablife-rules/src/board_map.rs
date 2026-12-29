use lablife_core::{CardId, EdgeIdx, HexCoord};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedCard {
    pub card_id: CardId,
    pub coord: HexCoord,
    pub rotation: EdgeIdx,
    #[serde(default)]
    pub under_stack: Option<Box<Vec<CardId>>>,
}

impl PlacedCard {
    #[inline]
    pub const fn new(card_id: CardId, coord: HexCoord, rotation: EdgeIdx) -> Self {
        Self {
            card_id,
            coord,
            rotation,
            under_stack: None,
        }
    }

    #[inline]
    pub fn under_stack_slice(&self) -> &[CardId] {
        self.under_stack.as_deref().map_or(&[], Vec::as_slice)
    }

    #[inline]
    pub fn has_under_stack(&self) -> bool {
        self.under_stack.as_deref().is_some_and(|v| !v.is_empty())
    }

    #[inline]
    pub fn push_under_front(&mut self, card_id: CardId) {
        self.under_stack
            .get_or_insert_with(|| Box::new(Vec::with_capacity(2)))
            .insert(0, card_id);
    }

    #[inline]
    pub fn pop_under_front(&mut self) -> Option<CardId> {
        let stack = self.under_stack.as_mut()?;
        if stack.is_empty() {
            return None;
        }
        let id = stack.remove(0);
        if stack.is_empty() {
            self.under_stack = None;
        }
        Some(id)
    }
}

pub const BOARD_GRID_MIN: i16 = -12;
pub const BOARD_GRID_SIZE: usize = 24;
pub const BOARD_GRID_CELLS: usize = BOARD_GRID_SIZE * BOARD_GRID_SIZE;
const BOARD_GRID_EMPTY: u8 = 0xFF;
const BOARD_GRID_OVERFLOW: u8 = 0xFE;

#[inline]
pub fn board_grid_slot(coord: HexCoord) -> Option<usize> {
    let q = coord.q.wrapping_sub(BOARD_GRID_MIN);
    let r = coord.r.wrapping_sub(BOARD_GRID_MIN);
    if (q as u16) < (BOARD_GRID_SIZE as u16) && (r as u16) < (BOARD_GRID_SIZE as u16) {
        Some((q as usize) * BOARD_GRID_SIZE + (r as usize))
    } else {
        None
    }
}

/// Deterministic, O(1)-lookup board storage that maintains exact ascending `(q, r)` iteration order
/// matching `BTreeMap<HexCoord, PlacedCard>` while avoiding B-tree pointer chasing and node allocations.
#[derive(Debug, Clone)]
pub struct BoardMap {
    entries: Vec<PlacedCard>,
    grid: [u8; BOARD_GRID_CELLS],
}

impl Default for BoardMap {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for BoardMap {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries
    }
}

impl Eq for BoardMap {}

impl BoardMap {
    #[inline]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            grid: [BOARD_GRID_EMPTY; BOARD_GRID_CELLS],
        }
    }

    #[inline]
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            entries: Vec::with_capacity(cap),
            grid: [BOARD_GRID_EMPTY; BOARD_GRID_CELLS],
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[inline]
    fn entry_index(&self, coord: HexCoord) -> Option<usize> {
        if let Some(slot) = board_grid_slot(coord) {
            let idx = self.grid[slot];
            if idx == BOARD_GRID_EMPTY {
                return None;
            }
            if idx < BOARD_GRID_OVERFLOW {
                return Some(idx as usize);
            }
        }
        self.entries.binary_search_by_key(&coord, |e| e.coord).ok()
    }

    #[inline]
    pub fn contains_key(&self, coord: &HexCoord) -> bool {
        self.entry_index(*coord).is_some()
    }

    #[inline]
    pub fn get(&self, coord: &HexCoord) -> Option<&PlacedCard> {
        self.entry_index(*coord).map(|i| &self.entries[i])
    }

    #[inline]
    pub fn get_mut(&mut self, coord: &HexCoord) -> Option<&mut PlacedCard> {
        self.entry_index(*coord).map(|i| &mut self.entries[i])
    }

    #[inline]
    fn refresh_grid_from(&mut self, start: usize) {
        for i in start..self.entries.len() {
            if let Some(slot) = board_grid_slot(self.entries[i].coord) {
                self.grid[slot] = if i < (BOARD_GRID_OVERFLOW as usize) {
                    i as u8
                } else {
                    BOARD_GRID_OVERFLOW
                };
            }
        }
    }

    pub fn insert(&mut self, coord: HexCoord, mut card: PlacedCard) -> Option<PlacedCard> {
        card.coord = coord;
        if let Some(idx) = self.entry_index(coord) {
            return Some(std::mem::replace(&mut self.entries[idx], card));
        }
        let pos = match self.entries.binary_search_by_key(&coord, |e| e.coord) {
            Ok(i) => return Some(std::mem::replace(&mut self.entries[i], card)),
            Err(p) => p,
        };
        self.entries.insert(pos, card);
        self.refresh_grid_from(pos);
        None
    }

    pub fn remove(&mut self, coord: &HexCoord) -> Option<PlacedCard> {
        let pos = self.entry_index(*coord)?;
        let removed = self.entries.remove(pos);
        if let Some(slot) = board_grid_slot(removed.coord) {
            self.grid[slot] = BOARD_GRID_EMPTY;
        }
        self.refresh_grid_from(pos);
        Some(removed)
    }

    pub fn clear(&mut self) {
        for e in &self.entries {
            if let Some(slot) = board_grid_slot(e.coord) {
                self.grid[slot] = BOARD_GRID_EMPTY;
            }
        }
        self.entries.clear();
    }

    #[inline]
    pub fn copy_from(&mut self, source: &Self) {
        self.entries.clone_from(&source.entries);
        self.grid = source.grid;
    }

    #[inline]
    pub fn keys(&self) -> impl Iterator<Item = &HexCoord> {
        self.entries.iter().map(|e| &e.coord)
    }

    #[inline]
    pub fn values(&self) -> std::slice::Iter<'_, PlacedCard> {
        self.entries.iter()
    }

    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = (&HexCoord, &PlacedCard)> {
        self.entries.iter().map(|e| (&e.coord, e))
    }
}

impl<'a> IntoIterator for &'a BoardMap {
    type Item = (&'a HexCoord, &'a PlacedCard);
    type IntoIter = std::iter::Map<
        std::slice::Iter<'a, PlacedCard>,
        fn(&'a PlacedCard) -> (&'a HexCoord, &'a PlacedCard),
    >;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        fn pair(p: &PlacedCard) -> (&HexCoord, &PlacedCard) {
            (&p.coord, p)
        }
        self.entries.iter().map(pair)
    }
}
