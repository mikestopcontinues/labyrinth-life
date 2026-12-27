use super::keys::{
    effective_deck_exhaustion, effective_fresh_hex, effective_goal_swap, effective_know_how,
    effective_move_steps, effective_power_use,
};
use super::space_core::CartesianSpace;
use super::types::{BoardId, GridConfig};
use lablife_core::Mulberry32;
use std::collections::HashSet;

impl CartesianSpace {

    #[must_use]
    pub fn one_edit_neighbors(&self, cfg: &GridConfig) -> Vec<GridConfig> {
        let ax = &cfg.axes;
        let eff_gs = effective_goal_swap(&ax.void_rule, &ax.goal_swap);
        let Some(&hv_idx) =
            self.hv_map
                .get(&(ax.hazards.clone(), ax.void_rule.clone(), eff_gs.to_owned()))
        else {
            return Vec::new();
        };
        let sk_key = format!(
            "{}|{}|{}",
            ax.sanctuary_slot,
            ax.sanctuary_mode,
            effective_know_how(&ax.sanctuary_slot, &ax.know_how_override)
        );
        let Some(&sk_idx) = self.sk_by_key.get(&sk_key) else {
            return Vec::new();
        };
        let hv_cur = &self.hazard_void_pairs[hv_idx];
        let sk_cur = &self.sk_combos[sk_idx];
        let eff_deck = effective_deck_exhaustion(&ax.deck_exhaustion);
        let eff_ms = effective_move_steps(&ax.move_steps);
        let eff_pu = effective_power_use(&ax.power_use);
        let eff_fh = effective_fresh_hex(&ax.fresh_hex);

        let mut seen = HashSet::new();
        seen.insert(cfg.key.clone());
        let mut out = Vec::new();
        let mut push = |c: GridConfig| {
            if seen.insert(c.key.clone()) {
                out.push(c);
            }
        };

        for &bd in &self.boards {
            if bd != cfg.board {
                push(self.make_config(
                    bd,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for to in &self.turns {
            if to != &ax.turn_order {
                push(self.make_config(
                    cfg.board,
                    to,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for hv in &self.hazard_void_pairs {
            let diffs = u8::from(hv.hazards != ax.hazards)
                + u8::from(hv.void_rule != ax.void_rule)
                + u8::from(hv.goal_swap != eff_gs);
            if diffs == 1 || (hv.hazards == ax.hazards && hv.void_rule != ax.void_rule) {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for hm in &self.hmoves {
            if hm != &ax.hazard_move {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    hm,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for lk in &self.lucks {
            if lk != &ax.luck {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    lk,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for sk in &self.sk_combos {
            if sk.sk_key != sk_cur.sk_key {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for cmd in &self.cmds {
            if cmd != &ax.command {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    cmd,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for dk in &self.decks {
            if dk != eff_deck {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    dk,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for ms in &self.move_steps {
            if ms != eff_ms {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for pu in &self.power_uses {
            if pu != eff_pu {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    pu,
                    eff_fh,
                ));
            }
        }
        for fh in &self.fresh_hexes {
            if fh != eff_fh {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    fh,
                ));
            }
        }
        out
    }

    pub fn sample_unmeasured(
        &self,
        board: BoardId,
        exclude_keys: &HashSet<String>,
        rng: &mut Mulberry32,
    ) -> Option<GridConfig> {
        let n = self.per_board_total;
        if n == 0 {
            return None;
        }
        for _ in 0..32 {
            let idx = (rng.next_f64() * (n as f64)) as usize % n;
            let cfg = self.decode_index(board, idx);
            if !exclude_keys.contains(&cfg.key) {
                return Some(cfg);
            }
        }
        let start = (rng.next_f64() * (n as f64)) as usize % n;
        let max_scan = n.min(4096);
        for step in 0..max_scan {
            let idx = (start + step * self.coprime_stride) % n;
            let cfg = self.decode_index(board, idx);
            if !exclude_keys.contains(&cfg.key) {
                return Some(cfg);
            }
        }
        None
    }
}
