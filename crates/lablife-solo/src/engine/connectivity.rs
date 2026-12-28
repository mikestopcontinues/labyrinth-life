use crate::board::{card_outer_portal_mask, rotate_portal_mask};
use lablife_rules::graph::{BoardOverlay2, BoardOverlayEntry, resolve_outer_neighbor};
use lablife_rules::hex::ALL_EDGES;
use lablife_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, HexCoord, PlaymatSpec, board_grid_slot,
};

#[cfg(test)]
#[path = "connectivity_tests.rs"]
mod tests;

const BOARD_GRID_CELLS: usize = 24 * 24;
const NO_SLOT_IDX: u8 = 0xFF;

#[derive(Clone, Copy)]
enum BfsNodeKey {
    /// Existing card from `before` at index `bi < self.len <= 128`.
    Existing(usize),
    /// Newly placed overlay coordinate at index `ov_idx < 2` (absent from `before`).
    Added(u8),
}

/// Precomputed path-connectivity summary of `before` built ONCE per `collect_power_targets` or
/// sky-island `collect_play_card_actions` call and reused across every candidate mutation with
/// zero `BoardMap::clone()`, zero heap allocations, and O(1) `board_grid_slot` lookups.
pub(super) struct BeforeConnectivity {
    playmat: Option<PlaymatSpec>,
    len: usize,
    coords: [HexCoord; 128],
    slot_to_idx: [u8; BOARD_GRID_CELLS],
    has_overflow: bool,
    wmasks: [u8; 128],
    connected_edge_mask: [u8; 128],
    comp: [u8; 128],
    comp_size: [u8; 129],
}

impl BeforeConnectivity {
    pub(super) fn new(board: &BoardMap, cards: &[CardDef], playmat: Option<PlaymatSpec>) -> Self {
        let mut coords = [HexCoord::ORIGIN; 128];
        let mut slot_to_idx = [NO_SLOT_IDX; BOARD_GRID_CELLS];
        let mut has_overflow = false;
        let mut wmasks = [0u8; 128];
        let mut len = 0usize;

        for placed in board.values() {
            if len >= coords.len() {
                break;
            }
            coords[len] = placed.coord;
            wmasks[len] = rotate_portal_mask(
                card_outer_portal_mask(cards, placed.card_id),
                placed.rotation,
            );
            if let Some(slot) = board_grid_slot(placed.coord) {
                slot_to_idx[slot] = len as u8;
            } else {
                has_overflow = true;
            }
            len += 1;
        }

        let mut connected_edge_mask = [0u8; 128];
        let mut comp = [0u8; 128];
        let mut comp_size = [0u8; 129];
        let mut queue = [0usize; 128];
        let mut next_comp = 1u8;

        for start in 0..len {
            if comp[start] != 0 {
                continue;
            }
            let cid = next_comp;
            next_comp = next_comp.saturating_add(1);
            comp[start] = cid;
            comp_size[usize::from(cid)] = 1;
            let mut qh = 0usize;
            let mut qt = 1usize;
            queue[0] = start;
            while qh < qt {
                let u = queue[qh];
                qh += 1;
                let umask = wmasks[u];
                if umask == 0 {
                    continue;
                }
                let uc = coords[u];
                for edge in ALL_EDGES {
                    if (umask & (1u8 << edge)) == 0 {
                        continue;
                    }
                    let (nc, target_edge) = resolve_outer_neighbor(uc, edge, playmat);
                    let v = if let Some(slot) = board_grid_slot(nc) {
                        let idx = slot_to_idx[slot];
                        (idx != NO_SLOT_IDX).then_some(usize::from(idx))
                    } else if has_overflow {
                        coords[..len].iter().position(|&x| x == nc)
                    } else {
                        None
                    };
                    if let Some(v) = v
                        && (wmasks[v] & (1u8 << target_edge)) != 0
                    {
                        connected_edge_mask[u] |= 1u8 << edge;
                        if comp[v] == 0 {
                            comp[v] = cid;
                            comp_size[usize::from(cid)] =
                                comp_size[usize::from(cid)].saturating_add(1);
                            queue[qt] = v;
                            qt += 1;
                        }
                    }
                }
            }
        }

        Self {
            playmat,
            len,
            coords,
            slot_to_idx,
            has_overflow,
            wmasks,
            connected_edge_mask,
            comp,
            comp_size,
        }
    }

