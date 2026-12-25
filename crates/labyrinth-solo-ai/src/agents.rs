use crate::encoder::{quick_play_card_score, MAX_CANDIDATE_ACTIONS};
use labyrinth_rules::hex::hex_distance;
use labyrinth_solo::cards::determinize_hidden_cards;
use labyrinth_solo::config::{HeistSubMode, SoloArchetypeConfig};
use labyrinth_solo::engine::{apply_action, get_all_legal_actions, get_legal_actions};
use labyrinth_solo::types::{
    ArchetypeState, SoloAction, SoloOutcome, SoloPhase, SoloState, SplitMix64,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoloAgentTier {
    Random,
    Greedy,
    Ismcts32,
    Ismcts128,
    Oracle384,
    NeuralPolicy,
    AlphaZero,
}

impl SoloAgentTier {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Random => "rnd",
            Self::Greedy => "grd",
            Self::Ismcts32 => "clb32",
            Self::Ismcts128 => "exp128",
            Self::Oracle384 => "orc384",
            Self::NeuralPolicy => "pol",
            Self::AlphaZero => "az",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SoloAgentConfig {
    pub tier: SoloAgentTier,
    pub c_puct: f32,
}

impl SoloAgentConfig {
    pub const fn for_tier(tier: SoloAgentTier) -> Self {
        Self { tier, c_puct: 1.2 }
    }
}

/// Normalized objective progress in `[0.0, 1.0]` used for both heuristic guidance and
/// the smooth loss gradient inside `[-1.00, -0.75]`.
pub fn is_progress_value(state: &SoloState) -> f32 {
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::TheOtherYou {
                goal_quota_each,
                goal_entries_to_bank,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) => {
            let denom = f32::from(*goal_quota_each) * 2.0;
            let done = (oy.banked_a.len() + oy.banked_b.len()) as f32;
            let partial =
                f32::from(oy.hits_a + oy.hits_b) / f32::from((*goal_entries_to_bank).max(1));
            ((done + partial * 0.8) / denom.max(1.0)).clamp(0.0, 1.0)
        }
        (
            SoloArchetypeConfig::ShadowHunt { target_points, .. },
            ArchetypeState::ShadowHunt(sh),
        ) => (f32::from(sh.points) / f32::from((*target_points).max(1))).clamp(0.0, 1.0),
        (
            SoloArchetypeConfig::DevilsArithmetic {
                sub_mode,
                tribute_split,
                contradiction_target,
                ..
            },
            ArchetypeState::DevilsArithmetic(da),
        ) => match sub_mode {
            labyrinth_solo::config::ArithmeticSubMode::ExactTribute => {
                let total: u8 = tribute_split.iter().sum();
                let rem: u8 = da.tribute_counts.iter().sum();
                ((f32::from(total.saturating_sub(rem))) / f32::from(total.max(1))).clamp(0.0, 1.0)
            }
            labyrinth_solo::config::ArithmeticSubMode::ContradictionRotate => {
                let total = f32::from(*contradiction_target) * 3.0;
                let done: u8 = da.contradiction_scores.iter().sum();
                (f32::from(done) / total.max(1.0)).clamp(0.0, 1.0)
            }
        },
        (
            SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode,
                bank_target,
                ..
            },
            ArchetypeState::NoHonor(nh),
        ) => match sub_mode {
            HeistSubMode::HaulExtraction => {
                let banked = nh.bank.len() as f32;
                let haul = nh.haul.len() as f32 * 0.55;
                ((banked + haul) / f32::from((*bank_target).max(1))).clamp(0.0, 1.0)
            }
            HeistSubMode::AbyssalWager => {
                let banked = f32::from(nh.bank_points);
                let delve = f32::from(nh.delve) * 0.55;
                ((banked + delve) / f32::from((*bank_target).max(1))).clamp(0.0, 1.0)
            }
        },
        (
            SoloArchetypeConfig::UsurpersWake { net_target, .. },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            let net = (uw.player_claimed.len() as f32 - f32::from(uw.hazard_debt)).max(0.0);
            let lead = (uw.player_claimed.len() as f32 - uw.rival_claimed.len() as f32) * 0.2;
            ((net + lead) / f32::from((*net_target).max(1))).clamp(0.0, 1.0)
        }
        (
            SoloArchetypeConfig::TheFerryman { delivery_quota, .. },
            ArchetypeState::Ferryman(f),
        ) => {
            let base = f.delivered_fares.len() as f32;
            let bonus = f32::from(f.carrying) * 0.25 + (f.validation_mask.count_ones() as f32) * 0.2;
            ((base + bonus) / f32::from((*delivery_quota).max(1))).clamp(0.0, 1.0)
        }
        (SoloArchetypeConfig::OuroborosHex { .. }, ArchetypeState::Ouroboros(ob)) => {
            if ob.circuit_complete {
                1.0
            } else {
                // Exact FIFO BFS 3-arc Gate-pair shortest-path sum (never saturates on a star tree
                // and stays cleanly below 0.72 so `evaluate_state_lexicographic` never clamps at +0.65!).
                let playmat = state.config.common.board.playmat_spec();
                let bfs_dist = |src: labyrinth_rules::types::HexCoord,
                                dst: labyrinth_rules::types::HexCoord,
                                forbid: labyrinth_rules::types::HexCoord|
                 -> Option<u8> {
                    let sp = state.board.get(&src)?;
                    let mut visited: Vec<labyrinth_rules::types::HexCoord> = Vec::with_capacity(40);
                    let mut queue = std::collections::VecDeque::with_capacity(40);
                    visited.push(src);
                    let mut init_mask = 0u8;
                    for e in labyrinth_rules::hex::ALL_EDGES {
                        init_mask |= labyrinth_solo::card_exit_mask(sp, &state.cards, e);
                    }
                    queue.push_back((src, init_mask, 0u8));
                    while let Some((curr, exit_mask, d)) = queue.pop_front() {
                        if d >= 10 {
                            continue;
                        }
                        for we in labyrinth_rules::hex::ALL_EDGES {
                            if (exit_mask & (1u8 << we)) == 0 {
                                continue;
                            }
                            let (nc, ee) =
                                labyrinth_rules::graph::resolve_outer_neighbor(curr, we, playmat);
                            if nc == forbid {
                                continue;
                            }
                            let Some(np) = state.board.get(&nc) else {
                                continue;
                            };
                            if nc == dst {
                                return Some(d + 1);
                            }
                            let nm = labyrinth_solo::card_exit_mask(np, &state.cards, ee);
                            if nm != 0 && !visited.contains(&nc) {
                                visited.push(nc);
                                queue.push_back((nc, nm, d + 1));
                            }
                        }
                    }
                    None
                };
                // Measure arc distance between each pair bypassing the 3rd Gate (forces real loop arcs!).
                let pairs = [(0usize, 1usize, 2usize), (1, 2, 0), (2, 0, 1)];
                let mut arc_score = 0.0f32;
                for (a, b, c) in pairs {
                    if let Some(d) = bfs_dist(ob.gate_coords[a], ob.gate_coords[b], ob.gate_coords[c]) {
                        arc_score += (1.0 - (f32::from(d.saturating_sub(2)) / 10.0)).clamp(0.25, 1.0);
                    }
                }
                let min_gate_d = ob
                    .gate_coords
                    .iter()
                    .map(|&g| hex_distance(state.explorer.pos.coord, g))
                    .min()
                    .unwrap_or(3);
                let exp_term = (1.0 - f32::from(min_gate_d) / 5.0).clamp(0.0, 1.0) * 0.14;
                ((arc_score / 3.0) * 0.58 + exp_term).clamp(0.0, 0.72)
            }
        }
        _ => 0.0,
    }
}

