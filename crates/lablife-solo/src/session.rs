use crate::config::{RulesetToSoloAdapter, SoloArchetypeConfig, SoloConfig};
use crate::engine::{create_solo_game, get_legal_actions};
use crate::error::SoloError;
use crate::modes::lead_actor;
use crate::types::{ArchetypeState, SoloAction, SoloActor, SoloOutcome, SoloPhase, SoloState};
use lablife_core::replay::MAX_REPLAY_TARGET_POINTS;
use lablife_core::{GameReplay, RULESET_SCHEMA_VERSION, RulesetSpec, Seed};
use lablife_rules::types::{CardDef, Power};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Canonical human-readable 1P solo event synthesized deterministically by `SoloSession`.
/// Mirrors `lablife_rules::session::GameEvent` for unified Playtest/UniFFI session adapters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloEvent {
    pub seq: u32,
    pub turn: u32,
    pub actor: SoloActor,
    pub kind: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power: Option<Power>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fizzled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points_delta: Option<i16>,
}

/// Incremental outcome of applying a single `SoloAction` to a `SoloSession`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloTurnDelta {
    pub events: Vec<SoloEvent>,
    pub is_game_over: bool,
}

/// Pure Sans-I/O 1P solo game session owning live `SoloState`, deterministic event synthesis,
/// and complete `SoloAction` history for `GameReplay<SoloAction>` round-tripping.
#[derive(Debug, Clone)]
pub struct SoloSession {
    seed: Seed,
    config: SoloConfig,
    state: SoloState,
    action_log: Vec<SoloAction>,
    events: Vec<SoloEvent>,
    next_seq: u32,
}

impl SoloSession {
    pub fn new(
        seed: impl AsRef<str>,
        config: SoloConfig,
        cards: Arc<[CardDef]>,
    ) -> Result<Self, SoloError> {
        let seed = Seed::new(seed.as_ref()).map_err(SoloError::InvalidSeed)?;
        let state = create_solo_game(seed.as_str(), config.clone(), cards)?;
        Ok(Self {
            seed,
            config,
            state,
            action_log: Vec::new(),
            events: Vec::new(),
            next_seq: 1,
        })
    }

    /// Reconstructs a `SoloSession` deterministically by replaying every `SoloAction` in `replay`
    /// under `config`.
    ///
    /// Note: `lablife_core::GameReplay::validate()` currently enforces `player_count` in `2..=6`
    /// for multiplayer wire replays, so this method validates `ruleset_schema_version`,
    /// `player_count == 1`, and `target_points` directly.
    pub fn replay_from(
        replay: &GameReplay<SoloAction>,
        config: SoloConfig,
        cards: Arc<[CardDef]>,
    ) -> Result<Self, SoloError> {
        if replay.ruleset_schema_version != RULESET_SCHEMA_VERSION {
            return Err(SoloError::InvalidReplay(format!(
                "ruleset schema version {} does not match {RULESET_SCHEMA_VERSION}",
                replay.ruleset_schema_version
            )));
        }
        if replay.player_count != 1 {
            return Err(SoloError::InvalidReplay(format!(
                "expected player_count == 1 for solo replay, got {}",
                replay.player_count
            )));
        }
        if !(1..=MAX_REPLAY_TARGET_POINTS).contains(&replay.target_points) {
            return Err(SoloError::InvalidReplay(format!(
                "solo replay target_points {} out of valid range 1..={MAX_REPLAY_TARGET_POINTS}",
                replay.target_points
            )));
        }
        let expected_target = solo_target_points(&config);
        if replay.target_points != expected_target {
            return Err(SoloError::InvalidReplay(format!(
                "solo replay target_points {} does not match config target {expected_target}",
                replay.target_points
            )));
        }

        let mut session = Self::new(replay.seed.clone(), config, cards)?;
        for &action in &replay.actions {
            session.apply(action)?;
        }
        Ok(session)
    }

    #[inline]
    #[must_use]
    pub fn seed(&self) -> &Seed {
        &self.seed
    }

    #[inline]
    #[must_use]
    pub fn config(&self) -> &SoloConfig {
        &self.config
    }

    #[inline]
    #[must_use]
    pub fn state(&self) -> &SoloState {
        &self.state
    }

    #[inline]
    #[must_use]
    pub fn events(&self) -> &[SoloEvent] {
        &self.events
    }

    #[inline]
    #[must_use]
    pub fn action_log(&self) -> &[SoloAction] {
        &self.action_log
    }

    #[inline]
    #[must_use]
    pub fn legal_actions(&self, limit: usize) -> Vec<SoloAction> {
        get_legal_actions(&self.state, limit)
    }

    #[inline]
    #[must_use]
    pub fn is_game_over(&self) -> bool {
        matches!(self.state.phase, SoloPhase::GameOver { .. })
    }

