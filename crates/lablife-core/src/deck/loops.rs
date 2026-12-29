use crate::deck::types::{DeckGenerationConfig, TileLoop, TileType};
use crate::rng::next_rng;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy)]
pub struct LoopDef {
    pub id: usize,
    pub tiles: TileLoop,
    pub value: f64,
}

fn valid_next_tiles(t: TileType) -> &'static [TileType] {
    match t {
        TileType::Wall | TileType::West => &[TileType::Wall, TileType::East],
        TileType::Loop | TileType::East | TileType::Fork => {
            &[TileType::Loop, TileType::West, TileType::Fork]
        }
    }
}

const fn tile_freq_val(t: TileType) -> u32 {
    match t {
        TileType::Wall => 1,
        TileType::Loop => 10,
        TileType::Fork => 100,
        TileType::East => 1000,
        TileType::West => 10000,
    }
}

fn loop_freq(l: TileLoop) -> u32 {
    l.iter().map(|&t| tile_freq_val(t)).sum()
}

fn loop_rotation_equal(a: TileLoop, b: TileLoop) -> bool {
    for shift in 0..6 {
        let mut ok = true;
        for i in 0..6 {
            if a[(i + shift) % 6] != b[i] {
                ok = false;
                break;
            }
        }
        if ok {
            return true;
        }
    }
    false
}

/// Exact 58 canonical allowed tile loops (excluding all-wall and all-loop).
pub fn allowed_tile_loops() -> &'static [TileLoop] {
    static LOOPS: OnceLock<Vec<TileLoop>> = OnceLock::new();
    LOOPS.get_or_init(|| {
        let mut stack: Vec<Vec<TileType>> = vec![
            vec![TileType::Wall],
            vec![TileType::Loop],
            vec![TileType::East],
            vec![TileType::West],
            vec![TileType::Fork],
        ];
        let mut by_freq: BTreeMap<u32, Vec<TileLoop>> = BTreeMap::new();

        while let Some(cur_loop) = stack.pop() {
            if cur_loop.len() < 6 {
                let Some(&curr) = cur_loop.last() else {
                    continue;
                };
                let first = cur_loop[0];
                for &next in valid_next_tiles(curr) {
                    if cur_loop.len() == 5 && !valid_next_tiles(next).contains(&first) {
                        continue;
                    }
                    let mut next_vec = cur_loop.clone();
                    next_vec.push(next);
                    stack.push(next_vec);
                }
                continue;
            }

            let full: TileLoop = [
                cur_loop[0],
                cur_loop[1],
                cur_loop[2],
                cur_loop[3],
                cur_loop[4],
                cur_loop[5],
            ];
            if full.iter().all(|&t| t == TileType::Wall)
                || full.iter().all(|&t| t == TileType::Loop)
            {
                continue;
            }
            let freq = loop_freq(full);
            let bucket = by_freq.entry(freq).or_default();
            if !bucket
                .iter()
                .any(|&existing| loop_rotation_equal(existing, full))
            {
                bucket.push(full);
            }
        }

        by_freq.into_values().flatten().collect()
    })
}

#[inline]
fn tile_value(t: TileType, cfg: &DeckGenerationConfig) -> f64 {
    match t {
        TileType::Wall => 0.0,
        TileType::Loop => 2.0 * cfg.span_value,
        TileType::East | TileType::West => cfg.exit_value + cfg.span_value,
        TileType::Fork => cfg.exit_value + 2.0 * cfg.span_value,
    }
}

pub fn card_tile_value(loop_tiles: &TileLoop, cfg: &DeckGenerationConfig) -> f64 {
    loop_tiles.iter().map(|&t| tile_value(t, cfg)).sum()
}

/// Draws `count` distinct loops (without replacement) weighted by a Gaussian around the mean loop value.
pub fn pick_extra_loops_without_replacement(
    loops: &[LoopDef],
    count: usize,
    rng_state: &mut u32,
) -> Vec<LoopDef> {
    if count == 0 || loops.is_empty() {
        return Vec::new();
    }
    let n = loops.len() as f64;
    let mu: f64 = loops.iter().map(|l| l.value).sum::<f64>() / n;
    let var: f64 = loops.iter().map(|l| (l.value - mu).powi(2)).sum::<f64>() / n;
    let sigma = var.max(1e-9).sqrt();
    let inv_norm = 1.0 / (sigma * (2.0 * std::f64::consts::PI).sqrt());

    let mut remaining: Vec<(LoopDef, f64)> = loops
        .iter()
        .map(|&l| {
            let z = (l.value - mu) / sigma;
            let w = (-0.5 * z * z).exp() * inv_norm;
            (l, w)
        })
        .collect();

    let mut picked = Vec::with_capacity(count.min(remaining.len()));
    while picked.len() < count && !remaining.is_empty() {
        let total: f64 = remaining.iter().map(|(_, w)| *w).sum();
        let (ns, r) = next_rng(*rng_state);
        *rng_state = ns;
        let mut target = r * total;
        let mut chosen_idx = remaining.len() - 1;
        for (i, &(_, w)) in remaining.iter().enumerate() {
            target -= w;
            if target <= 0.0 {
                chosen_idx = i;
                break;
            }
        }
        picked.push(remaining.remove(chosen_idx).0);
    }
    picked
}

#[inline]
pub const fn spin_tile_loop(tiles: TileLoop, spin: usize) -> TileLoop {
    [
        tiles[spin % 6],
        tiles[(1 + spin) % 6],
        tiles[(2 + spin) % 6],
        tiles[(3 + spin) % 6],
        tiles[(4 + spin) % 6],
        tiles[(5 + spin) % 6],
    ]
}
