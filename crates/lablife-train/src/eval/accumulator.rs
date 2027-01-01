use super::types::{ArenaMatchResult, SingleGameStats};
use serde::{Deserialize, Serialize};

fn is_zero_u64_16(arr: &[u64; 16]) -> bool {
    arr.iter().all(|&v| v == 0)
}

fn is_zero_pair_wins(arr: &[[u32; 16]; 16]) -> bool {
    arr.iter().all(|row| row.iter().all(|&v| v == 0))
}

/// Lossless, associative per-match accumulator enabling prefix-preserving CRN ASHA
/// (`merge(acc(0..12), acc(12..24)).finalize()` is bit-identical to monolithic `acc(0..24)`!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArenaMatchAccumulator {
    pub n: usize,
    pub games: usize,
    pub total_wins: Vec<f32>,
    pub total_phys_wins: Vec<f32>,
    pub total_ranks: Vec<f32>,
    pub turns_vec: Vec<u32>,
    pub turn_sum: f32,
    pub sd_sum: f32,
    pub draw_sum: f32,
    #[serde(default)]
    pub sd_or_draw_sum: f32,
    pub spread_sum: f32,
    pub ru_margin_sum: f32,
    pub de_sum: f32,
    pub void_sum: f32,
    pub sab_sum: f32,
    pub lc_sum: f32,
    pub late_lc_sum: f32,
    pub close_2nd_sum: f32,
    pub mid_won_sum: f32,
    pub mid_cnt: f32,
    pub ent_sum: f32,
    pub kl_sum: f32,
    pub overthrow_sum: f32,
    pub q_spread_sum: f32,
    pub brier_sum: f32,
    pub brier_cnt: u64,
    pub sanc_self_sum: f32,
    pub sanc_perim_sum: f32,
    #[serde(default)]
    pub sanc_card_sum: f32,
    #[serde(default)]
    pub charm_peeks_sum: f32,
    #[serde(default)]
    pub charm_swaps_sum: f32,
    #[serde(default)]
    pub pick_goal_from_hand_sum: f32,
    #[serde(default)]
    pub chapter_pivots_sum: f32,
    #[serde(default)]
    pub side_hustle_triggers_sum: f32,
    #[serde(default)]
    pub greed_reinventions_sum: f32,
    pub void_swap_sum: f32,
    pub void_keep_sum: f32,
    pub vvl_tot: u64,
    pub ded_tot: u64,
    pub mv_tot: u64,
    pub end_loss_tot: u64,
    pub unclamp_tot: u64,
    pub scoring_turn_tot: u64,
    pub pturn_tot: u64,
    pub cmd_dmg_tot: u64,
    pub self_gain_tot: u64,
    #[serde(default, skip_serializing_if = "is_zero_u64_16")]
    pub pwr_totals: [u64; 16],
    #[serde(default, skip_serializing_if = "is_zero_u64_16")]
    pub pwr_fizzle_totals: [u64; 16],
    #[serde(default, skip_serializing_if = "is_zero_u64_16")]
    pub forced_pwr_fizzle_totals: [u64; 16],
    #[serde(default, skip_serializing_if = "is_zero_u64_16")]
    pub pwr_off_totals: [u64; 16],
    #[serde(default, skip_serializing_if = "is_zero_u64_16")]
    pub pwr_cho_totals: [u64; 16],
    #[serde(default, skip_serializing_if = "is_zero_u64_16")]
    pub h_held_totals: [u64; 16],
    #[serde(default, skip_serializing_if = "is_zero_u64_16")]
    pub h_play_totals: [u64; 16],
    #[serde(default, skip_serializing_if = "is_zero_pair_wins")]
    pub pair_wins_totals: [[u32; 16]; 16],
}

