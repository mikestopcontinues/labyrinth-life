use crate::rules_lab::RulesLabAxes;
use lablife_rules::types::{
    ChaptersMode, CharmMode, FreshHexMode, GoalSwapMode, RulesetSpec, SideHustleMode, StealthMode,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Active `v13` mechanic overrides applied cleanly on top of `RulesLabAxes` in paired-CRN ablations.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WaveAOverrides {
    #[serde(default)]
    pub greed_reinvention: bool,
    #[serde(default)]
    pub chapters: ChaptersMode,
    #[serde(default)]
    pub side_hustle: SideHustleMode,
    #[serde(default)]
    pub fresh_hex: FreshHexMode,
    #[serde(default)]
    pub goal_swap: GoalSwapMode,
    #[serde(default)]
    pub stealth: StealthMode,
    #[serde(default)]
    pub charm: CharmMode,
}

impl WaveAOverrides {
    pub fn apply_to(&self, ruleset: &mut RulesetSpec) {
        ruleset.greed_reinvention = self.greed_reinvention;
        ruleset.chapters = self.chapters;
        ruleset.side_hustle = self.side_hustle;
        ruleset.fresh_hex = self.fresh_hex;
        ruleset.goal_swap = self.goal_swap;
        ruleset.stealth = self.stealth;
        ruleset.charm = self.charm;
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
