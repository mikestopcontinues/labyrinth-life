use super::{RulesLabAxes, RulesLabRow};

pub(super) const fn effective_cell_games(
    _ax: &RulesLabAxes,
    games: usize,
    _incoherent_games: Option<usize>,
) -> usize {
    games
}

/// Every `v13` algebraic `RulesetSpec` v4 combination is coherent by construction.
pub(super) const fn is_coherent_void(_ax: &RulesLabAxes) -> bool {
    true
}

/// Promotes Open-Table configs to Wave 2 (`36`) or Wave 3 (`8`), deduplicating Wave 3 finalists
/// by spatial/defense core `(hazard_move, goal_swap, sanctuary_slot, sanctuary_mode)` so clones
/// never consume finalist slots.
pub(super) fn select_promoted_axes(prev_rows: &[RulesLabRow], wave: u8) -> Vec<RulesLabAxes> {
    #[derive(Clone)]
    struct Candidate {
        id: String,
        eligible: bool,
        promo_score: f32,
        axes: RulesLabAxes,
    }

    let mut by_id: std::collections::BTreeMap<String, Vec<&RulesLabRow>> =
        std::collections::BTreeMap::new();
    for r in prev_rows {
        if r.axes.board == "open" {
            by_id.entry(r.id.clone()).or_default().push(r);
        }
    }

    let mut all: Vec<Candidate> = by_id
        .into_iter()
        .map(|(id, arr)| {
            let pass_cnt = arr.iter().filter(|r| r.hard_gate_passed).count();
            let catastrophic = arr
                .iter()
                .any(|r| r.effective_sd_or_draw_rate() > 0.30 || r.max_power_fizzle_rate > 0.15);
            let eligible = if wave == 3 {
                pass_cnt == arr.len() && !catastrophic
            } else {
                pass_cnt + 1 >= arr.len() && !catastrophic
            };
            let mean_p = arr.iter().map(|r| r.pareto_mean).sum::<f32>() / (arr.len() as f32);
            let min_p = arr
                .iter()
                .map(|r| r.pareto_mean)
                .fold(f32::INFINITY, f32::min);
            let mean_sk = arr.iter().map(|r| r.pillar_skill).sum::<f32>() / (arr.len() as f32);
            let promo_score = if wave == 3 {
                0.75 * mean_p + 0.15 * min_p + 0.10 * mean_sk
                    - 0.15 * (arr[0].axes.rules_weight as f32)
            } else {
                0.70 * mean_p + 0.30 * min_p - 0.15 * (arr[0].axes.rules_weight as f32)
            };
            Candidate {
                id,
                eligible,
                promo_score,
                axes: arr[0].axes.clone(),
            }
        })
        .collect();

    all.sort_by(|a, b| {
        b.eligible
            .cmp(&a.eligible)
            .then(b.promo_score.total_cmp(&a.promo_score))
            .then(a.id.cmp(&b.id))
    });

    let keep_k: usize = if wave == 2 { 36 } else { 8 };
    let mut picked_ids = std::collections::HashSet::new();
    let mut picked_core = std::collections::HashSet::new();
    let mut selected: Vec<RulesLabAxes> = Vec::with_capacity(keep_k);

    for c in &all {
        if selected.len() >= keep_k {
            break;
        }
        let core_key = (
            c.axes.hazard_move.as_str(),
            c.axes.goal_swap.as_str(),
            c.axes.sanctuary_slot.as_str(),
            c.axes.sanctuary_mode.as_str(),
        );
        if c.eligible
            && !picked_ids.contains(&c.id)
            && (wave != 3 || !picked_core.contains(&core_key))
        {
            picked_ids.insert(c.id.clone());
            picked_core.insert(core_key);
            selected.push(c.axes.clone());
        }
    }

    if selected.len() < keep_k {
        for c in &all {
            if selected.len() >= keep_k {
                break;
            }
            if !picked_ids.contains(&c.id) {
                picked_ids.insert(c.id.clone());
                selected.push(c.axes.clone());
            }
        }
    }

    selected
}
