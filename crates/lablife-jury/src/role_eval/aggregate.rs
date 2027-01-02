//! Single shared N-judge panel aggregator and strict `[1.0, 10.0]` score validation used
//! identically by `role_eval`, `rescore`, and `publish/audit`. Never fills pruned judge slots
//! with synthetic zeros.

use super::scoring::round2;
use super::types::{CriticNotes, FiveModelPanelResult, RawModelScores10, SingleCriticEvaluation};
use crate::error::{JuryError, JuryResult};
use crate::linguistics::{
    RoleComedicDevice, RoleHumanDomain, RoleOntology, RoleRegister, RoleWorldLayer,
};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

/// Deterministic priority order for tie-breaking categorical linguistic tags across active
/// generative critics: on a 2-way tie (e.g. `fable` vs `astra`), `fable` wins deterministically.
pub const CRITIC_PRIORITY_ORDER: [&str; 4] = ["fable", "astra", "carbon", "grok"];

/// Validates all numeric critic scores are finite and within the `[1.0, 10.0]` scale.
pub fn validate_critic_eval_scores(
    eval: &SingleCriticEvaluation,
    provider: &str,
) -> JuryResult<()> {
    for (field, val) in [
        ("labyrinthWit10", eval.labyrinth_wit10),
        ("deckFitAndAppeal10", eval.deck_fit_and_appeal10),
        ("inhabitableAgency10", eval.inhabitable_agency10),
    ] {
        if !val.is_finite() || !(1.0..=10.0).contains(&val) {
            return Err(JuryError::ProviderFailed {
                provider: provider.to_owned(),
                detail: format!("{field} score {val} is non-finite or outside [1.0, 10.0]"),
            });
        }
    }
    Ok(())
}

/// Validates every present generative critic in a panel (and the decision2 `1..=5` scores).
pub fn validate_panel_scores(panel: &FiveModelPanelResult) -> JuryResult<()> {
    for (name, ev) in [
        ("grok", panel.grok.as_ref()),
        ("fable", Some(&panel.fable)),
        ("astra", Some(&panel.astra)),
        ("carbon", panel.carbon.as_ref()),
    ] {
        if let Some(eval) = ev {
            validate_critic_eval_scores(eval, name)?;
        }
    }
    if !panel.decision2.voice1_to5.is_finite() || !(1.0..=5.0).contains(&panel.decision2.voice1_to5)
    {
        return Err(JuryError::ProviderFailed {
            provider: "gemini-decision-2".to_owned(),
            detail: format!(
                "voice1To5 {} outside [1.0, 5.0]",
                panel.decision2.voice1_to5
            ),
        });
    }
    if !panel.decision2.agency1_to5.is_finite()
        || !(1.0..=5.0).contains(&panel.decision2.agency1_to5)
    {
        return Err(JuryError::ProviderFailed {
            provider: "gemini-decision-2".to_owned(),
            detail: format!(
                "agency1To5 {} outside [1.0, 5.0]",
                panel.decision2.agency1_to5
            ),
        });
    }
    Ok(())
}

/// Vote-share distributions computed across active generative critics (never zero-padded).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelSoftShares {
    pub ontology: BTreeMap<String, f64>,
    pub world_layer: BTreeMap<String, f64>,
    pub register: BTreeMap<String, f64>,
    pub human_domain: BTreeMap<String, f64>,
    pub comedic_device: BTreeMap<String, f64>,
}

/// Canonical aggregated summary of a 3-model active or 5-model legacy critic panel.
#[derive(Debug, Clone)]
pub struct PanelAggregation {
    pub raw10: RawModelScores10,
    pub punch10: RawModelScores10,
    pub appeal10: RawModelScores10,
    pub notes: CriticNotes,
    pub mean_raw10: f64,
    pub mean_punch10: f64,
    pub mean_appeal10: f64,
    pub inhabitable_agency10: f64,
    pub ontology: RoleOntology,
    pub world_layer: RoleWorldLayer,
    pub register: RoleRegister,
    pub human_domain: RoleHumanDomain,
    pub comedic_device: RoleComedicDevice,
    pub soft_shares: PanelSoftShares,
    pub iterate_voters: Vec<String>,
    pub active_critic_count: usize,
    pub active_total_judge_count: usize,
}

/// Deterministic plurality vote over non-empty priority-ordered votes (first in `votes` wins ties).
#[must_use]
pub fn majority_vote_slice<T: Copy + Eq + std::hash::Hash>(votes: &[T]) -> Option<T> {
    let first = *votes.first()?;
    let mut counts: HashMap<T, usize> = HashMap::new();
    for &v in votes {
        *counts.entry(v).or_insert(0) += 1;
    }
    let mut best = first;
    let mut best_cnt = 0usize;
    for &v in votes {
        let c = counts.get(&v).copied().unwrap_or(0);
        if c > best_cnt {
            best_cnt = c;
            best = v;
        }
    }
    Some(best)
}

fn vote_shares_slice<T: Copy + Serialize>(votes: &[T]) -> BTreeMap<String, f64> {
    if votes.is_empty() {
        return BTreeMap::new();
    }
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for v in votes {
        let key = serde_json::to_value(v)
            .ok()
            .and_then(|val| val.as_str().map(str::to_owned))
            .unwrap_or_default();
        *counts.entry(key).or_insert(0) += 1;
    }
    let nf = votes.len() as f64;
    counts
        .into_iter()
        .map(|(k, c)| (k, round2((c as f64) / nf)))
        .collect()
}

fn combined_critic_10(ev: &SingleCriticEvaluation) -> f64 {
    round2(0.55 * ev.labyrinth_wit10 + 0.45 * ev.deck_fit_and_appeal10)
}

