//! Canonical 120-card honeycomb layout, 384-tile per-card triangular lattice, hex compass math,
//! and 8-chip rotation-normalized unique 6-chip loop registry.

use lablife_core::Mulberry32;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};

const SQRT3: f64 = 1.732_050_807_568_877_2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct HexCoord {
    pub q: i32,
    pub r: i32,
}

impl HexCoord {
    #[must_use]
    pub const fn new(q: i32, r: i32) -> Self {
        Self { q, r }
    }

    #[must_use]
    pub const fn s(self) -> i32 {
        -self.q - self.r
    }

    #[must_use]
    pub const fn neighbor(self, edge: Edge) -> Self {
        let (dq, dr) = edge.qrs_delta();
        Self {
            q: self.q + dq,
            r: self.r + dr,
        }
    }

    /// Flat-topped center in lattice units (`radius = 1` hex).
    #[must_use]
    pub fn to_xy(self) -> [f64; 2] {
        let q = f64::from(self.q);
        let r = f64::from(self.r);
        [1.5 * q, SQRT3 * (r + q * 0.5)]
    }

    /// Odd-q offset coordinates matching `honeycomb-grid` default flat-top (`offset: -1`).
    #[must_use]
    pub const fn to_odd_q(self) -> (i32, i32) {
        (self.q, self.r + self.q.div_euclid(2))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Nn = 0,
    Ne = 1,
    Se = 2,
    Ss = 3,
    Sw = 4,
    Nw = 5,
}

impl Edge {
    pub const ALL: [Self; 6] = [Self::Nn, Self::Ne, Self::Se, Self::Ss, Self::Sw, Self::Nw];

    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub const fn qrs_delta(self) -> (i32, i32) {
        match self {
            Self::Nn => (0, -1),
            Self::Ne => (1, -1),
            Self::Se => (1, 0),
            Self::Ss => (0, 1),
            Self::Sw => (-1, 1),
            Self::Nw => (-1, 0),
        }
    }

    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Nn => Self::Ss,
            Self::Ne => Self::Sw,
            Self::Se => Self::Nw,
            Self::Ss => Self::Nn,
            Self::Sw => Self::Ne,
            Self::Nw => Self::Se,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Joint {
    NwNn = 0,
    NnNe = 1,
    NeSe = 2,
    SeSs = 3,
    SsSw = 4,
    SwNw = 5,
}

impl Joint {
    pub const ALL: [Self; 6] = [
        Self::NwNn,
        Self::NnNe,
        Self::NeSe,
        Self::SeSs,
        Self::SsSw,
        Self::SwNw,
    ];

    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Adjacent `(neighbor_edge, neighbor_joint)` pairs sharing this corner vertex.
    #[must_use]
    pub const fn shared_neighbors(self) -> [(Edge, Self); 2] {
        match self {
            Self::NwNn => [(Edge::Nw, Self::NeSe), (Edge::Nn, Self::SsSw)],
            Self::NnNe => [(Edge::Nn, Self::SeSs), (Edge::Ne, Self::SwNw)],
            Self::NeSe => [(Edge::Ne, Self::SsSw), (Edge::Se, Self::NwNn)],
            Self::SeSs => [(Edge::Se, Self::SwNw), (Edge::Ss, Self::NnNe)],
            Self::SsSw => [(Edge::Ss, Self::NwNn), (Edge::Sw, Self::NeSe)],
            Self::SwNw => [(Edge::Sw, Self::NnNe), (Edge::Nw, Self::SeSs)],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileDir {
    North,
    South,
}

/// Classifies a flat-top lattice tile as North-pointing, South-pointing, or void (`None`).
#[must_use]
pub const fn tile_direction(coord: HexCoord) -> Option<TileDir> {
    let (x, y) = coord.to_odd_q();
    let x_mod = x.rem_euclid(2);
    let y_mod = y.rem_euclid(3);
    if x_mod == 0 {
        match y_mod {
            1 => Some(TileDir::South),
            2 => Some(TileDir::North),
            _ => None,
        }
    } else {
        match y_mod {
            0 => Some(TileDir::North),
            2 => Some(TileDir::South),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeKind {
    Entry,
    Exit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutCard {
    pub coord: HexCoord,
    pub edge_kinds: [Option<EdgeKind>; 6],
}

/// Generates the exact 120-card honeycomb layout (radius 6 minus center and 6 outer corners,
/// with 6 inner ring entry edges and 6 outer corner exit edges).
#[must_use]
pub fn build_layout_cards() -> Vec<LayoutCard> {
    let radius = 6_i32;
    let mut coords = BTreeSet::new();
    for q in -radius..=radius {
        let r_min = (-radius).max(-q - radius);
        let r_max = radius.min(-q + radius);
        for r in r_min..=r_max {
            let s = -q - r;
            let mut loc = [q, r, s];
            loc.sort_unstable();
            if loc == [0, 0, 0] || loc == [-6, 0, 6] {
                continue;
            }
            coords.insert(HexCoord::new(q, r));
        }
    }

    let coord_set: HashSet<HexCoord> = coords.iter().copied().collect();
    coords
        .into_iter()
        .map(|coord| {
            let mut loc = [coord.q, coord.r, coord.s()];
            loc.sort_unstable();
            let mut edge_kinds = [None; 6];
            if loc == [-1, 0, 1] {
                for edge in Edge::ALL {
                    if !coord_set.contains(&coord.neighbor(edge)) {
                        edge_kinds[edge.index()] = Some(EdgeKind::Entry);
                        break;
                    }
                }
            } else if loc == [-5, 0, 5] {
                for edge in Edge::ALL {
                    if !coord_set.contains(&coord.neighbor(edge)) {
                        edge_kinds[edge.index()] = Some(EdgeKind::Exit);
                        break;
                    }
                }
            }
            LayoutCard { coord, edge_kinds }
        })
        .collect()
}

/// Generates the exact 384 valid triangular-lattice local tiles inside one card (`24`-subdivision).
#[must_use]
pub fn build_layout_tiles() -> Vec<HexCoord> {
    let mut raw = BTreeSet::new();
    // Ring of radius 1 around origin
    for edge in Edge::ALL {
        raw.insert(HexCoord::new(0, 0).neighbor(edge));
    }
    // Odd-q rectangle starting at (-8, -8) with width=17, height=24
    let (col0, row0) = HexCoord::new(-8, -8).to_odd_q();
    for dc in 0..17_i32 {
        for dr in 0..24_i32 {
            let col = col0 + dc;
            let row = row0 + dr;
            let q = col;
            let r = row - col.div_euclid(2);
            raw.insert(HexCoord::new(q, r));
        }
    }
    // 120-deg and 240-deg cube rotations for 3-fold symmetry
    let snapshot: Vec<HexCoord> = raw.iter().copied().collect();
    for c in snapshot {
        let s = c.s();
        raw.insert(HexCoord::new(-c.r, -s));
        raw.insert(HexCoord::new(-s, -c.q));
    }
    raw.into_iter()
        .filter(|&c| tile_direction(c).is_some())
        .collect()
}

/// Canonical 8 maze chip definitions (IDs `0..8`), matching the 8 bold OKLCH hues at `L = 0.75`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MazeChipDef {
    pub id: u8,
    pub name: &'static str,
    pub maze_hex: &'static str,
}

/// Precomputed OKLCH `L = 0.75` sRGB hex values for the 8 canonical hues.
pub const MAZE_CHIPS: [MazeChipDef; 8] = [
    MazeChipDef {
        id: 0,
        name: "crimson",
        maze_hex: "#ee71b0",
    },
    MazeChipDef {
        id: 1,
        name: "coral",
        maze_hex: "#f1827d",
    },
    MazeChipDef {
        id: 2,
        name: "orange",
        maze_hex: "#ec923e",
    },
    MazeChipDef {
        id: 3,
        name: "gold",
        maze_hex: "#c4ab1c",
    },
    MazeChipDef {
        id: 4,
        name: "green",
        maze_hex: "#58c574",
    },
    MazeChipDef {
        id: 5,
        name: "teal",
        maze_hex: "#1cc3bd",
    },
    MazeChipDef {
        id: 6,
        name: "blue",
        maze_hex: "#59b5f2",
    },
    MazeChipDef {
        id: 7,
        name: "violet",
        maze_hex: "#a491f2",
    },
];

pub type ChipLoop = [u8; 6];
pub type ChipLoopInc = [Option<u8>; 6];

/// Rotation-normalized 24-bit canonical key for a 6-chip corner loop.
#[must_use]
pub fn normalize_chip_loop(loop6: ChipLoop) -> ChipLoop {
    let mut min_idx = 0usize;
    for i in 1..6 {
        if loop6[i] < loop6[min_idx] {
            min_idx = i;
        }
    }
    std::array::from_fn(|k| loop6[(min_idx + k) % 6])
}

#[must_use]
pub fn chip_loop_key(loop6: ChipLoop) -> u32 {
    let norm = normalize_chip_loop(loop6);
    let mut key = 0u32;
    for chip in norm {
        key = (key << 4) | u32::from(chip & 0x0f);
    }
    key
}

/// Tracks all rotation-normalized 6-chip loops assigned across the 120-card maze back.
#[derive(Debug, Default)]
pub struct ChipLoopRegistry {
    used: HashSet<u32>,
}

impl ChipLoopRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn remove(&mut self, loop6: ChipLoop) {
        self.used.remove(&chip_loop_key(loop6));
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.used.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.used.is_empty()
    }

    pub fn generate<F>(
        &mut self,
        loop_inc: ChipLoopInc,
        rng: &mut Mulberry32,
        mut check: F,
    ) -> Option<ChipLoop>
    where
        F: FnMut(ChipLoop, ChipLoopInc) -> bool,
    {
        let mut working = loop_inc;
        let mut used_mask = 0u16;
        let mut missing = Vec::with_capacity(6);
        for (i, slot) in working.iter().enumerate() {
            if let Some(chip) = slot {
                let bit = 1u16 << chip;
                if used_mask & bit != 0 {
                    return None;
                }
                used_mask |= bit;
            } else {
                missing.push(i);
            }
        }

        if missing.is_empty() {
            let full = [
                working[0]?,
                working[1]?,
                working[2]?,
                working[3]?,
                working[4]?,
                working[5]?,
            ];
            let key = chip_loop_key(full);
            if !self.used.contains(&key) && check(normalize_chip_loop(full), working) {
                self.used.insert(key);
                return Some(normalize_chip_loop(full));
            }
            return None;
        }

        let found = self.fill_recursive(0, &missing, &mut working, used_mask, rng, &mut check)?;
        self.used.insert(chip_loop_key(found));
        Some(found)
    }

    fn fill_recursive<F>(
        &self,
        depth: usize,
        missing: &[usize],
        working: &mut ChipLoopInc,
        used_mask: u16,
        rng: &mut Mulberry32,
        check: &mut F,
    ) -> Option<ChipLoop>
    where
        F: FnMut(ChipLoop, ChipLoopInc) -> bool,
    {
        if depth == missing.len() {
            let full = [
                working[0]?,
                working[1]?,
                working[2]?,
                working[3]?,
                working[4]?,
                working[5]?,
            ];
            let norm = normalize_chip_loop(full);
            let key = chip_loop_key(norm);
            if !self.used.contains(&key) && check(norm, *working) {
                return Some(norm);
            }
            return None;
        }

        let slot = missing[depth];
        let mut order: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
        rng.shuffle(&mut order);

        for chip in order {
            let bit = 1u16 << chip;
            if used_mask & bit != 0 {
                continue;
            }
            working[slot] = Some(chip);
            if let Some(res) =
                self.fill_recursive(depth + 1, missing, working, used_mask | bit, rng, check)
            {
                return Some(res);
            }
            working[slot] = None;
        }
        None
    }
}
