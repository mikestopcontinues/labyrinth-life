use crate::eval::ArenaMatchAccumulator;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[allow(clippy::ref_option)]
fn is_empty_opt_acc(opt: &Option<ArenaMatchAccumulator>) -> bool {
    opt.as_ref().is_none_or(|a| a.games == 0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawCellAccumulator {
    pub id: String,
    pub players: usize,
    pub target: i16,
    pub sym: ArenaMatchAccumulator,
    #[serde(default, skip_serializing_if = "is_empty_opt_acc")]
    pub ec: Option<ArenaMatchAccumulator>,
    #[serde(default, skip_serializing_if = "is_empty_opt_acc")]
    pub cp: Option<ArenaMatchAccumulator>,
    #[serde(default, skip_serializing_if = "is_empty_opt_acc")]
    pub mix: Option<ArenaMatchAccumulator>,
}

impl RawCellAccumulator {
    pub(crate) fn new(id: String, players: usize, target: i16) -> Self {
        Self {
            id,
            players,
            target,
            sym: ArenaMatchAccumulator::new(players),
            ec: None,
            cp: None,
            mix: None,
        }
    }

    pub(crate) fn ec_mut(&mut self) -> &mut ArenaMatchAccumulator {
        self.ec.get_or_insert_with(|| ArenaMatchAccumulator::new(2))
    }

    pub(crate) fn cp_mut(&mut self) -> &mut ArenaMatchAccumulator {
        self.cp.get_or_insert_with(|| ArenaMatchAccumulator::new(2))
    }

    pub(crate) fn mix_mut(&mut self) -> &mut ArenaMatchAccumulator {
        let p = self.players;
        self.mix
            .get_or_insert_with(|| ArenaMatchAccumulator::new(p))
    }

    pub(crate) fn prune_empty_accumulators(&mut self) {
        if is_empty_opt_acc(&self.ec) {
            self.ec = None;
        } else if let Some(ec) = self.ec.as_mut() {
            ec.clear_unused_power_stats();
        }
        if is_empty_opt_acc(&self.cp) {
            self.cp = None;
        } else if let Some(cp) = self.cp.as_mut() {
            cp.clear_unused_power_stats();
        }
        if is_empty_opt_acc(&self.mix) {
            self.mix = None;
        } else if let Some(mix) = self.mix.as_mut() {
            mix.clear_unused_power_stats();
        }
    }

    pub(crate) fn completed_games(&self) -> usize {
        if self.players == 2 {
            self.sym
                .games
                .min(self.ec.as_ref().map_or(0, |a| a.games))
                .min(self.cp.as_ref().map_or(0, |a| a.games))
        } else {
            self.sym.games.min(self.mix.as_ref().map_or(0, |a| a.games))
        }
    }

    pub(crate) fn sym_games(&self) -> usize {
        self.sym.games
    }

    pub(crate) fn ec_games(&self) -> usize {
        if self.players == 2 {
            self.ec.as_ref().map_or(0, |a| a.games)
        } else {
            self.mix.as_ref().map_or(0, |a| a.games)
        }
    }

    pub(crate) fn cp_games(&self) -> usize {
        if self.players == 2 {
            self.cp.as_ref().map_or(0, |a| a.games)
        } else {
            self.mix.as_ref().map_or(0, |a| a.games)
        }
    }

    pub(crate) fn effective_games(&self) -> usize {
        self.sym_games().max(self.ec_games()).max(self.cp_games())
    }
}

pub(crate) fn asha_cell_key(id: &str, players: usize, target: i16) -> String {
    format!("{id}::{players}::{target}")
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct AshaCheckpointSidecar {
    pub(super) accumulators: BTreeMap<String, RawCellAccumulator>,
    /// Persisted survivor config IDs after each completed rung index `ri`, ensuring
    /// idempotent crash-resume without re-running `select_asha_survivors` on mixed sample sizes!
    pub(super) rung_survivors: Vec<Vec<String>>,
}
