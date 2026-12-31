use super::{get_card_tiles, get_world_tile_type, resolve_outer_neighbor};
use crate::hex::{ALL_EDGES, ccw_edge, cw_edge, neighbor_coord, opposite_edge};
use crate::types::{
    BoardMap, CardDef, EdgeIdx, HexCoord, PlaymatSpec, Portal, StealthMode, TilePos,
};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StealthDestination {
    pub dest: TilePos,
    pub entered_coords: Vec<HexCoord>,
}

/// Compact 256-bit card-index bitset for subset-dominance pruning when `allow_revisit_card == false`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CardBitset([u64; 4]);

impl CardBitset {
    #[inline]
    fn set(&mut self, idx: usize) {
        if idx < 256 {
            self.0[idx >> 6] |= 1u64 << (idx & 63);
        }
    }

    #[inline]
    const fn and(self, other: Self) -> Self {
        Self([
            self.0[0] & other.0[0],
            self.0[1] & other.0[1],
            self.0[2] & other.0[2],
            self.0[3] & other.0[3],
        ])
    }

    #[inline]
    const fn is_subset_of(self, other: Self) -> bool {
        (self.0[0] & !other.0[0]) == 0
            && (self.0[1] & !other.0[1]) == 0
            && (self.0[2] & !other.0[2]) == 0
            && (self.0[3] & !other.0[3]) == 0
    }
}

const MAX_ANTICHAIN_PER_NODE: usize = 64;

/// Marks every card that has >= 2 distinct white-adjacent entry groups (multiple disconnected
/// intra-card white components or a white component plus an enterable `Fork` outer portal).
/// Only entering such "split" cards can prevent an earlier path to `(coord, edge)` from subsuming
/// an alternative path that avoids those cards.
fn compute_split_card_index(
    board: &BoardMap,
    cards: &[CardDef],
) -> (HashMap<HexCoord, usize>, CardBitset) {
    let mut coord_to_idx = HashMap::with_capacity(board.len());
    let mut split_mask = CardBitset::default();
    if board.len() > 256 {
        return (coord_to_idx, split_mask);
    }
    for (idx, &coord) in board.keys().enumerate() {
        coord_to_idx.insert(coord, idx);
    }
    for (&coord, placed) in board {
        let mut comp = [None::<u8>; 6];
        let mut next_comp = 0u8;
        for start_e in ALL_EDGES {
            if comp[start_e as usize].is_some() {
                continue;
            }
            if !get_world_tile_type(placed, cards, start_e).has_white_region() {
                continue;
            }
            let cid = next_comp;
            next_comp += 1;
            let mut stack = [0u8; 6];
            let mut sp = 1usize;
            stack[0] = start_e;
            comp[start_e as usize] = Some(cid);
            while sp > 0 {
                sp -= 1;
                let e = stack[sp];
                let t = get_world_tile_type(placed, cards, e);
                if t.white_touches_ccw() {
                    let prev = ccw_edge(e);
                    if comp[prev as usize].is_none()
                        && get_world_tile_type(placed, cards, prev).white_touches_cw()
                    {
                        comp[prev as usize] = Some(cid);
                        stack[sp] = prev;
                        sp += 1;
                    }
                }
                if t.white_touches_cw() {
                    let next = cw_edge(e);
                    if comp[next as usize].is_none()
                        && get_world_tile_type(placed, cards, next).white_touches_ccw()
                    {
                        comp[next as usize] = Some(cid);
                        stack[sp] = next;
                        sp += 1;
                    }
                }
            }
        }

        let mut enterable_comps = 0u8;
        let mut enterable_forks = 0u32;
        for e in ALL_EDGES {
            let n_coord = neighbor_coord(coord, e);
            let Some(neighbor) = board.get(&n_coord) else {
                continue;
            };
            if !get_world_tile_type(neighbor, cards, opposite_edge(e)).white_touches_outer() {
                continue;
            }
            let t = get_world_tile_type(placed, cards, e);
            if t.white_touches_outer() || t.has_outer_portal() {
                if let Some(cid) = comp[e as usize] {
                    enterable_comps |= 1u8 << cid;
                } else {
                    enterable_forks += 1;
                }
            }
        }
        if enterable_comps.count_ones() + enterable_forks >= 2
            && let Some(&idx) = coord_to_idx.get(&coord)
        {
            split_mask.set(idx);
        }
    }
    (coord_to_idx, split_mask)
}