/// Lexicographic discontinuous value target `z in [-1.0, +1.0]`:
/// - Wins: `[+0.75, +1.00]` (`+0.75` floor + `tanh` margin bonus for spare clock/lives)
/// - Losses: `[-1.00, -0.75]` (`-1.00 + 0.25 * progress` so hard rulesets keep clean gradients!)
/// - Non-terminal: `(-0.65, +0.65)` heuristic evaluation strictly inside the gap.
pub fn evaluate_state_lexicographic(state: &SoloState) -> f32 {
    if let SoloPhase::GameOver { outcome } = state.phase {
        return match outcome {
            SoloOutcome::Victory => {
                let clock_margin = state.remaining_clock() as f32 / 20.0;
                0.75 + 0.25 * clock_margin.tanh()
            }
            SoloOutcome::Defeat(_) => {
                let prog = is_progress_value(state);
                -1.0 + 0.25 * prog
            }
        };
    }

    let prog = is_progress_value(state);
    let mut score = (prog - 0.35) * 1.1;

    // Mode-specific tactical survival terms (strictly observable!).
    match (&state.config.archetype, &state.mode) {
        (
            SoloArchetypeConfig::TheOtherYou { tether_radius, .. },
            ArchetypeState::OtherYou(oy),
        ) => {
            score += (f32::from(oy.lives) - 1.5) * 0.08;
            if let Some(tr) = tether_radius {
                let d = hex_distance(state.explorer.pos.coord, oy.partner.pos.coord);
                if d > i16::from(*tr) {
                    score -= 0.14;
                }
            }
            if oy.pending_bank_a {
                score += 0.06;
            }
            if oy.pending_bank_b {
                score += 0.06;
            }
        }
        (SoloArchetypeConfig::ShadowHunt { .. }, ArchetypeState::ShadowHunt(sh)) => {
            score += (f32::from(sh.torches) - 1.5) * 0.09;
            if let Some(min_d) = sh
                .hunters
                .iter()
                .map(|h| hex_distance(h.pos.pos.coord, state.explorer.pos.coord))
                .min()
                && min_d <= 1
            {
                score -= 0.10;
            }
        }
        (
            SoloArchetypeConfig::DevilsArithmetic { .. },
            ArchetypeState::DevilsArithmetic(da),
        ) => {
            score += (f32::from(da.lives) - 1.5) * 0.08;
            score -= da.overpay_events as f32 * 0.08;
        }
        (SoloArchetypeConfig::NoHonorAmongThieves { .. }, ArchetypeState::NoHonor(nh)) => {
            score += (f32::from(nh.lives) - 1.0) * 0.10;
            score += f32::from(nh.cased_this_turn) * 0.05;
            score -= nh.busts as f32 * 0.10;
        }
        (SoloArchetypeConfig::UsurpersWake { .. }, ArchetypeState::UsurpersWake(uw)) => {
            score += (uw.player_claimed.len() as f32 - uw.rival_claimed.len() as f32) * 0.05;
            score -= f32::from(uw.hazard_debt) * 0.05;
        }
        (SoloArchetypeConfig::TheFerryman { .. }, ArchetypeState::Ferryman(f)) => {
            score += (f32::from(f.travel_allowance) - 3.0) * 0.05;
            let target = if f.carrying && f.validation_mask == 0b11 {
                f.dest_coord
            } else if !f.carrying {
                f.passenger_coord
            } else {
                state.explorer.pos.coord
            };
            score -= hex_distance(state.explorer.pos.coord, target) as f32 * 0.02;
        }
        (SoloArchetypeConfig::OuroborosHex { .. }, ArchetypeState::Ouroboros(ob)) => {
            score += (f32::from(ob.lives) - 1.0) * 0.08;
        }
        _ => {}
    }

    score.clamp(-0.65, 0.65)
}