    #[inline]
    fn idx_of(&self, c: HexCoord) -> Option<usize> {
        if let Some(slot) = board_grid_slot(c) {
            let idx = self.slot_to_idx[slot];
            return (idx != NO_SLOT_IDX).then_some(usize::from(idx));
        }
        if self.has_overflow {
            self.coords[..self.len].iter().position(|&x| x == c)
        } else {
            None
        }
    }

    /// Monotonic path-connectivity validator (Audit Loop 2 H4) evaluated zero-clone via `BoardOverlay2`:
    /// 1. Every `newly_placed_or_rotated` coord present in `after` has >= 1 path-connected neighbor
    ///    (when `after.len() > 1`).
    /// 2. No surviving card that had >= 1 path-connected neighbor in `before` drops to 0 in `after`.
    /// 3. No two surviving cards in the same path-connected component in `before` end up in different
    ///    components in `after` (forbids multi-card island splits while allowing moves next to
    ///    pre-existing eroded/devoured orphans).
    pub(super) fn preserves_with_overlay(
        &self,
        cards: &[CardDef],
        overlay: BoardOverlay2,
        newly_placed_or_rotated: &[HexCoord],
    ) -> bool {
        let playmat = self.playmat;
        let entry_wmask = |e: BoardOverlayEntry| -> (HexCoord, Option<u8>) {
            match e {
                BoardOverlayEntry::Placed {
                    coord,
                    card_id,
                    rotation,
                } => (
                    coord,
                    Some(rotate_portal_mask(
                        card_outer_portal_mask(cards, card_id),
                        rotation,
                    )),
                ),
                BoardOverlayEntry::Removed { coord } => (coord, None),
            }
        };
        let mut ov_entries = [(HexCoord::ORIGIN, None); 2];
        let ov_len = match overlay {
            BoardOverlay2::None => 0,
            BoardOverlay2::One(e0) => {
                ov_entries[0] = entry_wmask(e0);
                1
            }
            BoardOverlay2::Two(e0, e1) => {
                ov_entries[0] = entry_wmask(e0);
                ov_entries[1] = entry_wmask(e1);
                2
            }
        };

        let mut after_len = self.len as isize;
        for i in 0..ov_len {
            if i == 1 && ov_entries[1].0 == ov_entries[0].0 {
                continue;
            }
            let existed = self.idx_of(ov_entries[i].0).is_some();
            match ov_entries[i].1 {
                Some(_) if !existed => after_len += 1,
                None if existed => after_len -= 1,
                _ => {}
            }
        }
        if after_len <= 1 {
            return true;
        }

        let resolve_after = |c: HexCoord| -> Option<(u8, BfsNodeKey)> {
            for (oi, &(ec, wm)) in ov_entries[..ov_len].iter().enumerate() {
                if ec == c {
                    return wm.map(|w| {
                        let key = match self.idx_of(c) {
                            Some(bi) => BfsNodeKey::Existing(bi),
                            None => BfsNodeKey::Added(oi as u8),
                        };
                        (w, key)
                    });
                }
            }
            self.idx_of(c)
                .map(|bi| (self.wmasks[bi], BfsNodeKey::Existing(bi)))
        };

        let has_path_nbr_after = |c: HexCoord| -> bool {
            let Some((wm, _)) = resolve_after(c) else {
                return false;
            };
            if wm == 0 {
                return false;
            }
            for edge in ALL_EDGES {
                if (wm & (1u8 << edge)) == 0 {
                    continue;
                }
                let (nc, te) = resolve_outer_neighbor(c, edge, playmat);
                if let Some((nwm, _)) = resolve_after(nc)
                    && (nwm & (1u8 << te)) != 0
                {
                    return true;
                }
            }
            false
        };

        // Condition 1: every newly placed or rotated coord present in `after` has >= 1 path neighbor.
        for &c in newly_placed_or_rotated {
            if resolve_after(c).is_some() && !has_path_nbr_after(c) {
                return false;
            }
        }

        // Fast-path for in-place single-card rotation/replacement (`Logic` / `Creativity` / sky-island):
        // if every previously connected edge remains open, no edge was lost and Conditions 2 & 3 hold!
        if ov_len == 1
            && let (ec, Some(new_wm)) = ov_entries[0]
            && let Some(bi) = self.idx_of(ec)
            && (new_wm & self.connected_edge_mask[bi]) == self.connected_edge_mask[bi]
        {
            return true;
        }

        // Condition 2: only overlay coords and their 6 outer neighbors can lose a path neighbor.
        for &(ec, _) in &ov_entries[..ov_len] {
            if let Some(bi) = self.idx_of(ec)
                && self.connected_edge_mask[bi] != 0
                && resolve_after(ec).is_some()
                && !has_path_nbr_after(ec)
            {
                return false;
            }
            for edge in ALL_EDGES {
                let (nc, _) = resolve_outer_neighbor(ec, edge, playmat);
                if let Some(ni) = self.idx_of(nc)
                    && self.connected_edge_mask[ni] != 0
                    && resolve_after(nc).is_some()
                    && !has_path_nbr_after(nc)
                {
                    return false;
                }
            }
        }

        // Condition 3: only before-components containing a modified/removed coord can split.
        let mut affected = [0u8; 2];
        let mut affected_len = 0usize;
        for &(ec, _) in &ov_entries[..ov_len] {
            if let Some(bi) = self.idx_of(ec) {
                let cid = self.comp[bi];
                if !affected[..affected_len].contains(&cid) {
                    affected[affected_len] = cid;
                    affected_len += 1;
                }
            }
        }

        for &cid in &affected[..affected_len] {
            let mut surviving = usize::from(self.comp_size[usize::from(cid)]);
            let mut touched_in_cid = 0usize;
            let mut removed_idx = None;
            for i in 0..ov_len {
                if i == 1 && ov_entries[1].0 == ov_entries[0].0 {
                    continue;
                }
                if let Some(bi) = self.idx_of(ov_entries[i].0)
                    && self.comp[bi] == cid
                {
                    touched_in_cid += 1;
                    if ov_entries[i].1.is_none() {
                        surviving = surviving.saturating_sub(1);
                        removed_idx = Some(bi);
                    }
                }
            }
            if surviving <= 1 {
                continue;
            }
            // Removing a degree <= 1 leaf from a connected component cannot disconnect the rest.
            if touched_in_cid == 1
                && let Some(ri) = removed_idx
                && self.connected_edge_mask[ri].count_ones() <= 1
            {
                continue;
            }

            let mut start_opt = None;
            for bi in 0..self.len {
                if self.comp[bi] == cid {
                    let c = self.coords[bi];
                    if let Some((wm, _)) = resolve_after(c) {
                        start_opt = Some((bi, c, wm));
                        break;
                    }
                }
            }
            let Some((start_bi, start_c, start_wm)) = start_opt else {
                continue;
            };

            // Indexed strictly by existing board index (`bi < self.len <= 128`) plus a 2-bit
            // mask for newly added overlay coords (`ov_idx < 2`): zero heap, zero overflow for
            // arbitrary drifted `i16 x i16` coordinates!
            let mut visited_existing = [0u64; 2];
            let mut visited_added = 0u8;
            visited_existing[start_bi >> 6] |= 1u64 << (start_bi & 63);

            let mut queue = [(HexCoord::ORIGIN, 0u8); 130];
            queue[0] = (start_c, start_wm);
            let mut qh = 0usize;
            let mut qt = 1usize;
            let mut reached = 1usize;

            while qh < qt && reached < surviving {
                let (uc, uwm) = queue[qh];
                qh += 1;
                if uwm == 0 {
                    continue;
                }
                for edge in ALL_EDGES {
                    if (uwm & (1u8 << edge)) == 0 {
                        continue;
                    }
                    let (nc, te) = resolve_outer_neighbor(uc, edge, playmat);
                    let Some((nwm, key)) = resolve_after(nc) else {
                        continue;
                    };
                    if (nwm & (1u8 << te)) == 0 {
                        continue;
                    }
                    let opt_bi = match key {
                        BfsNodeKey::Existing(bi) => {
                            let bit = 1u64 << (bi & 63);
                            if (visited_existing[bi >> 6] & bit) != 0 {
                                continue;
                            }
                            visited_existing[bi >> 6] |= bit;
                            Some(bi)
                        }
                        BfsNodeKey::Added(oi) => {
                            let bit = 1u8 << oi;
                            if (visited_added & bit) != 0 {
                                continue;
                            }
                            visited_added |= bit;
                            None
                        }
                    };
                    if let Some(bi) = opt_bi
                        && self.comp[bi] == cid
                    {
                        reached += 1;
                        if reached == surviving {
                            break;
                        }
                    }
                    if qt < queue.len() {
                        queue[qt] = (nc, nwm);
                        qt += 1;
                    }
                }
            }
            if reached < surviving {
                return false;
            }
        }
        true
    }

