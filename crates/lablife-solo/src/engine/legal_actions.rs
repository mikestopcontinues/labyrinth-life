use super::get_actor_explorer;
use super::placement::collect_play_card_actions;
use super::power_targets::collect_power_targets;
use crate::board::{deterministic_cursed_branch, solo_step_explorer};
use crate::config::CharmCommandTreatment;
use crate::modes::{
    active_goal_power_mask, has_swappable_goal, lead_actor, push_charm_actions,
    push_command_actions, push_philosophy_actions,
};
use crate::types::{MoveKind, SoloAction, SoloPhase, SoloState};
use lablife_rules::graph::{get_stealth_shortcuts, StepOutcome};
use lablife_rules::types::Power;

/// Returns all exact uncapped legal actions (used by `proptest` and `RandomAgent`).
pub fn get_all_legal_actions(state: &SoloState) -> Vec<SoloAction> {
    collect_legal_actions(state, usize::MAX)
}

/// Returns up to `max_actions` legal actions using per-card quotas and objective proximity
/// anchors so `MAX_CANDIDATE_ACTIONS = 64` never starves distant Gates/Destinations (fixes M4!).
pub fn get_legal_actions(state: &SoloState, max_actions: usize) -> Vec<SoloAction> {
    collect_legal_actions(state, max_actions.max(1))
}

fn collect_legal_actions(state: &SoloState, cap: usize) -> Vec<SoloAction> {
    let mut out = Vec::with_capacity(cap.min(64));
    match &state.phase {
        SoloPhase::GameOver { .. } => return out,
        SoloPhase::ChooseLead => {
            out.push(SoloAction::ChooseLead { primary: true });
            out.push(SoloAction::ChooseLead { primary: false });
        }
        SoloPhase::ChooseTurnOrder => {
            out.push(SoloAction::ChooseTurnOrder { play_first: true });
            out.push(SoloAction::ChooseTurnOrder { play_first: false });
        }
        SoloPhase::PlayCard { .. } => {
            collect_play_card_actions(state, cap, &mut out);
            if out.is_empty() {
                // Sealed-maze fallback (fixes M5: never return 0 legal actions!).
                out.push(SoloAction::PassSealedPlacement);
            }
        }
        SoloPhase::ChoosePower { played_card_id, .. } => {
            let powers = state.card(*played_card_id).powers;
            for p in powers {
                if is_power_live(state, p) {
                    out.push(SoloAction::ChoosePower { power: p });
                }
            }
            // Always allow DeclinePower (fixes M2: persisted chain mask across Greed!).
            out.push(SoloAction::DeclinePower);
        }
        SoloPhase::ResolvePower {
            power,
            source_card_id,
            ..
        } => {
            collect_power_targets(state, *power, *source_card_id, cap, &mut out);
            if out.is_empty() {
                out.push(SoloAction::PowerFizzle);
            }
        }
        SoloPhase::Move { actor, kind, .. } => {
            let exp = get_actor_explorer(state, *actor);
            match solo_step_explorer(state, exp) {
                StepOutcome::Choice { options } => {
                    if matches!(kind, MoveKind::CursedMarch) {
                        out.push(SoloAction::StepMove {
                            branch: Some(deterministic_cursed_branch(options)),
                        });
                    } else {
                        out.push(SoloAction::StepMove {
                            branch: Some(options[0].branch),
                        });
                        out.push(SoloAction::StepMove {
                            branch: Some(options[1].branch),
                        });
                    }
                }
                StepOutcome::Move { .. } | StepOutcome::DeadEnd | StepOutcome::Void => {
                    out.push(SoloAction::StepMove { branch: None });
                }
            }
        }
        SoloPhase::ChooseSwapGoal { actor, .. } => {
            out.push(SoloAction::ChooseSwapGoal {
                swap: false,
                card_id: None,
            });
            if has_swappable_goal(state, *actor) {
                if !state.crossroads_cards.is_empty() {
                    for &cid in &state.crossroads_cards {
                        out.push(SoloAction::ChooseSwapGoal {
                            swap: true,
                            card_id: Some(cid),
                        });
                    }
                } else if !state.draw_pile.is_empty() {
                    out.push(SoloAction::ChooseSwapGoal {
                        swap: true,
                        card_id: None,
                    });
                }
            }
        }
        SoloPhase::ChooseLuckDiscard { .. } => {
            for &cid in &state.hand {
                out.push(SoloAction::DiscardLuckCard { card_id: cid });
            }
            if out.is_empty() {
                out.push(SoloAction::DeclinePower);
            }
        }
    }
    if out.len() > cap {
        out.truncate(cap);
    }
    out
}