impl ArenaMatchAccumulator {
    pub fn new(n: usize) -> Self {
        Self {
            n,
            games: 0,
            total_wins: vec![0.0; n],
            total_phys_wins: vec![0.0; n],
            total_ranks: vec![0.0; n],
            turns_vec: Vec::new(),
            turn_sum: 0.0,
            sd_sum: 0.0,
            draw_sum: 0.0,
            sd_or_draw_sum: 0.0,
            spread_sum: 0.0,
            ru_margin_sum: 0.0,
            de_sum: 0.0,
            void_sum: 0.0,
            sab_sum: 0.0,
            lc_sum: 0.0,
            late_lc_sum: 0.0,
            close_2nd_sum: 0.0,
            mid_won_sum: 0.0,
            mid_cnt: 0.0,
            ent_sum: 0.0,
            kl_sum: 0.0,
            overthrow_sum: 0.0,
            q_spread_sum: 0.0,
            brier_sum: 0.0,
            brier_cnt: 0,
            sanc_self_sum: 0.0,
            sanc_perim_sum: 0.0,
            sanc_card_sum: 0.0,
            charm_peeks_sum: 0.0,
            charm_swaps_sum: 0.0,
            pick_goal_from_hand_sum: 0.0,
            chapter_pivots_sum: 0.0,
            side_hustle_triggers_sum: 0.0,
            greed_reinventions_sum: 0.0,
            void_swap_sum: 0.0,
            void_keep_sum: 0.0,
            vvl_tot: 0,
            ded_tot: 0,
            mv_tot: 0,
            end_loss_tot: 0,
            unclamp_tot: 0,
            scoring_turn_tot: 0,
            pturn_tot: 0,
            cmd_dmg_tot: 0,
            self_gain_tot: 0,
            pwr_totals: [0; 16],
            pwr_fizzle_totals: [0; 16],
            forced_pwr_fizzle_totals: [0; 16],
            pwr_off_totals: [0; 16],
            pwr_cho_totals: [0; 16],
            h_held_totals: [0; 16],
            h_play_totals: [0; 16],
            pair_wins_totals: [[0; 16]; 16],
        }
    }

    /// Fast rank/win-only update for asymmetric skill matches (`ec`, `cp`, `mix`), whose readers
    /// only consume `games`, `win_rates`, and `avg_rank_scores`. Keeps power histograms zeroed so
    /// `serde` omits ~1 KB of dead arrays per accumulator in `bayes-cells.json` and WAL entries.
    pub fn push_rank_only(&mut self, r: &SingleGameStats) {
        self.games += 1;
        for i in 0..self.n {
            self.total_wins[i] += r.wins[i];
            self.total_phys_wins[i] += r.phys_wins[i];
            self.total_ranks[i] += r.rank_scores[i];
        }
    }

    /// Zeros unused power/turn telemetry on legacy `ec`/`cp`/`mix` accumulators loaded from older
    /// sidecars so compaction omits dead histogram JSON without altering `win_rates` or `avg_rank_scores`.
    pub fn clear_unused_power_stats(&mut self) {
        self.turns_vec.clear();
        self.turns_vec.shrink_to_fit();
        self.pwr_totals = [0; 16];
        self.pwr_fizzle_totals = [0; 16];
        self.forced_pwr_fizzle_totals = [0; 16];
        self.pwr_off_totals = [0; 16];
        self.pwr_cho_totals = [0; 16];
        self.h_held_totals = [0; 16];
        self.h_play_totals = [0; 16];
        self.pair_wins_totals = [[0; 16]; 16];
    }

