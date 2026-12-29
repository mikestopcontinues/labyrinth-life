use crate::config::{RulesetToSoloAdapter, SoloConfig};
use crate::engine::{create_solo_game, get_all_legal_actions, get_legal_actions};
use crate::error::SoloError;
use crate::modes::{cumulative_score, lead_actor, target_points};
use crate::types::{ArchetypeState, SoloAction, SoloActor, SoloOutcome, SoloPhase, SoloState};
use lablife_core::replay::MAX_REPLAY_TARGET_POINTS;
use lablife_core::{RULESET_SCHEMA_VERSION, RulesetSpec, Seed};
use lablife_rules::types::{CardDef, Power};
use serde::{Deserialize, Deserializer, Serialize};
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

/// Self-contained 1P solo wire replay carrying its full `SoloConfig`, schema version, seed,
/// scalar `target_points`, aligned `mp_ruleset_hint`, and validated action log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloReplay {
    pub ruleset_schema_version: u32,
    pub seed: Seed,
    pub config: SoloConfig,
    pub target_points: i16,
    pub mp_ruleset_hint: RulesetSpec,
    pub actions: Vec<SoloAction>,
}

impl<'de> Deserialize<'de> for SoloReplay {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawSoloReplay {
            ruleset_schema_version: u32,
            seed: Seed,
            config: SoloConfig,
            target_points: i16,
            mp_ruleset_hint: RulesetSpec,
            actions: Vec<SoloAction>,
        }
        let raw = RawSoloReplay::deserialize(deserializer)?;
        let replay = Self {
            ruleset_schema_version: raw.ruleset_schema_version,
            seed: raw.seed,
            config: raw.config,
            target_points: raw.target_points,
            mp_ruleset_hint: raw.mp_ruleset_hint,
            actions: raw.actions,
        };
        replay.validate().map_err(serde::de::Error::custom)?;
        Ok(replay)
    }
}

impl SoloReplay {
    /// Validates schema version, `SoloConfig`, target consistency, and `mp_ruleset_hint` parity.
    pub fn validate(&self) -> Result<(), SoloError> {
        if self.ruleset_schema_version != RULESET_SCHEMA_VERSION {
            return Err(SoloError::InvalidReplay(format!(
                "ruleset schema version {} does not match {RULESET_SCHEMA_VERSION}",
                self.ruleset_schema_version
            )));
        }
        self.config.validate()?;
        if !(1..=MAX_REPLAY_TARGET_POINTS).contains(&self.target_points) {
            return Err(SoloError::InvalidReplay(format!(
                "solo replay target_points {} out of valid range 1..={MAX_REPLAY_TARGET_POINTS}",
                self.target_points
            )));
        }
        let expected_target = solo_target_points(&self.config);
        if self.target_points != expected_target {
            return Err(SoloError::InvalidReplay(format!(
                "solo replay target_points {} does not match config target {expected_target}",
                self.target_points
            )));
        }
        let expected_hint =
            RulesetSpec::try_from_config(&RulesetToSoloAdapter::to_mp_ruleset_hint(&self.config))
                .map_err(|e| SoloError::InvalidReplay(e.to_string()))?;
        if self.mp_ruleset_hint != expected_hint {
            return Err(SoloError::InvalidReplay(
                "mp_ruleset_hint does not match SoloConfig".into(),
            ));
        }
        Ok(())
    }
}