    #[inline]
    #[must_use]
    pub fn outcome(&self) -> Option<SoloOutcome> {
        match self.state.phase {
            SoloPhase::GameOver { outcome } => Some(outcome),
            SoloPhase::ChooseLead
            | SoloPhase::ChooseTurnOrder
            | SoloPhase::PlayCard { .. }
            | SoloPhase::ChoosePower { .. }
            | SoloPhase::ResolvePower { .. }
            | SoloPhase::Move { .. }
            | SoloPhase::ChooseSwapGoal { .. }
            | SoloPhase::ChooseLuckDiscard { .. } => None,
        }
    }

    /// Exports a compact `GameReplay<SoloAction>` (`player_count: 1`) reproducing this session
    /// deterministically when paired with `self.config()`.
    pub fn to_replay(&self) -> Result<GameReplay<SoloAction>, SoloError> {
        let mp_hint = RulesetToSoloAdapter::to_mp_ruleset_hint(&self.config);
        let spec = RulesetSpec::try_from_config(&mp_hint)
            .map_err(|e| SoloError::InvalidReplay(e.to_string()))?;
        Ok(GameReplay::new(
            self.seed.clone(),
            1,
            solo_target_points(&self.config),
            spec,
            self.action_log.clone(),
        ))
    }

    /// Applies `action` atomically, appends synthesized `SoloEvent`s, and records the action log.
    pub fn apply(&mut self, action: SoloAction) -> Result<SoloTurnDelta, SoloError> {
        let next_state = crate::engine::apply_action(&self.state, action)?;
        let delta_events =
            synthesize_solo_events(&self.state, &next_state, action, &mut self.next_seq);
        self.events.extend(delta_events.iter().cloned());
        self.action_log.push(action);
        self.state = next_state;
        Ok(SoloTurnDelta {
            events: delta_events,
            is_game_over: self.is_game_over(),
        })
    }
}

/// Canonical scalar target points for a `SoloConfig` (stored in `GameReplay::target_points`).
#[must_use]
pub fn solo_target_points(config: &SoloConfig) -> i16 {
    let raw = match config.archetype {
        SoloArchetypeConfig::TheOtherYou {
            goal_entries_to_bank,
            goal_quota_each,
            ..
        } => i16::from(goal_entries_to_bank).saturating_mul(i16::from(goal_quota_each)),
        SoloArchetypeConfig::ShadowHunt { target_points, .. }
        | SoloArchetypeConfig::PatronTour { target_points, .. } => target_points,
        SoloArchetypeConfig::UsurpersWake {
            net_target,
            win_race_target,
            ..
        } => win_race_target.map_or(net_target, i16::from),
    };
    raw.clamp(1, MAX_REPLAY_TARGET_POINTS)
}