/// Immediate 1-action observable score used by `GreedyAgent` and fast rollouts.
fn greedy_action_score(state: &SoloState, action: SoloAction) -> f32 {
    let Ok(next) = apply_action(state, action) else {
        return -2.0;
    };
    let mut s = evaluate_state_lexicographic(&next);
    // Small tie-breaking reward for making a live scoring match or connecting goal-matching cards.
    if let SoloAction::PlayCard { card_id, coord, .. } = action {
        let gm = labyrinth_solo::modes::active_goal_power_mask(state);
        if (state.card(card_id).power_mask() & gm) != 0 {
            s += 0.03;
        }
        if hex_distance(coord, state.explorer.pos.coord) == 1 {
            s += 0.02;
        }
    }
    if let SoloAction::ChoosePower { power } = action
        && !matches!(power, labyrinth_rules::types::Power::Curiosity)
    {
        s += 0.01;
    }
    s
}

struct IsmctsEdge {
    action: SoloAction,
    visits: u32,
    avail_visits: u32,
    value_sum: f32,
    child: Option<usize>,
}

struct IsmctsNode {
    edges: Vec<IsmctsEdge>,
}

impl IsmctsNode {
    fn new() -> Self {
        Self { edges: Vec::new() }
    }
}

/// Selects an action using Top-16 progressively widened `Ismcts128` (`8..28` rollouts per
/// candidate instead of `2.0`) and returns a pure multi-visit Q-sharpened imitation policy
/// (`softmax((Q - Q_max) / 0.05)` over `visits >= 2` candidates; zero noisy `0.65` one-hot spike!).
pub fn choose_action_with_q_policy(
    state: &SoloState,
    cfg: SoloAgentConfig,
    rng: &mut SplitMix64,
) -> (SoloAction, Vec<(SoloAction, f32)>, f32, f32) {
    let (sims, rollout_cap, oracle) = match cfg.tier {
        SoloAgentTier::Ismcts128 => (128usize, 22usize, false),
        SoloAgentTier::Oracle384 => (384usize, 28usize, true),
        SoloAgentTier::Ismcts32
        | SoloAgentTier::Random
        | SoloAgentTier::Greedy
        | SoloAgentTier::NeuralPolicy
        | SoloAgentTier::AlphaZero => (32usize, 14usize, false),
    };
    run_so_ismcts_inner(state, sims, rollout_cap, cfg.c_puct, oracle, true, rng)
}

