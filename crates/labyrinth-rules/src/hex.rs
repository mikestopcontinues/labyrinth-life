use crate::types::{EdgeIdx, HexCoord, PlaymatRimMode, PlaymatSpec};

pub const INFINITE_PLAYMAT_RADIUS: i16 = 3;

pub const ALL_EDGES: [EdgeIdx; 6] = [0, 1, 2, 3, 4, 5];

/// Axial deltas for flat-top hexagons matching TS `EDGE_DELTAS = [nn, ne, se, ss, sw, nw]`.
pub const EDGE_DELTAS: [HexCoord; 6] = [
    HexCoord::new(0, -1),  // 0: nn
    HexCoord::new(1, -1),  // 1: ne
    HexCoord::new(1, 0),   // 2: se
    HexCoord::new(0, 1),   // 3: ss
    HexCoord::new(-1, 1),  // 4: sw
    HexCoord::new(-1, 0),  // 5: nw
];

#[inline]
pub const fn neighbor_coord(coord: HexCoord, edge: EdgeIdx) -> HexCoord {
    let d = EDGE_DELTAS[edge as usize];
    HexCoord::new(coord.q + d.q, coord.r + d.r)
}

#[inline]
pub const fn opposite_edge(edge: EdgeIdx) -> EdgeIdx {
    (edge + 3) % 6
}

#[inline]
pub const fn cw_edge(edge: EdgeIdx) -> EdgeIdx {
    (edge + 1) % 6
}

#[inline]
pub const fn ccw_edge(edge: EdgeIdx) -> EdgeIdx {
    (edge + 5) % 6
}

#[inline]
pub const fn world_to_local_edge(world_edge: EdgeIdx, rotation: EdgeIdx) -> EdgeIdx {
    (world_edge + 6 - rotation) % 6
}

#[inline]
pub const fn local_to_world_edge(local_edge: EdgeIdx, rotation: EdgeIdx) -> EdgeIdx {
    (local_edge + rotation) % 6
}

#[inline]
pub const fn hex_distance(a: HexCoord, b: HexCoord) -> i16 {
    let dq = (a.q - b.q).abs();
    let dr = (a.r - b.r).abs();
    let ds = ((-a.q - a.r) - (-b.q - b.r)).abs();
    let m = if dq > dr { dq } else { dr };
    if m > ds { m } else { ds }
}

pub fn get_coords_within_radius(max_radius: i16) -> Vec<HexCoord> {
    let mut coords = Vec::with_capacity((3 * max_radius * (max_radius + 1) + 1) as usize);
    for q in -max_radius..=max_radius {
        let r_min = (-max_radius).max(-q - max_radius);
        let r_max = max_radius.min(-q + max_radius);
        for r in r_min..=r_max {
            coords.push(HexCoord::new(q, r));
        }
    }
    coords
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaymatRimExit {
    pub out_coord: HexCoord,
    pub target_coord: HexCoord,
    pub target_edge: EdgeIdx,
}

/// Resolves an outer edge exiting the Infinite Play Mat rim with configurable loop density:
/// - `Full18Loops`: all 18 side-boundary U-turn loops (6 corner tips remain open voids).
/// - `Half9Loops`: 9 evenly-alternating rim U-turn loops around the perimeter.
/// - `SixLoops`: 6 centered side-boundary U-turn loops (1 per hex side).
/// - `NoLoops`: all outer edges exit into open voids (`None`).
#[inline]
pub fn get_playmat_rim_exit_with_spec(
    coord: HexCoord,
    edge: EdgeIdx,
    spec: PlaymatSpec,
) -> Option<PlaymatRimExit> {
    if spec.rim_mode == PlaymatRimMode::NoLoops {
        return None;
    }
    let exit = get_playmat_rim_exit(coord, edge, spec.radius)?;
    let o = exit.out_coord;
    let ring = spec.radius + 1;
    let s = -o.q - o.r;
    match spec.rim_mode {
        PlaymatRimMode::Full18Loops => Some(exit),
        PlaymatRimMode::NoLoops => None,
        PlaymatRimMode::SixLoops => {
            // Centered slot on each side of the hex ring has two cube coords with |c| == ring / 2
            let half = ring / 2;
            let count_half = (o.q.abs() == half) as u8
                + (o.r.abs() == half) as u8
                + (s.abs() == half) as u8;
            if count_half >= 2 { Some(exit) } else { None }
        }
        PlaymatRimMode::Half9Loops => {
            // Compute exact perimeter slot index 0..(6 * (ring - 1)) around the radius+1 ring.
            // Every side has (ring - 1) side-boundary loops; keeping even global loop indices yields
            // exactly 9 alternating symmetric loops on radius 3!
            let side_slots = ring - 1;
            let (side, pos) = if o.q == ring && o.r < 0 {
                (0, o.r + ring - 1)
            } else if s == -ring && o.q > 0 {
                (1, ring - 1 - o.q)
            } else if o.r == ring && o.q < 0 {
                (2, -o.q - 1)
            } else if o.q == -ring && o.r > 0 {
                (3, ring - 1 - o.r)
            } else if s == ring && o.q < 0 {
                (4, o.q + ring - 1)
            } else {
                (5, o.q - 1)
            };
            let global_slot = side * side_slots + pos;
            if global_slot.rem_euclid(2) == 0 {
                Some(exit)
            } else {
                None
            }
        }
    }
}

/// Resolves an outer edge exiting the Infinite Play Mat rim:
/// - Side boundary hexes (18 for radius 3) loop smoothly onto their adjacent rim hex.
/// - Corner-tip boundary hexes (6 tips) return `None`, leaving open corner voids!
#[inline]
pub fn get_playmat_rim_exit(
    coord: HexCoord,
    edge: EdgeIdx,
    radius: i16,
) -> Option<PlaymatRimExit> {
    let out_coord = neighbor_coord(coord, edge);
    if hex_distance(HexCoord::ORIGIN, out_coord) <= radius {
        return None;
    }

    for e in ALL_EDGES {
        let cand = neighbor_coord(out_coord, e);
        if cand == coord {
            continue;
        }
        if hex_distance(HexCoord::ORIGIN, cand) <= radius {
            return Some(PlaymatRimExit {
                out_coord,
                target_coord: cand,
                target_edge: opposite_edge(e),
            });
        }
    }

    // Corner tip -> open void
    None
}