/// Pure Sans-I/O 1P solo game session owning live `SoloState`, strict legality checking,
/// deterministic event synthesis, and self-contained `SoloReplay` round-tripping.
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

    /// Reconstructs a `SoloSession` deterministically from a self-contained `SoloReplay`,
    /// re-validating both the replay envelope and the legality of every recorded `SoloAction`.
    pub fn replay_from(replay: &SoloReplay, cards: Arc<[CardDef]>) -> Result<Self, SoloError> {
        replay.validate()?;
        let mut session = Self::new(replay.seed.clone(), replay.config.clone(), cards)?;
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

    /// Exports a self-contained, JSON-serializable `SoloReplay` reproducing this session bit-for-bit.
    pub fn to_replay(&self) -> Result<SoloReplay, SoloError> {
        let mp_hint = RulesetToSoloAdapter::to_mp_ruleset_hint(&self.config);
        let spec = RulesetSpec::try_from_config(&mp_hint)
            .map_err(|e| SoloError::InvalidReplay(e.to_string()))?;
        let replay = SoloReplay {
            ruleset_schema_version: RULESET_SCHEMA_VERSION,
            seed: self.seed.clone(),
            config: self.config.clone(),
            target_points: solo_target_points(&self.config),
            mp_ruleset_hint: spec,
            actions: self.action_log.clone(),
        };
        replay.validate()?;
        Ok(replay)
    }

    /// Strictly validates `action` against the full legal-action set before applying it,
    /// appending deterministic `SoloEvent`s and recording the action log atomically.
    pub fn apply(&mut self, action: SoloAction) -> Result<SoloTurnDelta, SoloError> {
        if self.is_game_over() {
            return Err(SoloError::GameOver);
        }
        if !get_all_legal_actions(&self.state).contains(&action) {
            return Err(SoloError::IllegalAction { action });
        }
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

/// Canonical scalar target points for a `SoloConfig` (dispatched via `SoloModeHooks::target_points`).
#[must_use]
pub fn solo_target_points(config: &SoloConfig) -> i16 {
    target_points(config).clamp(1, MAX_REPLAY_TARGET_POINTS as u32) as i16
}

/// Pure event synthesizer comparing `(prev, next, action)` deterministically using persistent
/// `cumulative_score` so turn-rollover resets never emit bogus negative `points_delta` values.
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
    let cum_delta = cumulative_score(next) - cumulative_score(prev);
    let score_delta_opt =
        (cum_delta != 0).then(|| cum_delta.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16);

    match action {
        SoloAction::ChooseLead { primary } => {
            let label = if primary { "Primary" } else { "Partner" };
            push(
                actor,
                "choose-lead",
                format!("Selected {label} Twin to lead."),
                None,
                None,
                score_delta_opt,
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
                score_delta_opt,
            );
        }
        SoloAction::PlayCard { card_id, coord, .. } => {
            push(
                actor,
                "play-card",
                format!("Placed card #{card_id} at ({}, {}).", coord.q, coord.r),
                None,
                None,
                score_delta_opt,
            );
        }
        SoloAction::PassSealedPlacement => {
            push(
                actor,
                "pass-sealed",
                "No legal placement remained — maze sealed.".into(),
                None,
                None,
                score_delta_opt,
            );
        }
        SoloAction::ChoosePower { .. } => {}
        SoloAction::DeclinePower => {
            if matches!(prev.phase, SoloPhase::ChoosePower { .. }) {
                push(
                    actor,
                    "power",
                    "Declined power.".into(),
                    None,
                    None,
                    score_delta_opt,
                );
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
                    score_delta_opt,
                );
            }
        }
        SoloAction::StepMove { .. } => {
            if next.telemetry.dead_ends > prev.telemetry.dead_ends {
                push(
                    actor,
                    "dead-end",
                    format!("{actor:?} hit a dead-end and reoriented."),
                    None,
                    None,
                    score_delta_opt,
                );
            } else if next.telemetry.voids > prev.telemetry.voids {
                push(
                    actor,
                    "void",
                    format!("{actor:?} entered the void and reoriented."),
                    None,
                    None,
                    score_delta_opt,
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
                    let summary = if let Some(sd) = score_delta_opt {
                        let sign = if sd > 0 { "+" } else { "" };
                        format!("{actor:?} entered ({},{}) ({sign}{sd}).", nc.q, nc.r)
                    } else {
                        format!("{actor:?} entered ({},{}).", nc.q, nc.r)
                    };
                    push(actor, kind, summary, None, None, score_delta_opt);
                } else if let Some(sd) = score_delta_opt {
                    let sign = if sd > 0 { "+" } else { "" };
                    push(
                        actor,
                        "score-update",
                        format!("{actor:?} score changed ({sign}{sd})."),
                        None,
                        None,
                        Some(sd),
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
            push(actor, "swap-goal", summary, None, None, score_delta_opt);
        }
        SoloAction::DiscardLuckCard { card_id } => {
            push(
                actor,
                "luck-discard",
                format!("Discarded card #{card_id} for Luck."),
                Some(Power::Luck),
                None,
                score_delta_opt,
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
                push(
                    actor,
                    "power",
                    format!("Used {power:?}."),
                    Some(power),
                    None,
                    score_delta_opt,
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
