use super::get_world_tile_type;
use crate::hex::{ccw_edge, cw_edge, neighbor_coord, opposite_edge};
use crate::types::{BoardMap, CardDef, EdgeIdx, HexCoord, Portal, TilePos};
use std::collections::{BTreeMap, HashSet, VecDeque};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StealthDestination {
    pub dest: TilePos,
    pub entered_coords: Vec<HexCoord>,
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

    let mut visited_white: HashSet<(HexCoord, EdgeIdx)> = HashSet::new();
    let mut queue: VecDeque<((HexCoord, EdgeIdx), Vec<HexCoord>)> = VecDeque::new();

    if start_type.has_white_region() {
        let node = (start_pos.coord, start_pos.world_edge);
        if visited_white.insert(node) {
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
                if visited_white.insert(node) {
                    queue.push_back((node, vec![n_coord]));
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
                if visited_white.insert(next_node) {
                    queue.push_back((next_node, entered.clone()));
                }
            }
        }

        if t.white_touches_cw() {
            let next = cw_edge(world_edge);
            let next_type = get_world_tile_type(placed, cards, next);
            if next_type.white_touches_ccw() {
                let next_node = (card_coord, next);
                if visited_white.insert(next_node) {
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
                        if visited_white.insert(next_node) {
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
