use super::{EncodedContext, STATE_DIM};
use lablife_rules::engine::{active_goal_power_mask, is_teammate, partner_seat};
use lablife_rules::types::{ChaptersMode, GamePhase, GameState, PlayerId, Power, TwoPlayerMode};

/// Fills `v12` state slots `232..288` (`56` dims):
/// - `232..248`: Threat-weighted opponent Goal power demand (permutation-invariant)
/// - `248..264`: Next-seat opponent Goal power mask
/// - `264..280`: `OpenMarket` face-up power histogram
/// - `280..288`: Wave-A/B live dynamic state (`final_round`, `chapters`, `paused_move`, `side_hustle`, `market`, `twin`)
pub(super) fn fill_v12_state_block(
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

    // 232..248: Threat-Weighted Opponent Goal Power Demand
    if ctx.inv_opp_w > 0.0 {
        for p in &state.players {
            if is_teammate(state, p.id, actor_id) {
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

    // 248..264: Next-Seat Opponent Goal Power Mask
    if n >= 2 {
        let mut next_opp = None;
        for step in 1..n {
            let cand = ((actor_id as usize + step) % n) as PlayerId;
            if !is_teammate(state, cand, actor_id) {
                next_opp = Some(cand);
                break;
            }
        }
        if let Some(nid) = next_opp {
            let gm = active_goal_power_mask(state, &state.players[nid as usize]);
            for pw in Power::ALL {
                if (gm & pw.bit()) != 0 {
                    f[248 + pw.index()] = 1.0;
                }
            }
        }
    }

    // 264..280: OpenMarket Face-Up Power Histogram
    for &mcid in &state.market_cards {
        let mc = state.card(mcid);
        let p0 = mc.powers[0].index();
        let p1 = mc.powers[1].index();
        f[264 + p0] = (f[264 + p0] + 0.5).min(1.0);
        f[264 + p1] = (f[264 + p1] + 0.5).min(1.0);
    }

    // 280..288: Wave-A/B live dynamic state
    f[280] = if state.final_round_triggered {
        1.0
    } else {
        0.0
    };
    f[281] = (f32::from(me.chapters_completed) / 2.0).clamp(0.0, 1.0);
    if rs.chapters_mode != ChaptersMode::Off {
        let ctarget =
            if state.is_twin_explorers && rs.two_player_mode == TwoPlayerMode::TwinExplorersSum {
                (eff_target + 1) / 2
            } else {
                eff_target
            };
        let (thresholds, n_thresh) = rs.chapters_mode.thresholds(ctarget);
        if me.chapters_completed < n_thresh {
            let next_t = thresholds[me.chapters_completed as usize];
            f[282] = ((next_t - me.score) as f32 / target).clamp(0.0, 1.0);
        }
    }
    f[283] = if state.paused_move.is_some() {
        1.0
    } else {
        0.0
    };
    f[284] = if state.side_hustle_followup.is_some() {
        1.0
    } else {
        0.0
    };
    f[285] = if matches!(state.phase, GamePhase::DraftMarket { .. }) {
        1.0
    } else {
        0.0
    };
    let flush_thresh = (state.players.len() as f32).clamp(2.0, 3.0);
    f[286] = (f32::from(state.market_blind_streak) / flush_thresh).clamp(0.0, 1.0);
    if let Some(partner_id) = partner_seat(state, actor_id) {
        f[287] = ((state.players[partner_id as usize].score as f32) / target).clamp(-0.5, 1.5);
    }
}