enum WhiteVisited {
    AllowRevisit(HashSet<(HexCoord, EdgeIdx)>),
    NoRevisitBitset {
        coord_to_idx: HashMap<HexCoord, usize>,
        split_mask: CardBitset,
        antichains: HashMap<(HexCoord, EdgeIdx), Vec<CardBitset>>,
    },
    NoRevisitFallback(HashSet<((HexCoord, EdgeIdx), Vec<HexCoord>)>),
}

impl WhiteVisited {
    fn new(board: &BoardMap, cards: &[CardDef], allow_revisit_card: bool) -> Self {
        if allow_revisit_card {
            Self::AllowRevisit(HashSet::new())
        } else if board.len() <= 256 {
            let (coord_to_idx, split_mask) = compute_split_card_index(board, cards);
            Self::NoRevisitBitset {
                coord_to_idx,
                split_mask,
                antichains: HashMap::new(),
            }
        } else {
            Self::NoRevisitFallback(HashSet::new())
        }
    }

    fn try_visit(&mut self, node: (HexCoord, EdgeIdx), entered: &[HexCoord]) -> bool {
        match self {
            Self::AllowRevisit(set) => set.insert(node),
            Self::NoRevisitBitset {
                coord_to_idx,
                split_mask,
                antichains,
            } => {
                let mut full_mask = CardBitset::default();
                for c in entered {
                    if let Some(&idx) = coord_to_idx.get(c) {
                        full_mask.set(idx);
                    }
                }
                let dom_mask = full_mask.and(*split_mask);
                let list = antichains.entry(node).or_default();
                if list.iter().any(|&prev| prev.is_subset_of(dom_mask)) {
                    return false;
                }
                list.retain(|&prev| !dom_mask.is_subset_of(prev));
                if list.len() >= MAX_ANTICHAIN_PER_NODE {
                    return false;
                }
                list.push(dom_mask);
                true
            }
            Self::NoRevisitFallback(set) => {
                let mut sorted = entered.to_vec();
                sorted.sort_unstable();
                set.insert((node, sorted))
            }
        }
    }
}

/// Computes all valid STEALTH shortcuts through unmarked white space adjacent to `start_pos`.
pub fn get_stealth_shortcuts(
    board: &BoardMap,
    cards: &[CardDef],
    start_pos: TilePos,
    allow_revisit_card: bool,
) -> Vec<StealthDestination> {
    let Some(start_placed) = board.get(&start_pos.coord) else {
        return Vec::new();
    };
    let start_type = get_world_tile_type(start_placed, cards, start_pos.world_edge);

    let mut visited_white = WhiteVisited::new(board, cards, allow_revisit_card);
    let mut queue: VecDeque<((HexCoord, EdgeIdx), Vec<HexCoord>)> = VecDeque::new();

    if start_type.has_white_region() {
        let node = (start_pos.coord, start_pos.world_edge);
        if visited_white.try_visit(node, &[]) {
            queue.push_back((node, Vec::new()));
        }
    }

    if start_pos.portal == Portal::Outer {
        let n_coord = neighbor_coord(start_placed.coord, start_pos.world_edge);
        if let Some(neighbor) = board.get(&n_coord) {
            let opp = opposite_edge(start_pos.world_edge);
            let n_type = get_world_tile_type(neighbor, cards, opp);
            if n_type.white_touches_outer() {
                let node = (n_coord, opp);
                let entered = vec![n_coord];
                if visited_white.try_visit(node, &entered) {
                    queue.push_back((node, entered));
                }
            }
        }
    }

    let mut dest_map: BTreeMap<TilePos, StealthDestination> = BTreeMap::new();
    let mut record_dest = |dest: TilePos, entered: &[HexCoord]| {
        if dest == start_pos {
            return;
        }
        dest_map.entry(dest).or_insert_with(|| StealthDestination {
            dest,
            entered_coords: entered.to_vec(),
        });
    };

    while let Some(((card_coord, world_edge), entered)) = queue.pop_front() {
        let Some(placed) = board.get(&card_coord) else {
            continue;
        };
        let t = get_world_tile_type(placed, cards, world_edge);

        for &portal in t.portals() {
            record_dest(
                TilePos {
                    coord: card_coord,
                    world_edge,
                    portal,
                },
                &entered,
            );
        }

        if t.white_touches_ccw() {
            let prev = ccw_edge(world_edge);
            let prev_type = get_world_tile_type(placed, cards, prev);
            if prev_type.white_touches_cw() {
                let next_node = (card_coord, prev);
                if visited_white.try_visit(next_node, &entered) {
                    queue.push_back((next_node, entered.clone()));
                }
            }
        }

        if t.white_touches_cw() {
            let next = cw_edge(world_edge);
            let next_type = get_world_tile_type(placed, cards, next);
            if next_type.white_touches_ccw() {
                let next_node = (card_coord, next);
                if visited_white.try_visit(next_node, &entered) {
                    queue.push_back((next_node, entered.clone()));
                }
            }
        }

        if t.white_touches_outer() {
            let n_coord = neighbor_coord(placed.coord, world_edge);
            if let Some(neighbor) = board.get(&n_coord) {
                let is_revisit = !allow_revisit_card
                    && (n_coord == start_pos.coord || entered.contains(&n_coord));
                if !is_revisit {
                    let opp = opposite_edge(world_edge);
                    let n_type = get_world_tile_type(neighbor, cards, opp);
                    let mut next_entered = entered.clone();
                    if next_entered.last() != Some(&n_coord) {
                        next_entered.push(n_coord);
                    }
                    if n_type.white_touches_outer() {
                        let next_node = (n_coord, opp);
                        if visited_white.try_visit(next_node, &next_entered) {
                            queue.push_back((next_node, next_entered));
                        }
                    } else if n_type.has_outer_portal() {
                        record_dest(
                            TilePos {
                                coord: n_coord,
                                world_edge: opp,
                                portal: Portal::Outer,
                            },
                            &next_entered,
                        );
                    }
                }
            }
        }
    }

    dest_map.into_values().collect()
}

