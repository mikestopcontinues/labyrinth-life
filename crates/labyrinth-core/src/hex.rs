use crate::types::{EdgeIdx, HexCoord};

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
