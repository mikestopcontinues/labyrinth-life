use crate::rules_lab::RulesLabAxes;
use lablife_rules::types::{
    ChaptersMode, CreativityMode, FaithMode, MarketMode, RulesetConfig, SideHustleMode,
    TwoPlayerMode,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Wave-A & Wave-B mechanic overrides applied cleanly on top of `RulesLabAxes` in paired-CRN ablations.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WaveAOverrides {
    #[serde(default)]
    pub greed_reinvention: bool,
    #[serde(default)]
    pub chapters_mode: ChaptersMode,
    #[serde(default)]
    pub side_hustle_mode: SideHustleMode,
    #[serde(default)]
    pub last_lap_finale: bool,
    #[serde(default)]
    pub mid_stride_play: bool,
    #[serde(default)]
    pub market_mode: MarketMode,
    #[serde(default)]
    pub creativity_mode: CreativityMode,
    #[serde(default)]
    pub faith_mode: FaithMode,
    #[serde(default)]
    pub two_player_mode: TwoPlayerMode,
}

impl WaveAOverrides {
    pub fn apply_to(&self, ruleset: &mut RulesetConfig) {
        ruleset.greed_reinvention = self.greed_reinvention;
        ruleset.chapters_mode = self.chapters_mode;
        ruleset.side_hustle_mode = self.side_hustle_mode;
        ruleset.last_lap_finale = self.last_lap_finale;
        ruleset.mid_stride_play = self.mid_stride_play;
        ruleset.market_mode = self.market_mode;
        ruleset.creativity_mode = self.creativity_mode;
        ruleset.faith_mode = self.faith_mode;
        ruleset.two_player_mode = self.two_player_mode;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SpecInput {
    Custom {
        axes: RulesLabAxes,
        #[serde(default)]
        targets_override: Option<BTreeMap<String, i16>>,
        #[serde(default)]
        wave_a: Option<WaveAOverrides>,
        #[serde(default)]
        id_suffix: Option<String>,
        #[serde(default)]
        label_suffix: Option<String>,
    },
    Axes(RulesLabAxes),
}