fn push_same_card_destinations(
    board: &BoardMap,
    cards: &[CardDef],
    start_pos: TilePos,
    dest_map: &mut BTreeMap<TilePos, StealthDestination>,
) {
    let Some(placed) = board.get(&start_pos.coord) else {
        return;
    };
    for dest in get_card_tiles(placed, cards) {
        if dest != start_pos {
            dest_map.entry(dest).or_insert_with(|| StealthDestination {
                dest,
                entered_coords: Vec::new(),
            });
        }
    }
}

/// Computes all valid `Power::Stealth` destinations under the configured `StealthMode`.
/// Preserves `get_stealth_shortcuts` unchanged for `lablife-solo`.
pub fn get_stealth_destinations(
    board: &BoardMap,
    cards: &[CardDef],
    start_pos: TilePos,
    mode: StealthMode,
    playmat_spec: Option<PlaymatSpec>,
) -> Vec<StealthDestination> {
    match mode {
        StealthMode::WhiteOnly => get_stealth_shortcuts(board, cards, start_pos, true),
        StealthMode::WhiteOrSameCard => {
            let white = get_stealth_shortcuts(board, cards, start_pos, true);
            if !white.is_empty() {
                return white;
            }
            let mut dest_map = BTreeMap::new();
            push_same_card_destinations(board, cards, start_pos, &mut dest_map);
            dest_map.into_values().collect()
        }
        StealthMode::SameCardOnly => {
            let mut dest_map = BTreeMap::new();
            push_same_card_destinations(board, cards, start_pos, &mut dest_map);
            dest_map.into_values().collect()
        }
        StealthMode::LocalTeleport => {
            let mut dest_map = BTreeMap::new();
            push_same_card_destinations(board, cards, start_pos, &mut dest_map);
            for edge in ALL_EDGES {
                let (n_coord, _) = resolve_outer_neighbor(start_pos.coord, edge, playmat_spec);
                if n_coord == start_pos.coord {
                    continue;
                }
                let Some(n_placed) = board.get(&n_coord) else {
                    continue;
                };
                for dest in get_card_tiles(n_placed, cards) {
                    dest_map.entry(dest).or_insert_with(|| StealthDestination {
                        dest,
                        entered_coords: vec![n_coord],
                    });
                }
            }
            dest_map.into_values().collect()
        }
    }
}