pub fn is_power_live(state: &SoloState, p: Power) -> bool {
    is_power_live_inner(state, p, 0)
}

fn is_power_live_inner(state: &SoloState, p: Power, visited_meta: u16) -> bool {
    // Prevent indirect Faith <-> Wit <-> Lust cycles while respecting turn chain mask.
    if (state.turn_chain_powers_mask & p.bit()) != 0 || (visited_meta & p.bit()) != 0 {
        return false;
    }
    if matches!(
        state.config.common.charm_command,
        CharmCommandTreatment::StripDeck91 | CharmCommandTreatment::DeadCharmCommand
    ) && matches!(p, Power::Charm | Power::Command)
    {
        return false;
    }
    if state.is_sanctuary_power(p) {
        return !state.is_sanctuary_on_cooldown();
    }
    let next_visited = visited_meta | p.bit();
    match p {
        Power::Luck => !state.draw_pile.is_empty(),
        Power::Greed => {
            let max_g = state.config.common.greed_chain_limit.unwrap_or(u8::MAX);
            if let SoloPhase::ChoosePower { greed_depth, .. }
            | SoloPhase::ResolvePower { greed_depth, .. } = state.phase
            {
                greed_depth < max_g && !state.draw_pile.is_empty()
            } else {
                !state.draw_pile.is_empty()
            }
        }
        Power::Philosophy => {
            if state.hand.is_empty() {
                return false;
            }
            let mut tmp = Vec::with_capacity(4);
            push_philosophy_actions(state, &mut tmp);
            !tmp.is_empty()
        }
        Power::Faith => {
            let gm = active_goal_power_mask(state);
            Power::ALL.iter().any(|&gp| {
                (gm & gp.bit()) != 0
                    && gp != Power::Faith
                    && is_power_live_inner(state, gp, next_visited)
            })
        }
        Power::Charm => {
            let mut tmp = Vec::with_capacity(4);
            push_charm_actions(state, &mut tmp);
            !tmp.is_empty()
        }
        Power::Command => {
            let mut tmp = Vec::with_capacity(4);
            push_command_actions(state, &mut tmp);
            !tmp.is_empty()
        }
        Power::Wit => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            let Some(placed) = state.board.get(&lead_exp.pos.coord) else {
                return false;
            };
            state
                .card(placed.card_id)
                .powers
                .iter()
                .any(|&wp| wp != Power::Wit && is_power_live_inner(state, wp, next_visited))
        }
        Power::Lust => state.hand.iter().any(|&hc| {
            state
                .card(hc)
                .powers
                .iter()
                .any(|&lp| lp != Power::Lust && is_power_live_inner(state, lp, next_visited))
        }),
        Power::Stealth => {
            let lead_exp = get_actor_explorer(state, lead_actor(state));
            !get_stealth_shortcuts(&state.board, &state.cards, lead_exp.pos, true).is_empty()
        }
        Power::Logic | Power::Brawn | Power::Deviance | Power::Creativity | Power::KnowHow => {
            let mut tmp = Vec::with_capacity(1);
            collect_power_targets(state, p, 0, 1, &mut tmp);
            !tmp.is_empty()
        }
        Power::Gusto | Power::Curiosity => true,
    }
}
