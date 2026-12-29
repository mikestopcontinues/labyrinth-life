//! Deterministic 120-card unique chip-loop backtracking solver and global spanning-tree
//! maze-back generator (respecting rotated center logo cutouts and single longest exit).

use crate::error::{PrintError, PrintResult};
use crate::heap::IndexedMinHeap;
use crate::layout::{
    ChipLoop, ChipLoopInc, ChipLoopRegistry, Edge, EdgeKind, HexCoord, Joint, LayoutCard, TileDir,
    build_layout_cards, build_layout_tiles, chip_loop_key, tile_direction,
};
use crate::logo_cutout::{does_segment_intersect_logo_cutout, is_point_in_logo_cutout};
use lablife_core::{Mulberry32, Seed, hash_seed};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const CARD_SUBDIV: i32 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MazeSegment {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedMazeCard {
    pub card_index: usize,
    pub coord: HexCoord,
    pub chip_loop: ChipLoop,
    pub logo_spin: u8,
    pub segments: Vec<MazeSegment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedMaze {
    pub seed: String,
    pub cards: Vec<GeneratedMazeCard>,
    pub entry_card_index: usize,
    pub exit_card_index: usize,
    pub total_open_paths: usize,
}

fn find_matching_spin(loop_inc: ChipLoopInc, norm_loop: ChipLoop, rng: &mut Mulberry32) -> u8 {
    for (i, slot) in loop_inc.iter().enumerate() {
        if let Some(chip) = slot
            && let Some(pos) = norm_loop.iter().position(|&c| c == *chip)
        {
            return ((i as i32 - pos as i32).rem_euclid(6)) as u8;
        }
    }
    rng.gen_range_usize(6) as u8
}

fn chip_at_joint(assigned: Option<(ChipLoop, u8)>, joint: Joint) -> Option<u8> {
    let (loop6, spin) = assigned?;
    let idx = (6 + joint.index() - usize::from(spin)) % 6;
    Some(loop6[idx])
}

fn resolve_chip_loop(
    card_idx: usize,
    layout_cards: &[LayoutCard],
    index_by_coord: &HashMap<HexCoord, usize>,
    assigned: &[Option<(ChipLoop, u8)>],
) -> ChipLoopInc {
    let coord = layout_cards[card_idx].coord;
    let mut out = [None; 6];
    for joint in Joint::ALL {
        if let Some(c) = chip_at_joint(assigned[card_idx], joint) {
            out[joint.index()] = Some(c);
            continue;
        }
        for (nb_edge, nb_joint) in joint.shared_neighbors() {
            if let Some(&nb_idx) = index_by_coord.get(&coord.neighbor(nb_edge))
                && let Some(c) = chip_at_joint(assigned[nb_idx], nb_joint)
            {
                out[joint.index()] = Some(c);
                break;
            }
        }
    }
    out
}

fn has_duplicate_chips(loop_inc: ChipLoopInc) -> bool {
    let mut mask = 0u16;
    for chip in loop_inc.into_iter().flatten() {
        let bit = 1u16 << chip;
        if mask & bit != 0 {
            return true;
        }
        mask |= bit;
    }
    false
}

fn has_valid_neighbors(
    card_idx: usize,
    candidate: ChipLoop,
    candidate_inc: ChipLoopInc,
    layout_cards: &[LayoutCard],
    index_by_coord: &HashMap<HexCoord, usize>,
    assigned: &mut [Option<(ChipLoop, u8)>],
    rng: &mut Mulberry32,
) -> bool {
    let spin = find_matching_spin(candidate_inc, candidate, rng);
    assigned[card_idx] = Some((candidate, spin));
    let coord = layout_cards[card_idx].coord;
    let mut ok = true;
    for edge in Edge::ALL {
        if let Some(&nb_idx) = index_by_coord.get(&coord.neighbor(edge)) {
            let nb_loop = resolve_chip_loop(nb_idx, layout_cards, index_by_coord, assigned);
            if has_duplicate_chips(nb_loop) {
                ok = false;
                break;
            }
        }
    }
    assigned[card_idx] = None;
    ok
}

struct SolverFrame {
    card_idx: usize,
    heap_val: i32,
    tried: HashSet<u32>,
    chosen_loop: ChipLoop,
}

/// Assigns 120 rotation-unique 6-chip corner loops and balanced 6-way logo spins.
fn assign_unique_chip_loops(
    layout_cards: &[LayoutCard],
    index_by_coord: &HashMap<HexCoord, usize>,
    rng: &mut Mulberry32,
) -> PrintResult<(Vec<ChipLoop>, Vec<u8>)> {
    let n = layout_cards.len();
    let mut registry = ChipLoopRegistry::new();
    let mut assigned: Vec<Option<(ChipLoop, u8)>> = vec![None; n];

    let mut order: Vec<usize> = (0..n).collect();
    rng.shuffle(&mut order);
    let mut heap = IndexedMinHeap::new();
    for idx in order {
        heap.insert(idx, 6);
    }

    let Some((mut cur_idx, mut cur_val)) = heap.pop() else {
        return Err(PrintError::MazeSolver("empty card grid".to_owned()));
    };
    let mut cur_tried: HashSet<u32> = HashSet::new();
    let mut stack: Vec<SolverFrame> = Vec::with_capacity(n);

    while stack.len() < n {
        let loop_inc = resolve_chip_loop(cur_idx, layout_cards, index_by_coord, &assigned);
        let mut check_rng = Mulberry32::new(rng.next_u32());
        let matched = registry.generate(loop_inc, rng, |cand, cand_inc| {
            !cur_tried.contains(&chip_loop_key(cand))
                && has_valid_neighbors(
                    cur_idx,
                    cand,
                    cand_inc,
                    layout_cards,
                    index_by_coord,
                    &mut assigned,
                    &mut check_rng,
                )
        });

        if let Some(loop6) = matched {
            cur_tried.insert(chip_loop_key(loop6));
            let spin = find_matching_spin(loop_inc, loop6, rng);
            assigned[cur_idx] = Some((loop6, spin));
            let coord = layout_cards[cur_idx].coord;
            for edge in Edge::ALL {
                if let Some(&nb) = index_by_coord.get(&coord.neighbor(edge))
                    && heap.contains(&nb)
                {
                    heap.adjust(&nb, -1);
                }
            }
            stack.push(SolverFrame {
                card_idx: cur_idx,
                heap_val: cur_val,
                tried: std::mem::take(&mut cur_tried),
                chosen_loop: loop6,
            });
            if let Some((next_idx, next_val)) = heap.pop() {
                cur_idx = next_idx;
                cur_val = next_val;
            }
        } else {
            let Some(prev) = stack.pop() else {
                return Err(PrintError::MazeSolver(
                    "backtracking exhausted without unique 120-card chip assignment".to_owned(),
                ));
            };
            assigned[prev.card_idx] = None;
            registry.remove(prev.chosen_loop);
            heap.insert(cur_idx, cur_val);
            let prev_coord = layout_cards[prev.card_idx].coord;
            for edge in Edge::ALL {
                if let Some(&nb) = index_by_coord.get(&prev_coord.neighbor(edge))
                    && heap.contains(&nb)
                {
                    heap.adjust(&nb, 1);
                }
            }
            cur_idx = prev.card_idx;
            cur_val = prev.heap_val;
            cur_tried = prev.tried;
        }
    }

    let mut chip_loops = Vec::with_capacity(n);
    for (idx, &slot) in assigned.iter().enumerate() {
        let mut oriented = [0u8; 6];
        for joint in Joint::ALL {
            oriented[joint.index()] = chip_at_joint(slot, joint).ok_or_else(|| {
                PrintError::MazeSolver(format!("card {idx} missing chip at joint {joint:?}"))
            })?;
        }
        chip_loops.push(oriented);
    }

    let mut spin_bag: Vec<u8> = Vec::new();
    let mut logo_spins = Vec::with_capacity(n);
    for _ in 0..n {
        if spin_bag.is_empty() {
            spin_bag = vec![0, 1, 2, 3, 4, 5];
            rng.shuffle(&mut spin_bag);
        }
        if let Some(s) = spin_bag.pop() {
            logo_spins.push(s);
        }
    }
    Ok((chip_loops, logo_spins))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PathStatus {
    Unset,
    Open,
    Wall,
}

#[derive(Debug, Clone, Copy)]
struct MazeEdge {
    tile1: usize,
    edge1: Edge,
    tile2: Option<usize>,
    status: PathStatus,
}

struct MazeTile {
    card_idx: usize,
    local: HexCoord,
    global: HexCoord,
    dir: TileDir,
    incident_edges: [Option<usize>; 6],
    entry_edge: Option<usize>,
    exit_edge: Option<usize>,
}

struct MazeGraph {
    tiles: Vec<MazeTile>,
    edges: Vec<MazeEdge>,
}

impl MazeGraph {
    fn build_from_layout(
        layout_cards: &[LayoutCard],
        layout_tiles: &[HexCoord],
        logo_spins: &[u8],
    ) -> Self {
        let mut tiles: Vec<MazeTile> = Vec::with_capacity(layout_cards.len() * layout_tiles.len());
        let mut tile_index_by_global: HashMap<HexCoord, usize> = HashMap::new();

        for (card_idx, card) in layout_cards.iter().enumerate() {
            let rot_deg = f64::from(logo_spins[card_idx]) * 60.0;
            for &local in layout_tiles {
                if is_point_in_logo_cutout(local.to_xy(), rot_deg) {
                    continue;
                }
                let global = HexCoord::new(
                    local.q + card.coord.q * CARD_SUBDIV,
                    local.r + card.coord.r * CARD_SUBDIV,
                );
                let Some(dir) = tile_direction(local) else {
                    continue;
                };
                let tid = tiles.len();
                tile_index_by_global.insert(global, tid);
                tiles.push(MazeTile {
                    card_idx,
                    local,
                    global,
                    dir,
                    incident_edges: [None; 6],
                    entry_edge: None,
                    exit_edge: None,
                });
            }
        }

        let mut edges: Vec<MazeEdge> = Vec::with_capacity(tiles.len() * 2);
        for tid in 0..tiles.len() {
            let (card_idx, local, global, dir) = (
                tiles[tid].card_idx,
                tiles[tid].local,
                tiles[tid].global,
                tiles[tid].dir,
            );
            let rot_deg = f64::from(logo_spins[card_idx]) * 60.0;
            let edge_mod = usize::from(dir == TileDir::South);
            let local_pt = local.to_xy();

            for edge in Edge::ALL {
                if edge.index() % 2 != edge_mod {
                    continue;
                }
                if does_segment_intersect_logo_cutout(
                    local_pt,
                    local.neighbor(edge).to_xy(),
                    rot_deg,
                ) {
                    continue;
                }
                let nb_tid = tile_index_by_global.get(&global.neighbor(edge)).copied();
                let is_card_edge = nb_tid.is_none_or(|n| tiles[n].card_idx != card_idx);
                let edge_kind = if is_card_edge {
                    layout_cards[card_idx].edge_kinds[edge.index()]
                } else {
                    None
                };
                if nb_tid.is_none() && edge_kind.is_none() {
                    continue;
                }
                if let Some(n) = nb_tid
                    && let Some(existing_eid) = tiles[n].incident_edges[edge.opposite().index()]
                {
                    tiles[tid].incident_edges[edge.index()] = Some(existing_eid);
                    continue;
                }
                let eid = edges.len();
                edges.push(MazeEdge {
                    tile1: tid,
                    edge1: edge,
                    tile2: nb_tid,
                    status: PathStatus::Unset,
                });
                tiles[tid].incident_edges[edge.index()] = Some(eid);
                if nb_tid.is_none() {
                    match edge_kind {
                        Some(EdgeKind::Entry) => tiles[tid].entry_edge = Some(eid),
                        Some(EdgeKind::Exit) => tiles[tid].exit_edge = Some(eid),
                        None => {}
                    }
                }
            }
        }

        Self { tiles, edges }
    }

    fn carve_spanning_tree(
        &mut self,
        rng: &mut Mulberry32,
    ) -> PrintResult<(usize, Vec<(usize, usize)>)> {
        let entry_tiles: Vec<usize> = self
            .tiles
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.entry_edge.map(|_| i))
            .collect();
        if entry_tiles.is_empty() {
            return Err(PrintError::MazeSolver("no entry tiles found".to_owned()));
        }
        let start_tid = entry_tiles[rng.gen_range_usize(entry_tiles.len())];
        for &et in &entry_tiles {
            if let Some(eid) = self.tiles[et].entry_edge {
                self.edges[eid].status = if et == start_tid {
                    PathStatus::Open
                } else {
                    PathStatus::Wall
                };
            }
        }

        let mut visited = vec![false; self.tiles.len()];
        let mut trace: Vec<Option<usize>> = vec![Some(start_tid)];
        let mut exits: Vec<(usize, usize)> = Vec::new();
        let mut card_exit_tiles: HashMap<usize, Vec<usize>> = HashMap::new();
        for (tid, t) in self.tiles.iter().enumerate() {
            if t.exit_edge.is_some() {
                card_exit_tiles.entry(t.card_idx).or_default().push(tid);
            }
        }

        loop {
            if let Some(curr) = trace.last().copied().flatten() {
                visited[curr] = true;
            } else {
                trace.pop();
                if let Some(curr) = trace.last().copied().flatten() {
                    exits.push((curr, trace.len()));
                    let keep_eid = self.tiles[curr].exit_edge;
                    if let Some(peers) = card_exit_tiles.get(&self.tiles[curr].card_idx) {
                        for &pt in peers {
                            if self.tiles[pt].exit_edge != keep_eid
                                && let Some(eid) = self.tiles[pt].exit_edge
                            {
                                self.edges[eid].status = PathStatus::Wall;
                            }
                        }
                    }
                }
            }

            let mut stepped = false;
            if let Some(curr) = trace.last().copied().flatten() {
                let mut cands: [(usize, Option<usize>, u32); 3] = [(0, None, 0); 3];
                let mut count = 0usize;
                let mut total_w = 0u32;
                for eid in self.tiles[curr].incident_edges.into_iter().flatten() {
                    let e = self.edges[eid];
                    if e.status != PathStatus::Unset {
                        continue;
                    }
                    let other = if e.tile1 == curr {
                        e.tile2
                    } else {
                        Some(e.tile1)
                    };
                    if other.is_some_and(|o| visited[o]) {
                        continue;
                    }
                    let w = if other
                        .is_some_and(|o| self.tiles[o].card_idx == self.tiles[curr].card_idx)
                    {
                        2
                    } else {
                        1
                    };
                    if count < 3 {
                        cands[count] = (eid, other, w);
                        count += 1;
                        total_w += w;
                    }
                }
                if count > 0 {
                    let mut pick = rng.next_f64() * f64::from(total_w);
                    let mut chosen_idx = count - 1;
                    for (i, &(_, _, w)) in cands[..count].iter().enumerate() {
                        pick -= f64::from(w);
                        if pick < 0.0 {
                            chosen_idx = i;
                            break;
                        }
                    }
                    let (eid, next_tile, _) = cands[chosen_idx];
                    self.edges[eid].status = PathStatus::Open;
                    trace.push(next_tile);
                    stepped = true;
                }
            }

            if stepped {
                continue;
            }

            let mut resumed = false;
            for i in (0..trace.len()).rev() {
                let Some(tid) = trace[i] else { continue };
                let mut has_open = false;
                for eid in self.tiles[tid].incident_edges.into_iter().flatten() {
                    let e = self.edges[eid];
                    if e.status != PathStatus::Unset {
                        continue;
                    }
                    let other = if e.tile1 == tid {
                        e.tile2
                    } else {
                        Some(e.tile1)
                    };
                    if other.is_some_and(|o| visited[o]) {
                        self.edges[eid].status = PathStatus::Wall;
                    } else {
                        has_open = true;
                    }
                }
                if has_open {
                    trace.truncate(i + 1);
                    resumed = true;
                    break;
                }
            }
            if !resumed {
                break;
            }
        }

        Ok((start_tid, exits))
    }

    fn prune_secondary_exits(&mut self, exits: &mut [(usize, usize)]) -> usize {
        exits.sort_by_key(|a| std::cmp::Reverse(a.1));
        let exit_card_index = exits
            .first()
            .map_or(0, |&(tid, _)| self.tiles[tid].card_idx);
        for &(tid, _) in exits.iter().skip(1) {
            if let Some(eid) = self.tiles[tid].exit_edge {
                self.edges[eid].status = PathStatus::Wall;
            }
        }
        exit_card_index
    }

    fn extract_card_segments(&self, card_count: usize) -> (Vec<Vec<MazeSegment>>, usize) {
        let mut per_card_segments: Vec<Vec<MazeSegment>> = vec![Vec::new(); card_count];
        let mut total_open_paths = 0usize;
        for e in &self.edges {
            if e.status != PathStatus::Open {
                continue;
            }
            total_open_paths += 1;
            let t1 = &self.tiles[e.tile1];
            let p1 = t1.local.to_xy();
            let p2 = t1.local.neighbor(e.edge1).to_xy();
            per_card_segments[t1.card_idx].push(MazeSegment {
                x1: p1[0],
                y1: p1[1],
                x2: p2[0],
                y2: p2[1],
            });
            if let Some(tid2) = e.tile2 {
                let t2 = &self.tiles[tid2];
                if t2.card_idx != t1.card_idx {
                    let q1 = t2.local.to_xy();
                    let q2 = t2.local.neighbor(e.edge1.opposite()).to_xy();
                    per_card_segments[t2.card_idx].push(MazeSegment {
                        x1: q1[0],
                        y1: q1[1],
                        x2: q2[0],
                        y2: q2[1],
                    });
                }
            }
        }
        (per_card_segments, total_open_paths)
    }
}

/// Generates a complete deterministic 120-card maze back (unique chip loops + logo spins +
/// spanning-tree corridors with single open entry and single longest-path exit).
pub fn generate_maze(seed: &Seed) -> PrintResult<GeneratedMaze> {
    let mut rng = Mulberry32::new(hash_seed(seed.as_str()));
    let layout_cards = build_layout_cards();
    let layout_tiles = build_layout_tiles();
    let index_by_coord: HashMap<HexCoord, usize> = layout_cards
        .iter()
        .enumerate()
        .map(|(i, c)| (c.coord, i))
        .collect();

    let (chip_loops, logo_spins) =
        assign_unique_chip_loops(&layout_cards, &index_by_coord, &mut rng)?;

    let mut graph = MazeGraph::build_from_layout(&layout_cards, &layout_tiles, &logo_spins);
    let (start_tid, mut exits) = graph.carve_spanning_tree(&mut rng)?;
    let exit_card_index = graph.prune_secondary_exits(&mut exits);
    let entry_card_index = graph.tiles[start_tid].card_idx;
    let (mut per_card_segments, total_open_paths) = graph.extract_card_segments(layout_cards.len());

    let cards = layout_cards
        .into_iter()
        .enumerate()
        .map(|(card_index, card)| GeneratedMazeCard {
            card_index,
            coord: card.coord,
            chip_loop: chip_loops[card_index],
            logo_spin: logo_spins[card_index],
            segments: std::mem::take(&mut per_card_segments[card_index]),
        })
        .collect();

    Ok(GeneratedMaze {
        seed: seed.as_str().to_owned(),
        cards,
        entry_card_index,
        exit_card_index,
        total_open_paths,
    })
}