    pub fn push(&mut self, r: &SingleGameStats) {
        self.games += 1;
        for i in 0..self.n {
            self.total_wins[i] += r.wins[i];
            self.total_phys_wins[i] += r.phys_wins[i];
            self.total_ranks[i] += r.rank_scores[i];
        }
        self.turns_vec.push(r.turns);
        self.turn_sum += r.turns as f32;
        if r.sd {
            self.sd_sum += 1.0;
        }
        if r.is_draw {
            self.draw_sum += 1.0;
        }
        if r.sd || r.is_draw {
            self.sd_or_draw_sum += 1.0;
        }
        self.spread_sum += r.spread;
        self.ru_margin_sum += r.runner_up_margin;
        self.de_sum += r.dead_ends as f32;
        self.void_sum += r.voids as f32;
        self.sab_sum += r.sabotage as f32;
        self.lc_sum += r.lead_changes as f32;
        self.late_lc_sum += r.late_lead_changes as f32;
        self.close_2nd_sum += r.close_tension_2nd;
        if r.has_mid {
            self.mid_won_sum += r.mid_leader_won;
            self.mid_cnt += 1.0;
        }
        self.ent_sum += r.avg_ent;
        self.kl_sum += r.avg_kl;
        self.overthrow_sum += r.overthrow_rate;
        self.q_spread_sum += r.avg_q_spread;
        if r.brier_cnt > 0 {
            self.brier_sum += r.brier_sum / (r.brier_cnt as f32);
            self.brier_cnt += 1;
        }
        self.sanc_self_sum += r.sanc_self as f32;
        self.sanc_perim_sum += r.sanc_perim as f32;
        self.sanc_card_sum += r.sanc_card as f32;
        self.charm_peeks_sum += r.charm_peeks as f32;
        self.charm_swaps_sum += r.charm_swaps as f32;
        self.pick_goal_from_hand_sum += r.pick_goal_from_hand_actions as f32;
        self.chapter_pivots_sum += r.chapter_pivots as f32;
        self.side_hustle_triggers_sum += r.side_hustle_triggers as f32;
        self.greed_reinventions_sum += r.greed_reinventions as f32;
        self.void_swap_sum += r.void_swaps as f32;
        self.void_keep_sum += r.void_keeps as f32;
        self.vvl_tot += r.voluntary_voids_live as u64;
        self.ded_tot += r.dead_end_dodges as u64;
        self.mv_tot += r.total_move_turns as u64;
        self.end_loss_tot += r.endowment_loss_turns as u64;
        self.unclamp_tot += r.unclamped_punished_turns as u64;
        self.scoring_turn_tot += r.scoring_turns as u64;
        self.pturn_tot += r.total_player_turns as u64;
        self.cmd_dmg_tot += r.command_damage_pts as u64;
        self.self_gain_tot += r.self_move_gain_pts as u64;
        for i in 0..16 {
            self.pwr_totals[i] += r.power_usage[i] as u64;
            self.pwr_fizzle_totals[i] += r.power_fizzles[i] as u64;
            self.forced_pwr_fizzle_totals[i] += r.forced_power_fizzles[i] as u64;
            self.pwr_off_totals[i] += r.power_offered[i] as u64;
            self.pwr_cho_totals[i] += r.power_chosen[i] as u64;
            self.h_held_totals[i] += r.hand_turns_held[i] as u64;
            self.h_play_totals[i] += r.hand_cards_played[i] as u64;
            for j in 0..16 {
                self.pair_wins_totals[i][j] += r.power_pair_wins[i][j];
            }
        }
    }

    pub fn merge(&mut self, other: &Self) {
        assert_eq!(self.n, other.n);
        self.games += other.games;
        for i in 0..self.n {
            self.total_wins[i] += other.total_wins[i];
            self.total_phys_wins[i] += other.total_phys_wins[i];
            self.total_ranks[i] += other.total_ranks[i];
        }
        self.turns_vec.extend_from_slice(&other.turns_vec);
        self.turn_sum += other.turn_sum;
        self.sd_sum += other.sd_sum;
        self.draw_sum += other.draw_sum;
        self.sd_or_draw_sum += other.sd_or_draw_sum;
        self.spread_sum += other.spread_sum;
        self.ru_margin_sum += other.ru_margin_sum;
        self.de_sum += other.de_sum;
        self.void_sum += other.void_sum;
        self.sab_sum += other.sab_sum;
        self.lc_sum += other.lc_sum;
        self.late_lc_sum += other.late_lc_sum;
        self.close_2nd_sum += other.close_2nd_sum;
        self.mid_won_sum += other.mid_won_sum;
        self.mid_cnt += other.mid_cnt;
        self.ent_sum += other.ent_sum;
        self.kl_sum += other.kl_sum;
        self.overthrow_sum += other.overthrow_sum;
        self.q_spread_sum += other.q_spread_sum;
        self.brier_sum += other.brier_sum;
        self.brier_cnt += other.brier_cnt;
        self.sanc_self_sum += other.sanc_self_sum;
        self.sanc_perim_sum += other.sanc_perim_sum;
        self.sanc_card_sum += other.sanc_card_sum;
        self.charm_peeks_sum += other.charm_peeks_sum;
        self.charm_swaps_sum += other.charm_swaps_sum;
        self.pick_goal_from_hand_sum += other.pick_goal_from_hand_sum;
        self.chapter_pivots_sum += other.chapter_pivots_sum;
        self.side_hustle_triggers_sum += other.side_hustle_triggers_sum;
        self.greed_reinventions_sum += other.greed_reinventions_sum;
        self.void_swap_sum += other.void_swap_sum;
        self.void_keep_sum += other.void_keep_sum;
        self.vvl_tot += other.vvl_tot;
        self.ded_tot += other.ded_tot;
        self.mv_tot += other.mv_tot;
        self.end_loss_tot += other.end_loss_tot;
        self.unclamp_tot += other.unclamp_tot;
        self.scoring_turn_tot += other.scoring_turn_tot;
        self.pturn_tot += other.pturn_tot;
        self.cmd_dmg_tot += other.cmd_dmg_tot;
        self.self_gain_tot += other.self_gain_tot;
        for i in 0..16 {
            self.pwr_totals[i] += other.pwr_totals[i];
            self.pwr_fizzle_totals[i] += other.pwr_fizzle_totals[i];
            self.forced_pwr_fizzle_totals[i] += other.forced_pwr_fizzle_totals[i];
            self.pwr_off_totals[i] += other.pwr_off_totals[i];
            self.pwr_cho_totals[i] += other.pwr_cho_totals[i];
            self.h_held_totals[i] += other.h_held_totals[i];
            self.h_play_totals[i] += other.h_play_totals[i];
            for j in 0..16 {
                self.pair_wins_totals[i][j] += other.pair_wins_totals[i][j];
            }
        }
    }

