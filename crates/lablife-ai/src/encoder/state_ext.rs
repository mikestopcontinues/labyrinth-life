use super::{EncodedContext, STATE_DIM};
use lablife_rules::engine::active_goal_power_mask;
use lablife_rules::types::{ChaptersMode, GamePhase, GameState, PlayerId, Power};

/// Fills `v13` state slots `232..288` (`56` dims):
/// - `232..248`: Threat-weighted opponent Goal power demand (permutation-invariant)
/// - `248..264`: Next-seat opponent Goal power mask
/// - `264..280`: Known opponent hand power histogram (strictly gated by `card_known_by`)
/// - `280..288`: Dynamic `v13` state (`chapters`, `side_hustle`, `CharmSwap`, `PickGoal`, card shields)
pub(super) fn fill_v13_state_block(
    state: &GameState,
    ctx: &EncodedContext,
    actor_id: PlayerId,
    eff_target: i16,
    target: f32,
    f: &mut [f32; STATE_DIM],
) {
    let n = state.players.len();
    let rs = &state.ruleset;
    let me = &state.players[actor_id as usize];

    if ctx.inv_opp_w > 0.0 {
        for p in &state.players {
            if p.id == actor_id {
                continue;
            }
            let w = ctx.opp_weights[p.id as usize] * ctx.inv_opp_w;
            let gm = active_goal_power_mask(state, p);
            for pw in Power::ALL {
                if (gm & pw.bit()) != 0 {
                    f[232 + pw.index()] += w;
                }
            }
        }
    }

    if n >= 2 {
        let next_opp = ((actor_id as usize + 1) % n) as PlayerId;
        let gm = active_goal_power_mask(state, &state.players[next_opp as usize]);
        for pw in Power::ALL {
            if (gm & pw.bit()) != 0 {
                f[248 + pw.index()] = 1.0;
            }
        }
    }

    // 264..280: Known opponent hand cards ONLY (zero hidden-info leakage!)
    for p in &state.players {
        if p.id == actor_id {
            continue;
        }
        for (pos, &cid) in p.hand.iter().enumerate() {
            if !p.card_known_by(pos, actor_id) {
                continue;
            }
            let c = state.card(cid);
            let p0 = c.powers[0].index();
            let p1 = c.powers[1].index();
            f[264 + p0] = (f[264 + p0] + 0.33).min(1.0);
            f[264 + p1] = (f[264 + p1] + 0.33).min(1.0);
        }
    }

    // 280..288: Dynamic v13 state block
    f[280] = (f32::from(me.chapters_completed) / 2.0).clamp(0.0, 1.0);
    if rs.chapters != ChaptersMode::Off {
        let (thresholds, n_thresh) = rs.chapters.thresholds(eff_target);
        if me.chapters_completed < n_thresh {
            let next_t = thresholds[me.chapters_completed as usize];
            f[281] = ((next_t - me.score) as f32 / target).clamp(0.0, 1.0);
        }
    }
    f[282] = if state.side_hustle_followup.is_some() {
        1.0
    } else {
        0.0
    };
    f[283] = if matches!(state.phase, GamePhase::CharmSwap { .. }) {
        1.0
    } else {
        0.0
    };
    f[284] = if matches!(state.phase, GamePhase::PickGoalFromHand { .. }) {
        1.0
    } else {
        0.0
    };
    let my_matches = ctx.matches_before_u32[actor_id as usize];
    if my_matches > 0 {
        f[285] =
            (ctx.shielded_matches[actor_id as usize] as f32 / my_matches as f32).clamp(0.0, 1.0);
    }
    if let Some(t1_id) = ctx.t1_opt {
        let t1_matches = ctx.matches_before_u32[t1_id as usize];
        if t1_matches > 0 {
            f[286] =
                (ctx.shielded_matches[t1_id as usize] as f32 / t1_matches as f32).clamp(0.0, 1.0);
        }
    }
    f[287] = (ctx.total_shielded_cards as f32 / 6.0).clamp(0.0, 1.0);
}