/// Pure event synthesizer comparing `(prev, next, action)` deterministically.
pub fn synthesize_solo_events(
    prev: &SoloState,
    next: &SoloState,
    action: SoloAction,
    next_seq: &mut u32,
) -> Vec<SoloEvent> {
    let mut out = Vec::new();
    let mut push = |actor: SoloActor,
                    kind: &str,
                    summary: String,
                    power: Option<Power>,
                    fizzled: Option<bool>,
                    points_delta: Option<i16>| {
        out.push(SoloEvent {
            seq: *next_seq,
            turn: prev.turn,
            actor,
            kind: kind.to_string(),
            summary,
            power,
            fizzled,
            points_delta,
        });
        *next_seq += 1;
    };

    let actor = match prev.phase {
        SoloPhase::Move { actor, .. } | SoloPhase::ChooseSwapGoal { actor, .. } => actor,
        SoloPhase::ChooseLead
        | SoloPhase::ChooseTurnOrder
        | SoloPhase::PlayCard { .. }
        | SoloPhase::ChoosePower { .. }
        | SoloPhase::ResolvePower { .. }
        | SoloPhase::ChooseLuckDiscard { .. }
        | SoloPhase::GameOver { .. } => lead_actor(prev),
    };

    match action {
        SoloAction::ChooseLead { primary } => {
            let label = if primary { "Primary" } else { "Partner" };
            push(
                actor,
                "choose-lead",
                format!("Selected {label} Twin to lead."),
                None,
                None,
                None,
            );
        }
        SoloAction::ChooseTurnOrder { play_first } => {
            let order = if play_first {
                "PlayThenMove"
            } else {
                "MoveThenPlay"
            };
            push(
                actor,
                "turn-order",
                format!("Chose {order} this turn."),
                None,
                None,
                None,
            );
        }
        SoloAction::PlayCard { card_id, coord, .. } => {
            push(
                actor,
                "play-card",
                format!("Placed card #{card_id} at ({}, {}).", coord.q, coord.r),
                None,
                None,
                None,
            );
        }
        SoloAction::PassSealedPlacement => {
            push(
                actor,
                "pass-sealed",
                "No legal placement remained — maze sealed.".into(),
                None,
                None,
                None,
            );
        }
        SoloAction::ChoosePower { .. } => {}
        SoloAction::DeclinePower => {
            if matches!(prev.phase, SoloPhase::ChoosePower { .. }) {
                push(actor, "power", "Declined power.".into(), None, None, None);
            }
        }
        SoloAction::PowerFizzle => {
            if let SoloPhase::ResolvePower { power, .. } = prev.phase {
                push(
                    actor,
                    "power",
                    format!("{power:?} fizzled."),
                    Some(power),
                    Some(true),
                    None,
                );
            }
        }
        SoloAction::StepMove { .. } => {
            let score_delta = next.turn_score_gained - prev.turn_score_gained;
            if next.telemetry.dead_ends > prev.telemetry.dead_ends {
                push(
                    actor,
                    "dead-end",
                    format!("{actor:?} hit a dead-end and reoriented."),
                    None,
                    None,
                    (score_delta != 0).then_some(score_delta),
                );
            } else if next.telemetry.voids > prev.telemetry.voids {
                push(
                    actor,
                    "void",
                    format!("{actor:?} entered the void and reoriented."),
                    None,
                    None,
                    (score_delta != 0).then_some(score_delta),
                );
            } else {
                let pc = crate::engine::get_actor_explorer(prev, actor).pos.coord;
                let nc = crate::engine::get_actor_explorer(next, actor).pos.coord;
                if pc != nc {
                    let kind = if next.telemetry.scoring_entries > prev.telemetry.scoring_entries {
                        "score-hex"
                    } else {
                        "enter-card"
                    };
                    let summary = if score_delta != 0 {
                        let sign = if score_delta > 0 { "+" } else { "" };
                        format!(
                            "{actor:?} entered ({},{}) ({sign}{score_delta}).",
                            nc.q, nc.r
                        )
                    } else {
                        format!("{actor:?} entered ({},{}).", nc.q, nc.r)
                    };
                    push(
                        actor,
                        kind,
                        summary,
                        None,
                        None,
                        (score_delta != 0).then_some(score_delta),
                    );
                }
            }
        }
        SoloAction::ChooseSwapGoal { swap, card_id } => {
            let summary = if swap {
                format!("{actor:?} swapped Goal for {card_id:?}.")
            } else {
                format!("{actor:?} kept current Goal.")
            };
            push(actor, "swap-goal", summary, None, None, None);
        }
        SoloAction::DiscardLuckCard { card_id } => {
            push(
                actor,
                "luck-discard",
                format!("Discarded card #{card_id} for Luck."),
                Some(Power::Luck),
                None,
                None,
            );
        }
        SoloAction::PowerCuriosity { .. }
        | SoloAction::PowerCharmPawn { .. }
        | SoloAction::PowerCharmHunterDir { .. }
        | SoloAction::PowerCharmRivalBounce
        | SoloAction::PowerGusto
        | SoloAction::PowerCommandPawn { .. }
        | SoloAction::PowerCommandSprint
        | SoloAction::PowerCommandRivalPlace { .. }
        | SoloAction::PowerStealth { .. }
        | SoloAction::PowerLogic { .. }
        | SoloAction::PowerBrawn { .. }
        | SoloAction::PowerDeviance { .. }
        | SoloAction::PowerCreativity { .. }
        | SoloAction::PowerKnowHow { .. }
        | SoloAction::PowerSanctuary
        | SoloAction::PowerLuck
        | SoloAction::PowerPhilosophy { .. }
        | SoloAction::PowerFaith { .. }
        | SoloAction::PowerWit { .. }
        | SoloAction::PowerGreed
        | SoloAction::PowerLust { .. } => {
            if let SoloPhase::ResolvePower { power, .. } = prev.phase {
                let score_delta = next.turn_score_gained - prev.turn_score_gained;
                push(
                    actor,
                    "power",
                    format!("Used {power:?}."),
                    Some(power),
                    None,
                    (score_delta != 0).then_some(score_delta),
                );
            }
        }
    }

    if next.telemetry.hunter_strikes > prev.telemetry.hunter_strikes {
        push(
            SoloActor::Primary,
            "hunter-strike",
            "Hunter struck the Explorer.".into(),
            None,
            None,
            None,
        );
    }

    if let (ArchetypeState::UsurpersWake(puw), ArchetypeState::UsurpersWake(nuw)) =
        (&prev.mode, &next.mode)
        && nuw.rival_steals > puw.rival_steals
    {
        push(
            SoloActor::Rival,
            "rival-steal",
            "Rival claimed a market card.".into(),
            None,
            None,
            None,
        );
    }

    if let SoloPhase::GameOver { outcome } = next.phase
        && !matches!(prev.phase, SoloPhase::GameOver { .. })
    {
        push(
            SoloActor::Primary,
            "game-over",
            format!("Solo game over: {outcome:?}."),
            None,
            None,
            None,
        );
    }

    out
}