/// Top-12 progressive widening candidate pre-filter for warm-start teacher search when `K > 12`.
/// Uses fast spatial/5-step lookahead for `PlayCard` (stratified to keep top 3 per hand card so
/// no hand card is starved!) + `greedy_action_score` elsewhere, keeping 10 scored + 2 random.
fn select_widened_root_candidates(
    state: &SoloState,
    legal: &[SoloAction],
    rng: &mut SplitMix64,
) -> Vec<SoloAction> {
    const TARGET_K: usize = 12;
    const TOP_SCORED: usize = 10;
    if legal.len() <= TARGET_K {
        return legal.to_vec();
    }
    let mut scored: Vec<(usize, SoloAction, f32)> = legal
        .iter()
        .enumerate()
        .map(|(idx, &a)| {
            let sc = if let SoloAction::PlayCard {
                card_id,
                coord,
                rotation,
            } = a
            {
                quick_play_card_score(state, card_id, coord, rotation)
            } else {
                greedy_action_score(state, a)
            };
            (idx, a, sc)
        })
        .collect();
    scored.sort_by(|a, b| b.2.total_cmp(&a.2));

    let mut chosen_mask = vec![false; legal.len()];
    let mut out = Vec::with_capacity(TARGET_K);

    // For PlayCard, guarantee up to top 3 placements from each hand card before filling remaining slots!
    if matches!(state.phase, SoloPhase::PlayCard { .. }) {
        for &hc in &state.hand {
            let mut per_card = 0usize;
            for &(idx, act, _) in &scored {
                if chosen_mask[idx] {
                    continue;
                }
                if matches!(act, SoloAction::PlayCard { card_id, .. } if card_id == hc) {
                    chosen_mask[idx] = true;
                    out.push(act);
                    per_card += 1;
                    if per_card >= 3 || out.len() >= TOP_SCORED {
                        break;
                    }
                }
            }
            if out.len() >= TOP_SCORED {
                break;
            }
        }
    }

    for &(idx, act, _) in &scored {
        if out.len() >= TOP_SCORED {
            break;
        }
        if !chosen_mask[idx] {
            chosen_mask[idx] = true;
            out.push(act);
        }
    }

    // Add 2 uniformly sampled remaining actions for exploration diversity!
    let mut remaining: Vec<usize> = (0..legal.len()).filter(|&i| !chosen_mask[i]).collect();
    while out.len() < TARGET_K && !remaining.is_empty() {
        let pick = rng.gen_range_usize(remaining.len());
        let idx = remaining.swap_remove(pick);
        out.push(legal[idx]);
    }
    out
}