/// Aggregates any panel (`fable + astra + decision2` or legacy 5-model `grok + fable + astra +
/// carbon + decision2`) using exact active-judge denominators and deterministic tie-breaking
/// (`fable` > `astra` > `carbon` > `grok`).
#[must_use]
pub fn aggregate_panel(panel: &FiveModelPanelResult) -> PanelAggregation {
    // Priority order matches `CRITIC_PRIORITY_ORDER`: fable, astra, carbon, grok.
    let ordered: [(&str, Option<&SingleCriticEvaluation>); 4] = [
        ("fable", Some(&panel.fable)),
        ("astra", Some(&panel.astra)),
        ("carbon", panel.carbon.as_ref()),
        ("grok", panel.grok.as_ref()),
    ];
    let present: Vec<(&str, &SingleCriticEvaluation)> = ordered
        .into_iter()
        .filter_map(|(name, opt)| opt.map(|ev| (name, ev)))
        .collect();

    let raw_grok = panel.grok.as_ref().map(combined_critic_10);
    let raw_fable = combined_critic_10(&panel.fable);
    let raw_astra = combined_critic_10(&panel.astra);
    let raw_carbon = panel.carbon.as_ref().map(combined_critic_10);
    let raw_d2 = round2(panel.decision2.score10_equiv);

    let raw10 = RawModelScores10 {
        grok: raw_grok,
        fable: raw_fable,
        astra: raw_astra,
        carbon: raw_carbon,
        decision2: raw_d2,
    };
    let punch10 = RawModelScores10 {
        grok: panel.grok.as_ref().map(|e| round2(e.labyrinth_wit10)),
        fable: round2(panel.fable.labyrinth_wit10),
        astra: round2(panel.astra.labyrinth_wit10),
        carbon: panel.carbon.as_ref().map(|e| round2(e.labyrinth_wit10)),
        decision2: raw_d2,
    };
    let appeal10 = RawModelScores10 {
        grok: panel.grok.as_ref().map(|e| round2(e.deck_fit_and_appeal10)),
        fable: round2(panel.fable.deck_fit_and_appeal10),
        astra: round2(panel.astra.deck_fit_and_appeal10),
        carbon: panel
            .carbon
            .as_ref()
            .map(|e| round2(e.deck_fit_and_appeal10)),
        decision2: raw_d2,
    };
    let notes = CriticNotes {
        grok: panel.grok.as_ref().map(|e| e.note.clone()),
        fable: panel.fable.note.clone(),
        astra: panel.astra.note.clone(),
        carbon: panel.carbon.as_ref().map(|e| e.note.clone()),
    };

    let active_critic_count = present.len();
    let active_total_judge_count = active_critic_count + 1;
    let sum_raw_critics: f64 = present.iter().map(|(_, e)| combined_critic_10(e)).sum();
    let mean_raw10 = round2((sum_raw_critics + raw_d2) / (active_total_judge_count as f64));
    let mean_punch10 = round2(
        present.iter().map(|(_, e)| e.labyrinth_wit10).sum::<f64>()
            / (active_critic_count.max(1) as f64),
    );
    let mean_appeal10 = round2(
        present
            .iter()
            .map(|(_, e)| e.deck_fit_and_appeal10)
            .sum::<f64>()
            / (active_critic_count.max(1) as f64),
    );
    let d2_agency10 = 1.0 + 2.25 * (panel.decision2.agency1_to5 - 1.0);
    let sum_agency_critics: f64 = present.iter().map(|(_, e)| e.inhabitable_agency10).sum();
    let inhabitable_agency10 =
        round2((sum_agency_critics + d2_agency10) / (active_total_judge_count as f64));

    let ont_votes: Vec<RoleOntology> = present.iter().map(|(_, e)| e.ontology).collect();
    let wl_votes: Vec<RoleWorldLayer> = present.iter().map(|(_, e)| e.world_layer).collect();
    let reg_votes: Vec<RoleRegister> = present.iter().map(|(_, e)| e.register).collect();
    let dom_votes: Vec<RoleHumanDomain> = present.iter().map(|(_, e)| e.human_domain).collect();
    let dev_votes: Vec<RoleComedicDevice> = present.iter().map(|(_, e)| e.comedic_device).collect();

    let mut iterate_voters = Vec::new();
    for (name, ev) in [
        ("grok", raw_grok),
        ("fable", Some(raw_fable)),
        ("astra", Some(raw_astra)),
        ("carbon", raw_carbon),
    ] {
        if let Some(val) = ev
            && val < 5.0
        {
            iterate_voters.push(name.to_owned());
        }
    }

    PanelAggregation {
        raw10,
        punch10,
        appeal10,
        notes,
        mean_raw10,
        mean_punch10,
        mean_appeal10,
        inhabitable_agency10,
        ontology: majority_vote_slice(&ont_votes).unwrap_or(panel.fable.ontology),
        world_layer: majority_vote_slice(&wl_votes).unwrap_or(panel.fable.world_layer),
        register: majority_vote_slice(&reg_votes).unwrap_or(panel.fable.register),
        human_domain: majority_vote_slice(&dom_votes).unwrap_or(panel.fable.human_domain),
        comedic_device: majority_vote_slice(&dev_votes).unwrap_or(panel.fable.comedic_device),
        soft_shares: PanelSoftShares {
            ontology: vote_shares_slice(&ont_votes),
            world_layer: vote_shares_slice(&wl_votes),
            register: vote_shares_slice(&reg_votes),
            human_domain: vote_shares_slice(&dom_votes),
            comedic_device: vote_shares_slice(&dev_votes),
        },
        iterate_voters,
        active_critic_count,
        active_total_judge_count,
    }
}