    pub fn finalize(&self) -> ArenaMatchResult {
        let denom = self.games.max(1) as f32;
        let avg_turns = self.turn_sum / denom;
        let mut turns_sorted = self.turns_vec.clone();
        turns_sorted.sort_unstable();
        let p95_idx = (((turns_sorted.len() as f32) * 0.95).floor() as usize)
            .min(turns_sorted.len().saturating_sub(1));
        let p95_turns = turns_sorted.get(p95_idx).copied().unwrap_or(0) as f32;
        let var_denom = if self.games > 1 {
            (self.games - 1) as f32
        } else {
            1.0
        };
        let var_turns = turns_sorted
            .iter()
            .map(|&t| {
                let d = (t as f32) - avg_turns;
                d * d
            })
            .sum::<f32>()
            / var_denom;
        let turns_cv = if avg_turns > 1e-3 {
            var_turns.sqrt() / avg_turns
        } else {
            0.0
        };
        let mid_conv_lift = if self.mid_cnt > 0.0 {
            (self.mid_won_sum / self.mid_cnt) * (self.n as f32)
        } else {
            1.0
        };

        let sd_or_draw_sum = if self.sd_or_draw_sum + 0.5 >= self.sd_sum.max(self.draw_sum) {
            self.sd_or_draw_sum
        } else {
            (self.sd_sum + self.draw_sum).min(denom)
        };

        ArenaMatchResult {
            games: self.games,
            win_rates: self.total_wins.iter().map(|&w| w / denom).collect(),
            physical_seat_win_rates: self.total_phys_wins.iter().map(|&w| w / denom).collect(),
            avg_rank_scores: self.total_ranks.iter().map(|&r| r / denom).collect(),
            avg_turns,
            p95_turns,
            turns_cv,
            sd_rate: self.sd_sum / denom,
            draw_rate: self.draw_sum / denom,
            sd_or_draw_rate: sd_or_draw_sum / denom,
            avg_spread: self.spread_sum / denom,
            avg_runner_up_margin: self.ru_margin_sum / denom,
            avg_dead_ends: self.de_sum / denom,
            avg_voids: self.void_sum / denom,
            avg_sabotage: self.sab_sum / denom,
            avg_lead_changes: self.lc_sum / denom,
            avg_late_lead_changes: self.late_lc_sum / denom,
            second_half_close_tension: self.close_2nd_sum / denom,
            midpoint_leader_conversion_lift: mid_conv_lift,
            avg_policy_entropy: self.ent_sum / denom,
            avg_kl_policy_prior: self.kl_sum / denom,
            prior_top1_overthrown_rate: self.overthrow_sum / denom,
            avg_q_spread: self.q_spread_sum / denom,
            midgame_value_brier: if self.brier_cnt > 0 {
                self.brier_sum / (self.brier_cnt as f32)
            } else {
                0.0
            },
            avg_sanctuary_self: self.sanc_self_sum / denom,
            avg_sanctuary_perimeter: self.sanc_perim_sum / denom,
            avg_sanctuary_card: self.sanc_card_sum / denom,
            avg_charm_peeks: self.charm_peeks_sum / denom,
            avg_charm_swaps: self.charm_swaps_sum / denom,
            avg_pick_goal_from_hand: self.pick_goal_from_hand_sum / denom,
            avg_chapter_pivots: self.chapter_pivots_sum / denom,
            avg_side_hustle_triggers: self.side_hustle_triggers_sum / denom,
            avg_greed_reinventions: self.greed_reinventions_sum / denom,
            avg_void_swaps: self.void_swap_sum / denom,
            avg_void_keeps: self.void_keep_sum / denom,
            void_rate_when_goal_live: (self.vvl_tot as f32) / (self.mv_tot.max(1) as f32) * 100.0,
            dead_end_dodge_rate: (self.ded_tot as f32) / (self.mv_tot.max(1) as f32) * 100.0,
            endowment_loss_turn_rate: (self.end_loss_tot as f32) / (self.pturn_tot.max(1) as f32),
            unclamped_punished_turn_rate: (self.unclamp_tot as f32)
                / (self.pturn_tot.max(1) as f32),
            command_damage_ratio: (self.cmd_dmg_tot as f32) / (self.self_gain_tot.max(1) as f32),
            scoring_turn_rate: (self.scoring_turn_tot as f32) / (self.pturn_tot.max(1) as f32),
            power_usage_totals: self.pwr_totals,
            power_fizzle_totals: self.pwr_fizzle_totals,
            forced_power_fizzle_totals: self.forced_pwr_fizzle_totals,
            power_offered_totals: self.pwr_off_totals,
            power_chosen_totals: self.pwr_cho_totals,
            hand_turns_held_totals: self.h_held_totals,
            hand_cards_played_totals: self.h_play_totals,
            power_pair_wins: self.pair_wins_totals,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_rank_only_omits_zero_power_histograms_and_deserializes_legacy_json() {
        let mut acc = ArenaMatchAccumulator::new(2);
        let stats = SingleGameStats {
            wins: vec![1.0, 0.0],
            phys_wins: vec![1.0, 0.0],
            rank_scores: vec![1.0, 0.0],
            norm_scores: vec![1.0, 0.5],
            turns: 18,
            sd: false,
            is_draw: false,
            spread: 5.0,
            runner_up_margin: 0.25,
            dead_ends: 1,
            voids: 0,
            sabotage: 2,
            lead_changes: 1,
            late_lead_changes: 0,
            close_tension_2nd: 0.5,
            mid_leader_won: 1.0,
            has_mid: true,
            avg_ent: 0.5,
            avg_kl: 0.1,
            overthrow_rate: 0.2,
            avg_q_spread: 0.1,
            brier_sum: 0.2,
            brier_cnt: 1,
            sanc_self: 0,
            sanc_perim: 0,
            sanc_card: 0,
            charm_peeks: 0,
            charm_swaps: 0,
            pick_goal_from_hand_actions: 0,
            chapter_pivots: 0,
            side_hustle_triggers: 0,
            greed_reinventions: 0,
            void_swaps: 0,
            void_keeps: 0,
            voluntary_voids_live: 0,
            dead_end_dodges: 0,
            total_move_turns: 10,
            endowment_loss_turns: 0,
            unclamped_punished_turns: 0,
            scoring_turns: 4,
            total_player_turns: 18,
            command_damage_pts: 0,
            self_move_gain_pts: 10,
            power_usage: [3; 16],
            power_fizzles: [1; 16],
            forced_power_fizzles: [0; 16],
            power_offered: [4; 16],
            power_chosen: [3; 16],
            hand_turns_held: [2; 16],
            hand_cards_played: [1; 16],
            power_pair_wins: [[1; 16]; 16],
        };
        acc.push_rank_only(&stats);
        let serialized = serde_json::to_string(&acc).expect("serialize");
        assert!(!serialized.contains("pair_wins_totals"));
        assert!(!serialized.contains("pwr_totals"));

        let decoded: ArenaMatchAccumulator =
            serde_json::from_str(&serialized).expect("deserialize");
        assert_eq!(decoded.games, 1);
        assert_eq!(decoded.total_wins, vec![1.0, 0.0]);
        assert_eq!(decoded.total_ranks, vec![1.0, 0.0]);
        assert_eq!(decoded.pair_wins_totals, [[0; 16]; 16]);
    }
}