/// Selects an action and returns `(chosen_action, root_policy_dist, q_gap, est_p_win)`.
pub fn choose_action_with_policy(
    state: &SoloState,
    cfg: SoloAgentConfig,
    rng: &mut SplitMix64,
) -> (SoloAction, Vec<(SoloAction, f32)>, f32, f32) {
    match cfg.tier {
        SoloAgentTier::Random => {
            let legal = get_all_legal_actions(state);
            let idx = rng.gen_range_usize(legal.len());
            let act = legal[idx];
            let p = 1.0 / legal.len().max(1) as f32;
            let dist = legal.into_iter().map(|a| (a, p)).collect();
            (act, dist, 0.0, 0.5)
        }
        SoloAgentTier::Greedy => {
            let legal = get_legal_actions(state, MAX_CANDIDATE_ACTIONS);
            if legal.len() == 1 {
                let a = legal[0];
                let q = greedy_action_score(state, a);
                return (a, vec![(a, 1.0)], 0.0, f32::midpoint(q, 1.0).clamp(0.0, 1.0));
            }
            let mut scored: Vec<(SoloAction, f32)> = legal
                .into_iter()
                .map(|a| (a, greedy_action_score(state, a)))
                .collect();
            scored.sort_by(|a, b| b.1.total_cmp(&a.1));
            let best_a = scored[0].0;
            let q_best = scored[0].1;
            let q_2nd = scored[1].1;
            let q_gap = (q_best - q_2nd).max(0.0);
            let dist = vec![(best_a, 1.0)];
            (best_a, dist, q_gap, f32::midpoint(q_best, 1.0).clamp(0.0, 1.0))
        }
        SoloAgentTier::Ismcts32
        | SoloAgentTier::Ismcts128
        | SoloAgentTier::Oracle384
        | SoloAgentTier::NeuralPolicy
        | SoloAgentTier::AlphaZero => {
            let (sims, rollout_cap, oracle) = match cfg.tier {
                SoloAgentTier::Ismcts128 => (128usize, 22usize, false),
                SoloAgentTier::Oracle384 => (384usize, 28usize, true),
                SoloAgentTier::Ismcts32
                | SoloAgentTier::Random
                | SoloAgentTier::Greedy
                | SoloAgentTier::NeuralPolicy
                | SoloAgentTier::AlphaZero => (32usize, 14usize, false),
            };
            run_so_ismcts_inner(state, sims, rollout_cap, cfg.c_puct, oracle, false, rng)
        }
    }
}

