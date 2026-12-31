use super::RulesLabAxes;
use super::axes::{RulesLabSpec, count_rules_weight, make_spec};
use anyhow::Result;
use std::collections::HashSet;

pub(super) fn build_mechanics_specs(specs: &mut Vec<RulesLabSpec>) -> Result<()> {
    let mut seen = HashSet::new();
    let mut push_unique = |mut ax: RulesLabAxes| -> Result<()> {
        ax.rules_weight = count_rules_weight(&ax);
        let sp = make_spec(ax)?;
        if seen.insert(sp.id.clone()) {
            specs.push(sp);
        }
        Ok(())
    };

    let base = RulesLabAxes::canonical_baseline();

    // 1. All 5 SanctuaryScopes x KnowHow/Luck/Philosophy slots
    for scope in [
        "self-or-perim",
        "self-and-perim",
        "card-only",
        "self-or-card",
        "self-and-card",
    ] {
        for slot in ["know-how", "luck", "philosophy"] {
            let mut ax = base.clone();
            ax.sanctuary_slot = slot.into();
            ax.sanctuary_mode = scope.into();
            if slot == "luck" {
                ax.luck = "sanctuary".into();
            }
            if slot == "philosophy" {
                ax.philosophy_mode = "sanctuary".into();
            }
            push_unique(ax)?;
        }
    }

    // 2. All 4 PhilosophyModes (with non-philosophy sanctuary)
    for ph in [
        "discard-blind-top",
        "discard-draw2-pick1",
        "discard-draw1-hand",
        "keep-goal-hand",
    ] {
        let mut ax = base.clone();
        ax.philosophy_mode = ph.into();
        push_unique(ax)?;
    }

    // 3. All 3 GoalSwapModes
    for gs in ["blind-top", "draw2-pick1", "draw1-pick-hand"] {
        let mut ax = base.clone();
        ax.goal_swap = gs.into();
        push_unique(ax)?;
    }

    // 4. All 4 StealthModes x all 3 CharmModes
    for st in [
        "white-only",
        "white-or-same-card",
        "same-card-only",
        "local-teleport",
    ] {
        for ch in ["flip-only", "peek-and-swap", "flip-and-peek"] {
            let mut ax = base.clone();
            ax.stealth_mode = st.into();
            ax.charm_mode = ch.into();
            push_unique(ax)?;
        }
    }

    // 5. All 4 ChaptersModes x all 4 SideHustleModes (on Open + Playmat18)
    for bd in ["open", "pm18"] {
        for chp in ["off", "midlife-50", "late-twist-66", "three-act-33-66"] {
            let mut ax = base.clone();
            ax.board = bd.into();
            ax.chapters_mode = chp.into();
            push_unique(ax)?;
        }
        for sh in ["off", "luck-only", "know-how-only", "greed-only"] {
            let mut ax = base.clone();
            ax.board = bd.into();
            ax.side_hustle_mode = sh.into();
            push_unique(ax)?;
        }
    }
    Ok(())
}
