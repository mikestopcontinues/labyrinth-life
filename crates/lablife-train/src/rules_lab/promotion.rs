use super::{RulesLabAxes, RulesLabRow};

pub(super) fn effective_cell_games(
    ax: &RulesLabAxes,
    games: usize,
    incoherent_games: Option<usize>,
) -> usize {
    match incoherent_games {
        Some(ig) if !is_coherent_void(ax) => ig.max(1),
        _ => games,
    }
}

pub(super) fn is_coherent_void(ax: &RulesLabAxes) -> bool {
    !(ax.void_rule == "optional-swap"
        && matches!(ax.hazards.as_str(), "canonical" | "mismatch-only"))
}

/// Promotes Open-Table configs to Wave 2 (`36`: `20 Choice + 8 Play-Move-Power + 8 Move-First`)
/// or Wave 3 (`8`: `4 Choice + 2 Play-Move-Power + 2 Move-First`), excluding empirically incoherent
/// `0-pt Void + Optional-Swap` configs. If a stratum has fewer eligible configs than its quota,
/// remaining slots spill over to the highest-ranked remaining eligible configs globally.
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
        .filter(|(_, arr)| is_coherent_void(&arr[0].axes))
        .map(|(id, arr)| {
            let pass_cnt = arr.iter().filter(|r| r.hard_gate_passed).count();
            let catastrophic = arr
                .iter()
                .any(|r| r.effective_sd_or_draw_rate() > 0.30 || r.max_power_fizzle_rate > 0.15);
            let eligible = if wave == 3 {
                pass_cnt == arr.len() && !catastrophic
            } else {
                // In Wave 1 -> Wave 2, tolerate at most 1 noisy tail-gate miss at small N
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

    let quotas: &[(&str, usize)] = if wave == 2 {
        &[("choice", 20), ("play-then-move", 8), ("move-first", 8)]
    } else {
        &[("choice", 4), ("play-then-move", 2), ("move-first", 2)]
    };
    let keep_k: usize = quotas.iter().map(|(_, q)| *q).sum();

    let mut picked_ids = std::collections::HashSet::new();
    let mut picked_spatial = std::collections::HashSet::new();
    let mut selected: Vec<RulesLabAxes> = Vec::with_capacity(keep_k);

    // 1) Fill each turn-order stratum quota from eligible coherent candidates.
    //    In Wave 3, deduplicate by core spatial mechanics `(turn_order, hazards, void_rule, hazard_move)`
    //    so power-package clones never consume finalist slots.
    for &(to, quota) in quotas {
        let mut taken = 0usize;
        for c in &all {
            if taken >= quota {
                break;
            }
            let spatial_key = (
                c.axes.turn_order.as_str(),
                c.axes.hazards.as_str(),
                c.axes.void_rule.as_str(),
                c.axes.hazard_move.as_str(),
            );
            if c.eligible
                && c.axes.turn_order == to
                && !picked_ids.contains(&c.id)
                && (wave != 3 || !picked_spatial.contains(&spatial_key))
            {
                picked_ids.insert(c.id.clone());
                picked_spatial.insert(spatial_key);
                selected.push(c.axes.clone());
                taken += 1;
            }
        }
    }

    // 2) Spill over any unfilled slots to the highest-ranked remaining coherent candidates globally.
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