    #[inline]
    pub(super) fn rotation_preserves(
        &self,
        board: &BoardMap,
        cards: &[CardDef],
        coord: HexCoord,
        rotation: EdgeIdx,
    ) -> bool {
        let Some(placed) = board.get(&coord) else {
            return false;
        };
        let ov = BoardOverlay2::single_placed(coord, placed.card_id, rotation % 6);
        self.preserves_with_overlay(cards, ov, &[coord])
    }

    #[inline]
    pub(super) fn brawn_preserves(
        &self,
        board: &BoardMap,
        cards: &[CardDef],
        from: HexCoord,
        to: HexCoord,
        rotation: EdgeIdx,
    ) -> bool {
        if self.idx_of(to).is_some() {
            return false;
        }
        let Some(placed) = board.get(&from) else {
            return false;
        };
        let ov = BoardOverlay2::Two(
            BoardOverlayEntry::Removed { coord: from },
            BoardOverlayEntry::Placed {
                coord: to,
                card_id: placed.card_id,
                rotation: rotation % 6,
            },
        );
        self.preserves_with_overlay(cards, ov, &[to])
    }

    #[inline]
    pub(super) fn deviance_preserves(
        &self,
        board: &BoardMap,
        cards: &[CardDef],
        coord_a: HexCoord,
        coord_b: HexCoord,
        rotation_a: EdgeIdx,
        rotation_b: EdgeIdx,
    ) -> bool {
        if coord_a == coord_b {
            return false;
        }
        let (Some(pa), Some(pb)) = (board.get(&coord_a), board.get(&coord_b)) else {
            return false;
        };
        let ov = BoardOverlay2::Two(
            BoardOverlayEntry::Placed {
                coord: coord_b,
                card_id: pa.card_id,
                rotation: rotation_a % 6,
            },
            BoardOverlayEntry::Placed {
                coord: coord_a,
                card_id: pb.card_id,
                rotation: rotation_b % 6,
            },
        );
        self.preserves_with_overlay(cards, ov, &[coord_a, coord_b])
    }

    #[inline]
    pub(super) fn creativity_preserves(
        &self,
        cards: &[CardDef],
        hand_card_id: CardId,
        target: HexCoord,
        rotation: EdgeIdx,
    ) -> bool {
        if self.idx_of(target).is_none() {
            return false;
        }
        let ov = BoardOverlay2::single_placed(target, hand_card_id, rotation % 6);
        self.preserves_with_overlay(cards, ov, &[target])
    }

    #[inline]
    pub(super) fn removal_preserves(&self, cards: &[CardDef], coord: HexCoord) -> bool {
        if self.idx_of(coord).is_none() {
            return false;
        }
        let ov = BoardOverlay2::single_removed(coord);
        self.preserves_with_overlay(cards, ov, &[])
    }
}