/// True Single-Observer ISMCTS (Cowling et al. 2012, fixes C4!):
/// - Determinizes ALL hidden cards (`unseen_reserve`, `draw_pile` middle, `clock_pile`,
///   `tribute_piles`) at every root simulation unless `oracle_perfect_info == true`.
/// - Filters UCT selection strictly to edges legal in the CURRENT determinization.
/// - Tracks per-edge `avail_visits` so rarely-drawn `CardId`s don't get unbounded exploration bonus.
fn run_so_ismcts_inner(
    root_state: &SoloState,
    sims: usize,
    rollout_cap: usize,
    c_puct: f32,
    oracle_perfect_info: bool,
    q_sharpened_dist: bool,
    rng: &mut SplitMix64,
) -> (SoloAction, Vec<(SoloAction, f32)>, f32, f32) {
    let all_root_legal = get_legal_actions(root_state, MAX_CANDIDATE_ACTIONS);
    if all_root_legal.len() == 1 {
        let a = all_root_legal[0];
        let q = evaluate_state_lexicographic(root_state);
        return (a, vec![(a, 1.0)], 0.0, f32::midpoint(q, 1.0).clamp(0.0, 1.0));
    }
    let root_legal = if q_sharpened_dist && all_root_legal.len() > 12 {
        select_widened_root_candidates(root_state, &all_root_legal, rng)
    } else {
        all_root_legal
    };

    let mut arena: Vec<IsmctsNode> = Vec::with_capacity(sims + 1);
    arena.push(IsmctsNode::new());
    for &a in &root_legal {
        arena[0].edges.push(IsmctsEdge {
            action: a,
            visits: 0,
            avail_visits: 0,
            value_sum: 0.0,
            child: None,
        });
    }

    let mut path: Vec<(usize, usize)> = Vec::with_capacity(24);
    for _ in 0..sims {
        let mut det = root_state.clone();
        if !oracle_perfect_info {
            determinize_hidden_cards(&mut det, rng);
        }
        path.clear();
        let mut node_idx = 0usize;
        let mut depth = 0usize;

        let leaf_value = loop {
            if matches!(det.phase, SoloPhase::GameOver { .. }) || depth >= 16 {
                break evaluate_state_lexicographic(&det);
            }
            let legal = if node_idx == 0 {
                root_legal.clone()
            } else {
                get_legal_actions(&det, MAX_CANDIDATE_ACTIONS)
            };
            if legal.is_empty() {
                break evaluate_state_lexicographic(&det);
            }

            // Ensure every legal action in this determinization has an edge and bump avail_visits.
            let mut legal_edge_indices: Vec<usize> = Vec::with_capacity(legal.len());
            for &a in &legal {
                let ei = if let Some(pos) = arena[node_idx].edges.iter().position(|e| e.action == a)
                {
                    pos
                } else {
                    let pos = arena[node_idx].edges.len();
                    arena[node_idx].edges.push(IsmctsEdge {
                        action: a,
                        visits: 0,
                        avail_visits: 0,
                        value_sum: 0.0,
                        child: None,
                    });
                    pos
                };
                arena[node_idx].edges[ei].avail_visits += 1;
                legal_edge_indices.push(ei);
            }

            // Expansion: pick an unvisited legal edge if any (random tiebreak for diversity).
            let unvisited: Vec<usize> = legal_edge_indices
                .iter()
                .copied()
                .filter(|&ei| arena[node_idx].edges[ei].visits == 0)
                .collect();

            if !unvisited.is_empty() {
                let chosen_ei = unvisited[rng.gen_range_usize(unvisited.len())];
                let act = arena[node_idx].edges[chosen_ei].action;
                let Ok(next) = apply_action(&det, act) else {
                    break evaluate_state_lexicographic(&det);
                };
                let child_idx = arena.len();
                arena.push(IsmctsNode::new());
                arena[node_idx].edges[chosen_ei].child = Some(child_idx);
                path.push((node_idx, chosen_ei));
                det = next;
                break fast_rollout(&mut det, rollout_cap, rng);
            }

            // Selection: UCT with `avail_visits` denominator (Cowling et al. 2012).
            let mut best_ei = legal_edge_indices[0];
            let mut best_ucb = f32::NEG_INFINITY;
            for ei in legal_edge_indices {
                let e = &arena[node_idx].edges[ei];
                let q = e.value_sum / e.visits.max(1) as f32;
                let explore = c_puct * ((e.avail_visits.max(1) as f32).ln() / e.visits.max(1) as f32).sqrt();
                let ucb = q + explore;
                if ucb > best_ucb {
                    best_ucb = ucb;
                    best_ei = ei;
                }
            }

            let act = arena[node_idx].edges[best_ei].action;
            let Ok(next) = apply_action(&det, act) else {
                break evaluate_state_lexicographic(&det);
            };
            path.push((node_idx, best_ei));
            det = next;
            depth += 1;

            if let Some(ci) = arena[node_idx].edges[best_ei].child {
                node_idx = ci;
            } else {
                let child_idx = arena.len();
                arena.push(IsmctsNode::new());
                arena[node_idx].edges[best_ei].child = Some(child_idx);
                break fast_rollout(&mut det, rollout_cap, rng);
            }
        };

        for &(ni, ei) in &path {
            let e = &mut arena[ni].edges[ei];
            e.visits += 1;
            e.value_sum += leaf_value;
        }
    }

    // Aggregate visit distribution and Q gap at root.
    let total_visits: f32 = arena[0].edges.iter().map(|e| e.visits as f32).sum::<f32>().max(1.0);
    let mut ranked: Vec<(SoloAction, u32, f32)> = arena[0]
        .edges
        .iter()
        .map(|e| {
            let q = if e.visits > 0 {
                e.value_sum / e.visits as f32
            } else {
                -1.0
            };
            (e.action, e.visits, q)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.total_cmp(&a.2)));

    let best_act = ranked[0].0;
    let q_best = ranked[0].2;
    let q_2nd = ranked[1].2;
    let q_gap = (q_best - q_2nd).max(0.0);
    let p_win = f32::midpoint(q_best, 1.0).clamp(0.0, 1.0);
    let dist = if q_sharpened_dist {
        let has_multi = ranked.iter().any(|x| x.1 >= 2);
        let min_visits = if has_multi { 2 } else { 1 };
        let max_q = ranked
            .iter()
            .filter(|x| x.1 >= min_visits)
            .map(|x| x.2)
            .fold(f32::NEG_INFINITY, f32::max);
        let mut exps: Vec<(SoloAction, f32)> = ranked
            .iter()
            .filter(|x| x.1 >= min_visits)
            .map(|&(a, v, q)| (a, (v as f32).powf(1.25) * ((q - max_q) / 0.04).exp()))
            .collect();
        let sum_e: f32 = exps.iter().map(|x| x.1).sum::<f32>().max(1e-12);
        for (_, p) in &mut exps {
            *p /= sum_e;
        }
        exps
    } else {
        ranked
            .into_iter()
            .filter(|x| x.1 > 0)
            .map(|(a, v, _)| (a, v as f32 / total_visits))
            .collect()
    };

    (best_act, dist, q_gap, p_win)
}

fn fast_rollout(state: &mut SoloState, steps: usize, rng: &mut SplitMix64) -> f32 {
    for _ in 0..steps {
        if matches!(state.phase, SoloPhase::GameOver { .. }) {
            break;
        }
        let legal = get_legal_actions(state, 12);
        if legal.is_empty() {
            break;
        }
        // Sample 1-step greedy over a small subset to keep rollouts fast & smart.
        let picked = if legal.len() <= 2 {
            let a0 = legal[0];
            if legal.len() == 1 {
                a0
            } else if rng.gen_range_usize(5) == 0 {
                legal[rng.gen_range_usize(legal.len())]
            } else {
                let s0 = greedy_action_score(state, legal[0]);
                let s1 = greedy_action_score(state, legal[1]);
                if s0 >= s1 { legal[0] } else { legal[1] }
            }
        } else if rng.gen_range_usize(4) == 0 {
            legal[rng.gen_range_usize(legal.len())]
        } else {
            let mut best_a = legal[0];
            let mut best_s = f32::NEG_INFINITY;
            for _ in 0..3 {
                let cand = legal[rng.gen_range_usize(legal.len())];
                let s = greedy_action_score(state, cand);
                if s > best_s {
                    best_s = s;
                    best_a = cand;
                }
            }
            best_a
        };
        let Ok(next) = apply_action(state, picked) else {
            break;
        };
        *state = next;
    }
    evaluate_state_lexicographic(state)
}
