//! Pure-Rust port of the calibrated BGG Audience Coalition & Telemetry Bridge
//! (`labyrinth-life-audience/src/audience/{telemetryBridge,predictiveEngine}.ts`).
//!
//! Verified against TypeScript golden fixtures (`tests/fixtures/audience_parity_golden.json`)
//! to ensure byte-identical audience ratings, bounce gates, player-count polls, and coalition
//! scores across all ruleset permutations.

use labyrinth_rules::types::{
    BoardModifyScope, CommandController, CommandMode, DevianceMode, FreshHexMode, GoalSwapMode,
    HazardMoveMode, KnowHowMode, LuckMode, PlaymatRimMode, Power, RulesetConfig, TurnOrderMode,
    VoidBehavior,
};
use rayon::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarCohortDeck {
    pub cohorts: Vec<AvatarCohortCard>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarCohortCard {
    pub cohort_id: String,
    pub market_role: String,
    pub weight: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerCountTelemetrySlice {
    pub player_count: usize,
    pub avg_turns: f64,
    pub dead_ends_per_game: f64,
    pub voids_per_game: f64,
    pub sudden_death_rate: f64,
    pub deadlock_or_timeout_rate: f64,
    pub mean_power_fizzle_rate: f64,
    pub skill_win_rate: Option<f64>,
    pub negative_sting_turn_rate: Option<f64>,
    #[serde(alias = "dead_end_dodge_rate")]
    pub dead_end_dodge_rate_per_100_turns: Option<f64>,
    #[serde(alias = "void_rate_when_goal_live")]
    pub void_rate_when_goal_live_per_100_turns: Option<f64>,
    #[serde(default, alias = "scoring_turn_rate")]
    pub scoring_turn_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BggPlayerCountPollRow {
    pub p: usize,
    pub min: i32,
    #[serde(rename = "waitSec")]
    pub wait_sec: i32,
    pub best: f64,
    pub rec: f64,
    #[serde(rename = "notRec")]
    pub not_rec: f64,
    pub verdict: &'static str,
}

#[derive(Debug, Clone)]
pub struct DeductionAndTeachDiagnostics {
    pub negative_deduction_channels: usize,
    pub deduction_magnitude_sum: i32,
    pub prospect_loss_aversion_penalty: f64,
    pub estimated_teach_minutes: f64,
    pub mean_dead_end_dodge_rate_per_100_turns: f64,
    pub mean_live_goal_void_rate_per_100_turns: f64,
    pub exploit_gameyness_penalty: f64,
    pub low_stakes_flatness_penalty: f64,
    pub playmat_profile: &'static str,
}

#[derive(Debug, Clone)]
pub struct GameDesignProfile {
    pub id: String,
    pub name: String,
    pub weight: f64,
    pub play_time_minutes: i32,
    pub true_sweet_spot_max_players: usize,
    pub brisk_pacing: f64,
    pub living_spatial_map: f64,
    pub multi_use_card_combo: f64,
    pub direct_conflict_teeth: f64,
    pub peaceful_cozy_signal: f64,
    pub agency_control: f64,
    pub arbitrary_chaos_risk: f64,
    pub stall_ap_lockout_risk: f64,
    pub craft_visual_presence: f64,
    pub ergonomic_legibility: f64,
    pub flimsy_micro_filler_signal: f64,
    pub sterile_nameless_abstract: f64,
    pub character_satire_warmth: f64,
    pub fomo_withheld_risk: f64,
    pub honest_expectation_framing: f64,
}

#[derive(Debug, Clone)]
pub struct TriggeredBounceGate {
    pub reason: &'static str,
}

#[derive(Debug, Clone)]
pub struct CohortEvalSummary {
    pub cohort_id: String,
    pub market_role: String,
    pub cohort_weight: f64,
    pub realized_buyer_share_weight: f64,
    pub top_of_funnel_pull: f64,
    pub expected_bgg_rating: f64,
    pub pct_delight_8_plus: f64,
    pub pct_bounce_5_minus: f64,
    pub predicted_churn_rate: f64,
    pub triggered_gates: Vec<TriggeredBounceGate>,
}

#[derive(Debug, Clone)]
pub struct AggregateAudienceMetrics {
    pub expected_bgg_rating: f64,
    pub predicted_churn_rate: f64,
}

#[derive(Debug, Clone)]
pub struct RankedAudienceResult {
    pub permutation_id: String,
    pub coalition: f64,
    pub core_bgg: f64,
    pub addr_bgg: f64,
    pub buyer_bgg: f64,
    pub churn_pct: f64,
    pub strategy_24p: f64,
    pub social_46p: f64,
    pub loss_aversion: f64,
    pub teach_min: f64,
    pub weight: f64,
    pub play_time_min: i32,
    pub sweet_max_p: usize,
    pub best_at: String,
    pub pareto_audience: bool,
    pub frictions: Vec<String>,
    pub cohorts: Vec<(String, f64, f64)>, // (cohortId, expectedBggRating, predictedChurnRate)
    pub poll: Vec<BggPlayerCountPollRow>,
}

#[inline]
fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

#[inline]
fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

#[inline]
fn clamp_f64(x: f64, lo: f64, hi: f64) -> f64 {
    x.clamp(lo, hi)
}

const ORDINAL_BGG_CENTERS: [f64; 5] = [3.6, 5.3, 6.6, 7.6, 8.7];

const SSR_ANCHOR_SETS: [[&str; 5]; 3] = [
    [
        "Hard pass and avoid: frustrating chaotic or boring experience that I have zero desire to play again and would trade away immediately.",
        "Disappointing and flawed: clunky friction, drag, or weak decisions mean I lean against playing or buying this.",
        "Mixed and conditional: playable with some clever ideas, though caveats and table friction keep me on the fence.",
        "Solid keeper that I recommend: engaging tactical choices, brisk flow, and clean design that fits our game night well.",
        "Enthusiastic favorite and instant buy: brilliant replayable tension, table presence, and memorable turns I want to play dozens of times.",
    ],
    [
        "It is very unlikely I would keep or play this game; major dealbreakers ruin the session.",
        "I probably would not bring this to the table given better alternatives in the same slot.",
        "I am undecided; it works in the right mood with the right group, yet has noticeable drawbacks.",
        "I would gladly buy and table this regularly; the mechanisms and presentation click together.",
        "I would buy this immediately and evangelize it; top-tier design craft and endlessly replayable agency.",
    ],
    [
        "Complete bounce: feels arbitrary, tedious, soulless, or overwhelming, heading straight to the trade pile.",
        "Lukewarm miss: the gimmick wears thin fast and friction outweighs the fun after one play.",
        "Decent situational filler: some fun moments, even if certain turns or visual choices hold it back.",
        "Strong recommendation: sharp interactive decisions, readable board state, and satisfying momentum.",
        "Absolute standout hit: hits every mark for smart combos, spatial drama, and effortless table legibility.",
    ],
];

struct SsrRegexes {
    negation_prefix: Regex,
    level1: Regex,
    level2: Regex,
    level3: Regex,
    level4: Regex,
    level5: Regex,
    stopwords: HashSet<&'static str>,
}

static SSR_RE: LazyLock<SsrRegexes> = LazyLock::new(|| {
    let mk = |pat: &str| match Regex::new(pat) {
        Ok(r) => r,
        Err(_) => unreachable!("static regex pattern is valid"),
    };
    SsrRegexes {
        negation_prefix: mk(
            r"\b(?:no|not|zero|without|never|avoid|avoids|avoiding|dodge|dodges|eliminat\w*|free of|kills any)\s+(?:\S+\s+){0,3}$",
        ),
        level1: mk(
            r"\b(hard pass|avoid|trade pile|trade away|pointless|bounce|ruin|cash-grab|soulless|misleading|tricked|steer clear|headache|disqualifier|non-starter|donate)\b",
        ),
        level2: mk(
            r"\b(flawed|lukewarm|slight|wears off|squint\w*|clunky|drag|lean against|disappoint\w*|overwhelm\w*|brain freeze|fiddly)\b",
        ),
        level3: mk(r"\b(mixed|conditional|situational|caveat|on the fence|undecided|decent)\b"),
        level4: mk(
            r"\b(solid|recommend|keeper|gladly|clicks|sharp interactive|brisk flow|fits our|plays cleanly|moving briskly|quick rematches|legitimate multi-use|delivered exactly)\b",
        ),
        level5: mk(
            r"\b(enthusiastic|standout|brilliant|instant buy|dozens of times|top-tier|endlessly replayable|agonizingly good)\b",
        ),
        stopwords: HashSet::from([
            "the", "and", "for", "that", "this", "with", "from", "have", "are", "was", "but",
            "not", "you", "our", "its", "into", "when", "than",
        ]),
    }
});

struct SparseTextVec {
    weights: HashMap<String, f64>,
    norm: f64,
}

static ANCHOR_EMBEDDINGS: LazyLock<Vec<[SparseTextVec; 5]>> = LazyLock::new(|| {
    SSR_ANCHOR_SETS
        .iter()
        .map(|set| {
            [
                embed_text(set[0]),
                embed_text(set[1]),
                embed_text(set[2]),
                embed_text(set[3]),
                embed_text(set[4]),
            ]
        })
        .collect()
});

fn has_unnegated_match(norm_text: &str, pattern: &Regex) -> bool {
    let re = &*SSR_RE;
    for m in pattern.find_iter(norm_text) {
        let idx = m.start();
        let mut start = idx.saturating_sub(48);
        while start > 0 && !norm_text.is_char_boundary(start) {
            start -= 1;
        }
        let prefix = &norm_text[start..idx];
        if !re.negation_prefix.is_match(prefix) {
            return true;
        }
    }
    false
}

fn embed_text(text: &str) -> SparseTextVec {
    let re = &*SSR_RE;
    let mut cleaned = String::with_capacity(text.len());
    let mut prev_space = true;
    for ch in text.chars() {
        let lc = ch.to_ascii_lowercase();
        if lc.is_ascii_alphanumeric() || lc == '-' {
            cleaned.push(lc);
            prev_space = false;
        } else if !prev_space {
            cleaned.push(' ');
            prev_space = true;
        }
    }
    let norm = cleaned.trim();
    let tokens: Vec<&str> = norm
        .split(' ')
        .filter(|tok| tok.len() >= 2 && !re.stopwords.contains(*tok))
        .collect();

    let mut vec: HashMap<String, f64> = HashMap::with_capacity(tokens.len() * 5);
    let mut add = |key: String, w: f64| {
        *vec.entry(key).or_insert(0.0) += w;
    };

    for (i, tok) in tokens.iter().enumerate() {
        add(format!("w:{tok}"), 1.2);
        if tok.len() >= 4 {
            add(format!("s:{}", &tok[..4]), 0.7);
        }
        if let Some(next_tok) = tokens.get(i + 1) {
            add(format!("b:{tok}_{next_tok}"), 1.4);
        }
        let bytes = tok.as_bytes();
        if bytes.len() >= 3 {
            for c in 0..=(bytes.len() - 3) {
                if let Ok(sub) = std::str::from_utf8(&bytes[c..c + 3]) {
                    add(format!("c:{sub}"), 0.2);
                }
            }
        }
    }

    if has_unnegated_match(norm, &re.level1) {
        add("concept:level1_bounce".to_owned(), 3.2);
    }
    if has_unnegated_match(norm, &re.level2) {
        add("concept:level2_skeptical".to_owned(), 2.8);
    }
    if re.level3.is_match(norm) {
        add("concept:level3_mixed".to_owned(), 2.8);
    }
    if re.level4.is_match(norm) {
        add("concept:level4_keeper".to_owned(), 2.8);
    }
    if re.level5.is_match(norm) {
        add("concept:level5_evangelist".to_owned(), 3.2);
    }

    let norm_sq: f64 = vec.values().map(|v| v * v).sum();
    SparseTextVec {
        weights: vec,
        norm: norm_sq.sqrt(),
    }
}

fn cosine_sim(a: &SparseTextVec, b: &SparseTextVec) -> f64 {
    if a.norm <= 0.0 || b.norm <= 0.0 {
        return 0.0;
    }
    let mut dot = 0.0;
    for (k, va) in &a.weights {
        if let Some(vb) = b.weights.get(k) {
            dot += va * vb;
        }
    }
    dot / (a.norm * b.norm)
}

fn compute_ssr_pmf(response_text: &str) -> [f64; 5] {
    let response_vec = embed_text(response_text);
    let mut accum = [0.0f64; 5];
    let eps = 0.015;

    for anchor_set in &*ANCHOR_EMBEDDINGS {
        let mut sims = [0.0f64; 5];
        for r in 0..5 {
            sims[r] = cosine_sim(&response_vec, &anchor_set[r]);
        }
        let mut min_sim = sims[0];
        let mut arg_min = 0usize;
        for (r, &s) in sims.iter().enumerate().skip(1) {
            if s < min_sim {
                min_sim = s;
                arg_min = r;
            }
        }
        let mut weights = [0.0f64; 5];
        let mut z = 0.0;
        for r in 0..5 {
            let shifted = (sims[r] - min_sim).max(0.0) + if r == arg_min { eps } else { 0.0 };
            weights[r] = shifted;
            z += shifted;
        }
        for r in 0..5 {
            accum[r] += if z > 0.0 { weights[r] / z } else { 0.2 };
        }
    }

    let m = ANCHOR_EMBEDDINGS.len() as f64;
    let p0 = round4(accum[0] / m);
    let p1 = round4(accum[1] / m);
    let p2 = round4(accum[2] / m);
    let p3 = round4(accum[3] / m);
    let p4 = round4(1.0 - (p0 + p1 + p2 + p3));
    [p0, p1, p2, p3, p4]
}

fn compute_playmat_profile(ruleset: &RulesetConfig) -> &'static str {
    if !ruleset.infinite_playmat {
        return "open_table";
    }
    match ruleset.playmat_rim_mode {
        PlaymatRimMode::Full18Loops => "pm18_forgiving",
        PlaymatRimMode::Half9Loops => "pm9_balanced",
        PlaymatRimMode::SixLoops => "pm6_taut",
        PlaymatRimMode::NoLoops => "pm0_brutal",
    }
}

pub fn compute_deduction_and_teach_diagnostics(
    ruleset: &RulesetConfig,
    slices: &[PlayerCountTelemetrySlice],
) -> DeductionAndTeachDiagnostics {
    let neg_mismatch = f64::from(ruleset.mismatch_points.min(0)).abs();
    let neg_dead_end = f64::from(ruleset.dead_end_penalty.min(0)).abs();
    let neg_void = f64::from(ruleset.void_points.min(0)).abs();

    let negative_deduction_channels = usize::from(neg_mismatch > 0.0)
        + usize::from(neg_dead_end > 0.0)
        + usize::from(neg_void > 0.0);
    let deduction_magnitude_sum = (neg_mismatch + neg_dead_end + neg_void).round() as i32;

    let mean_hazards_per_game = if slices.is_empty() {
        3.2
    } else {
        slices
            .iter()
            .map(|s| s.dead_ends_per_game + s.voids_per_game)
            .sum::<f64>()
            / (slices.len() as f64)
    };
    let mean_sting_rate = if slices.is_empty() {
        0.1
    } else {
        slices
            .iter()
            .map(|s| {
                s.negative_sting_turn_rate.unwrap_or_else(|| {
                    clamp_f64(
                        (s.dead_ends_per_game + s.voids_per_game) / s.avg_turns.max(10.0),
                        0.0,
                        0.45,
                    )
                })
            })
            .sum::<f64>()
            / (slices.len() as f64)
    };

    let below_zero_multiplier = if ruleset.allow_negative_scores {
        1.35
    } else {
        1.0
    };
    let involuntary_push_amplifier = if ruleset.command_controller
        == CommandController::ActivePlayer
        && ruleset.command_mode == CommandMode::Canonical
    {
        1.22
    } else {
        1.0
    };
    let weighted_channel_severity = 0.21 * neg_mismatch
        + 0.08 * neg_dead_end
        + 0.07 * neg_void
        + 0.14 * (neg_mismatch - 1.0).max(0.0)
        + 0.11 * (neg_dead_end - 1.0).max(0.0)
        + 0.1 * (neg_void - 1.0).max(0.0);
    let raw_loss_sting = 2.25
        * below_zero_multiplier
        * involuntary_push_amplifier
        * mean_sting_rate
        * weighted_channel_severity
        * clamp_f64(0.65 + mean_hazards_per_game / 8.0, 0.65, 1.6);

    let disabled_cnt = ruleset.disabled_powers_mask.count_ones() as usize;
    let active_power_count = 16usize.saturating_sub(disabled_cnt).max(4) as f64;
    let mut distinct_mags: Vec<i32> = Vec::with_capacity(3);
    for mag in [neg_mismatch as i32, neg_dead_end as i32, neg_void as i32] {
        if mag > 0 && !distinct_mags.contains(&mag) {
            distinct_mags.push(mag);
        }
    }
    let distinct_penalty_magnitudes = distinct_mags.len();

    let hazard_move_teach_tax = match ruleset.hazard_move_mode {
        HazardMoveMode::RicochetWallsStopVoid => 0.42,
        HazardMoveMode::Ricochet => 0.35,
        HazardMoveMode::StopOnHazard => 0.0,
    };
    let know_how_override_teach_tax = match ruleset.know_how_mode {
        KnowHowMode::RemoveAndDraw => 0.18,
        KnowHowMode::Sanctuary => 0.14,
        KnowHowMode::RemoveOnly => 0.0,
    };
    let deviance_override_teach_tax = match ruleset.deviance_mode {
        DevianceMode::Sanctuary => 0.14,
        DevianceMode::SwapCards => 0.0,
    };
    let command_teach_tax = match ruleset.command_mode {
        CommandMode::HijackScore => 0.18,
        CommandMode::Canonical | CommandMode::PositionalOnly => 0.0,
    };
    let luck_teach_tax = match ruleset.luck_mode {
        LuckMode::TopDeckPower => 0.10,
        LuckMode::DiscardAndDraw | LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 => 0.0,
    };
    let optional_power_teach_delta = if ruleset.optional_power { -0.15 } else { 0.0 };
    let fresh_hex_teach_tax = match ruleset.fresh_hex_mode {
        FreshHexMode::Off => 0.0,
        FreshHexMode::OncePerTurn => 0.12,
        FreshHexMode::ExcludeTurnStart => 0.20,
    };
    let goal_swap_teach_tax = if ruleset.void_behavior == VoidBehavior::OptionalSwap {
        match ruleset.goal_swap_mode {
            GoalSwapMode::BlindTop => 0.0,
            GoalSwapMode::Draw2Pick1 => 0.15,
            GoalSwapMode::Crossroads3 => 0.25,
        }
    } else {
        0.0
    };
    let estimated_teach_minutes = round4(
        (3.2 + 0.09 * active_power_count
            + if ruleset.turn_order_mode == TurnOrderMode::ChoicePerTurn {
                0.45
            } else {
                0.0
            }
            + 0.35 * (negative_deduction_channels as f64)
            + 0.3 * (distinct_penalty_magnitudes.saturating_sub(1) as f64)
            + hazard_move_teach_tax
            + know_how_override_teach_tax
            + deviance_override_teach_tax
            + command_teach_tax
            + luck_teach_tax
            + optional_power_teach_delta
            + fresh_hex_teach_tax
            + goal_swap_teach_tax
            + if ruleset.sabotage_cooldown_turns > 0 {
                0.45
            } else {
                0.0
            })
        .max(2.5),
    );

    let mean_dodge = round4(if slices.is_empty() {
        0.0
    } else {
        slices
            .iter()
            .map(|s| s.dead_end_dodge_rate_per_100_turns.unwrap_or(0.0))
            .sum::<f64>()
            / (slices.len() as f64)
    });
    let mean_live_void = round4(if slices.is_empty() {
        0.0
    } else {
        slices
            .iter()
            .map(|s| s.void_rate_when_goal_live_per_100_turns.unwrap_or(0.0))
            .sum::<f64>()
            / (slices.len() as f64)
    });

    let excess_live_void = (mean_live_void - 0.58).max(0.0);
    let wall_dodge_term = 0.16 * clamp_f64(mean_dodge / 1.1, 0.0, 1.6);
    let live_void_exploit_term = 0.22 * clamp_f64(excess_live_void / 1.0, 0.0, 1.6);
    let exploit_gameyness_penalty = round4(clamp_f64(
        wall_dodge_term + live_void_exploit_term,
        0.0,
        0.45,
    ));

    let low_stakes_flatness_penalty = round4(
        if neg_dead_end == 0.0 && neg_mismatch == 0.0 && neg_void == 0.0 {
            0.36
        } else if neg_dead_end == 0.0 && neg_mismatch == 0.0 {
            0.25
        } else if neg_dead_end == 0.0 {
            0.12
        } else if neg_void == 0.0 && neg_mismatch == 0.0 {
            0.03
        } else {
            0.0
        },
    );

    DeductionAndTeachDiagnostics {
        negative_deduction_channels,
        deduction_magnitude_sum,
        prospect_loss_aversion_penalty: round4(clamp_f64(raw_loss_sting, 0.0, 0.85)),
        estimated_teach_minutes,
        mean_dead_end_dodge_rate_per_100_turns: mean_dodge,
        mean_live_goal_void_rate_per_100_turns: mean_live_void,
        exploit_gameyness_penalty,
        low_stakes_flatness_penalty,
        playmat_profile: compute_playmat_profile(ruleset),
    }
}

pub fn predict_bgg_player_count_poll(
    ruleset: &RulesetConfig,
    slices: &[PlayerCountTelemetrySlice],
) -> Vec<BggPlayerCountPollRow> {
    let is_choice_turn = ruleset.turn_order_mode == TurnOrderMode::ChoicePerTurn;
    let base_sec_per_turn = if is_choice_turn { 31.0 } else { 26.0 }
        + if ruleset.infinite_playmat { -1.5 } else { 0.0 };

    (2usize..=6usize)
        .map(|p_count| {
            let found = slices.iter().find(|s| s.player_count == p_count);
            let avg_turns = found.map_or(24.0 + (p_count as f64) * 2.5, |s| s.avg_turns);
            let sd_rate = found.map_or(0.02, |s| s.sudden_death_rate);
            let dl_rate = found.map_or(0.0, |s| s.deadlock_or_timeout_rate);
            let skill_wr = found.and_then(|s| s.skill_win_rate);

            let sec_per_turn = base_sec_per_turn + ((p_count.saturating_sub(3)) as f64) * 1.8;
            let estimated_minutes =
                clamp_f64((avg_turns * sec_per_turn * 1.25) / 60.0, 10.0, 120.0).round() as i32;
            let mean_wait_sec = (((p_count - 1) as f64) * sec_per_turn).round() as i32;

            let baseline_chance = 1.0 / (p_count as f64);
            let skill_lift = skill_wr.map_or_else(
                || clamp_f64(0.62 - 0.045 * ((p_count - 2) as f64), 0.25, 0.75),
                |wr| clamp_f64((wr - baseline_chance) / (1.0 - baseline_chance), 0.0, 1.0),
            );

            let downtime_penalty = clamp_f64((f64::from(mean_wait_sec) - 125.0) / 110.0, 0.0, 1.0);
            let duration_penalty =
                clamp_f64((f64::from(estimated_minutes) - 45.0) / 40.0, 0.0, 1.0);
            let sd_deadlock_penalty = clamp_f64(1.8 * sd_rate + 3.0 * dl_rate, 0.0, 1.0);
            let two_player_solitaire_tax = if p_count == 2 { 0.11 } else { 0.0 };
            let crowd_chaos_tax = if p_count >= 5 {
                0.12 * ((p_count - 4) as f64)
                    * if ruleset.command_controller == CommandController::ActivePlayer {
                        1.25
                    } else {
                        0.85
                    }
            } else {
                0.0
            };

            let quality = clamp_f64(
                0.78 + 0.22 * skill_lift
                    - 0.34 * downtime_penalty
                    - 0.24 * duration_penalty
                    - 0.48 * sd_deadlock_penalty
                    - two_player_solitaire_tax
                    - crowd_chaos_tax,
                0.04,
                0.96,
            );

            let pct_not_rec = round4(clamp_f64((1.0 - quality) * 100.0 * 0.92, 2.0, 92.0));
            let remaining = 100.0 - pct_not_rec;
            let best_share = clamp_f64(
                (quality - 0.42)
                    * 1.35
                    * if p_count == 3 || p_count == 4 {
                        1.12
                    } else {
                        0.85
                    },
                0.05,
                0.76,
            );
            let pct_best = round4(remaining * best_share);
            let pct_rec = round4((100.0 - pct_not_rec - pct_best).max(0.0));

            let approval = pct_best + pct_rec;
            let verdict = if pct_best >= 42.0 && approval >= 80.0 {
                "best"
            } else if approval >= 68.0 {
                "recommended"
            } else if approval >= 48.0 {
                "situational"
            } else {
                "not_recommended"
            };

            BggPlayerCountPollRow {
                p: p_count,
                min: estimated_minutes,
                wait_sec: mean_wait_sec,
                best: pct_best,
                rec: pct_rec,
                not_rec: pct_not_rec,
                verdict,
            }
        })
        .collect()
}

pub fn translate_telemetry_to_design_profile(
    permutation_id: &str,
    label: &str,
    ruleset: &RulesetConfig,
    slices: &[PlayerCountTelemetrySlice],
    diag: &DeductionAndTeachDiagnostics,
    poll: &[BggPlayerCountPollRow],
) -> GameDesignProfile {
    let default_slice = PlayerCountTelemetrySlice {
        player_count: 4,
        avg_turns: 34.0,
        dead_ends_per_game: 1.8,
        voids_per_game: 1.5,
        sudden_death_rate: 0.02,
        deadlock_or_timeout_rate: 0.0,
        mean_power_fizzle_rate: 0.08,
        skill_win_rate: None,
        negative_sting_turn_rate: None,
        dead_end_dodge_rate_per_100_turns: None,
        void_rate_when_goal_live_per_100_turns: None,
        scoring_turn_rate: None,
    };
    let slice_ref: &[PlayerCountTelemetrySlice] = if slices.is_empty() {
        std::slice::from_ref(&default_slice)
    } else {
        slices
    };
    let slice_4p = slice_ref
        .iter()
        .find(|s| s.player_count == 4)
        .or_else(|| slice_ref.iter().find(|s| s.player_count == 3))
        .unwrap_or(&default_slice);

    let inv_len = 1.0 / (slice_ref.len() as f64);
    let mean_turns: f64 = slice_ref.iter().map(|s| s.avg_turns).sum::<f64>() * inv_len;
    let mean_sd: f64 = slice_ref.iter().map(|s| s.sudden_death_rate).sum::<f64>() * inv_len;
    let mean_dl: f64 = slice_ref
        .iter()
        .map(|s| s.deadlock_or_timeout_rate)
        .sum::<f64>()
        * inv_len;
    let mean_fizzle: f64 = slice_ref
        .iter()
        .map(|s| s.mean_power_fizzle_rate)
        .sum::<f64>()
        * inv_len;
    let mean_hazards: f64 = slice_ref
        .iter()
        .map(|s| s.dead_ends_per_game + s.voids_per_game)
        .sum::<f64>()
        * inv_len;

    let mean_scoring_rate: f64 = slice_ref
        .iter()
        .map(|s| s.scoring_turn_rate.unwrap_or(0.45))
        .sum::<f64>()
        * inv_len;
    let dead_turn_excess = (0.55 - mean_scoring_rate).clamp(0.0, 0.35);

    let is_choice_turn = ruleset.turn_order_mode == TurnOrderMode::ChoicePerTurn;
    let seconds_per_turn = if is_choice_turn { 43.0 } else { 36.0 }
        + if ruleset.infinite_playmat { -2.0 } else { 0.0 };
    let play_time_minutes =
        clamp_f64((slice_4p.avg_turns * seconds_per_turn) / 60.0, 12.0, 120.0).round() as i32;
    let brisk_pacing = clamp_f64(
        1.0 - (f64::from(play_time_minutes) - 24.0).max(0.0) / 65.0 - 0.22 * dead_turn_excess,
        0.0,
        1.0,
    );

    let disabled_cnt = ruleset.disabled_powers_mask.count_ones() as usize;
    let active_power_count = 16usize.saturating_sub(disabled_cnt).max(4) as f64;
    let has_sanctuary = ruleset.know_how_mode == KnowHowMode::Sanctuary
        || ruleset.deviance_mode == DevianceMode::Sanctuary;

    let weight = clamp_f64(
        1.5 + 0.025 * active_power_count
            + if is_choice_turn { 0.14 } else { 0.0 }
            + 0.045 * (diag.negative_deduction_channels as f64)
            + 0.03 * (diag.estimated_teach_minutes - 5.4).max(0.0)
            + if ruleset.infinite_playmat { 0.03 } else { 0.0 },
        1.2,
        3.2,
    );

    let mut skill_sum = 0.0;
    let mut skill_cnt = 0usize;
    for s in slice_ref {
        if let Some(wr) = s.skill_win_rate {
            let baseline = 1.0 / (s.player_count.max(2) as f64);
            skill_sum += clamp_f64((wr - baseline) / (1.0 - baseline), 0.0, 1.0);
            skill_cnt += 1;
        }
    }
    let empirical_skill = if skill_cnt > 0 {
        skill_sum / (skill_cnt as f64)
    } else {
        0.56 + if is_choice_turn { 0.03 } else { 0.0 } + if has_sanctuary { 0.02 } else { 0.0 }
    };

    let luck_filter_bonus = match ruleset.luck_mode {
        LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 => 0.05,
        LuckMode::TopDeckPower => 0.02,
        LuckMode::DiscardAndDraw => 0.0,
    };

    let base_playmat_spatial = match diag.playmat_profile {
        "open_table" => 0.94,
        "pm9_balanced" | "pm6_taut" => 0.93,
        _ => 0.9,
    };
    let fresh_hex_spatial_bonus = match ruleset.fresh_hex_mode {
        FreshHexMode::OncePerTurn => 0.015,
        FreshHexMode::Off | FreshHexMode::ExcludeTurnStart => 0.0,
    };
    let playmat_spatial_score = clamp_f64(
        base_playmat_spatial
            + fresh_hex_spatial_bonus
            - 0.34 * diag.exploit_gameyness_penalty
            - 0.42 * diag.low_stakes_flatness_penalty,
        0.45,
        0.96,
    );
    let playmat_table_bonus = if ruleset.infinite_playmat { 0.03 } else { 0.0 };

    let full_ricochet_blind_void_penalty = if ruleset.hazard_move_mode == HazardMoveMode::Ricochet
        && (ruleset.void_points < 0 || ruleset.void_behavior != VoidBehavior::KeepGoal)
    {
        -0.018
    } else {
        0.0
    };
    let zero_point_wall_bounce_softness = if matches!(
        ruleset.hazard_move_mode,
        HazardMoveMode::RicochetWallsStopVoid | HazardMoveMode::Ricochet
    ) && ruleset.dead_end_penalty == 0
    {
        -0.025
    } else {
        0.0
    };
    let hazard_move_agency_delta =
        full_ricochet_blind_void_penalty + zero_point_wall_bounce_softness;
    let fresh_hex_agency_bonus = match ruleset.fresh_hex_mode {
        FreshHexMode::Off => 0.0,
        FreshHexMode::OncePerTurn => 0.02,
        FreshHexMode::ExcludeTurnStart => 0.01,
    };
    let goal_swap_agency_bonus = if ruleset.void_behavior == VoidBehavior::OptionalSwap {
        match ruleset.goal_swap_mode {
            GoalSwapMode::BlindTop => 0.0,
            GoalSwapMode::Draw2Pick1 => 0.03,
            GoalSwapMode::Crossroads3 => 0.035,
        }
    } else {
        0.0
    };

    let agency_control = clamp_f64(
        0.42 + 0.38 * empirical_skill
            + if is_choice_turn { 0.02 } else { 0.0 }
            + if has_sanctuary { 0.02 } else { 0.0 }
            + if ruleset.optional_power { 0.02 } else { 0.0 }
            + fresh_hex_agency_bonus
            + goal_swap_agency_bonus
            + luck_filter_bonus
            + hazard_move_agency_delta
            - 0.18 * dead_turn_excess
            - 0.35 * mean_sd
            - 0.25 * mean_fizzle
            - 0.16 * diag.prospect_loss_aversion_penalty
            - 0.36 * diag.exploit_gameyness_penalty
            - 0.38 * diag.low_stakes_flatness_penalty,
        0.1,
        0.98,
    );

    let mut sweet_max = 2usize;
    for row in poll {
        if row.verdict == "best" || row.verdict == "recommended" {
            sweet_max = sweet_max.max(row.p);
        }
    }

    let excess_live_void_ratio = clamp_f64(
        (diag.mean_live_goal_void_rate_per_100_turns - 0.58).max(0.0),
        0.0,
        1.6,
    );

    let unprinted_legibility_tax =
        if ruleset.know_how_mode == KnowHowMode::RemoveAndDraw {
            0.026
        } else {
            0.0
        } + if ruleset.hazard_move_mode == HazardMoveMode::RicochetWallsStopVoid {
            0.012
        } else {
            0.0
        };
    let unprinted_hesitation_tax = if ruleset.know_how_mode == KnowHowMode::RemoveAndDraw {
        0.012
    } else {
        0.0
    };

    let goal_swap_ap_tax = if ruleset.void_behavior == VoidBehavior::OptionalSwap
        && ruleset.goal_swap_mode == GoalSwapMode::Crossroads3
    {
        0.04
    } else {
        0.0
    };

    let stall_ap_lockout_risk = clamp_f64(
        0.04 + 0.55 * mean_dl
            + 0.38 * mean_sd
            + 0.28 * clamp_f64((mean_turns - 38.0) / 26.0, 0.0, 1.0)
            + 0.32 * diag.prospect_loss_aversion_penalty
            + 0.05
                * f64::from((diag.deduction_magnitude_sum - 1).max(0))
                * clamp_f64(mean_hazards / 6.0, 0.0, 1.0)
            + 0.07 * (5usize.saturating_sub(sweet_max) as f64)
            + 0.14 * excess_live_void_ratio
            + 0.15 * dead_turn_excess
            + goal_swap_ap_tax
            + unprinted_hesitation_tax,
        0.02,
        0.95,
    );

    let is_disabled = |p: Power| (ruleset.disabled_powers_mask & (1u16 << p.index())) != 0;
    let command_sharpness = if is_disabled(Power::Command) {
        0.0
    } else if ruleset.command_mode == CommandMode::PositionalOnly {
        0.14
    } else if ruleset.command_mode == CommandMode::HijackScore {
        0.22
    } else if ruleset.command_controller == CommandController::ActivePlayer {
        0.28
    } else {
        0.2
    };
    let theft_sharpness = if is_disabled(Power::Charm) { 0.0 } else { 0.12 }
        + if is_disabled(Power::Lust) { 0.0 } else { 0.08 }
        + if ruleset.deviance_mode == DevianceMode::Sanctuary || is_disabled(Power::Deviance) {
            0.0
        } else {
            0.08
        };
    let scope_factor = match ruleset.board_modify_scope {
        BoardModifyScope::AdjacentToSelf => 0.72,
        BoardModifyScope::AdjacentToAnyPlayer => 0.86,
        BoardModifyScope::AnyBoard => 1.0,
    };
    let cooldown_damping = if ruleset.sabotage_cooldown_turns > 0 {
        0.84
    } else {
        1.0
    };
    let wall_trap_teeth = if diag.low_stakes_flatness_penalty >= 0.3 {
        0.56
    } else if diag.low_stakes_flatness_penalty >= 0.2 {
        0.68
    } else if diag.low_stakes_flatness_penalty >= 0.1 {
        0.86
    } else {
        1.0
    };

    let direct_conflict_teeth = clamp_f64(
        (0.24 + command_sharpness + theft_sharpness)
            * scope_factor
            * cooldown_damping
            * wall_trap_teeth,
        0.1,
        0.95,
    );

    let peaceful_cozy_signal = round4(clamp_f64(
        0.08 + 1.55 * diag.low_stakes_flatness_penalty,
        0.08,
        0.72,
    ));

    let full_ricochet_chaos_tax = if ruleset.hazard_move_mode == HazardMoveMode::Ricochet
        && (ruleset.void_points < 0 || ruleset.void_behavior != VoidBehavior::KeepGoal)
    {
        0.022
    } else {
        0.0
    };

    let command_chaos_tax = if is_disabled(Power::Command) {
        0.0
    } else if ruleset.command_mode == CommandMode::HijackScore {
        0.015
    } else if ruleset.command_controller == CommandController::ActivePlayer
        && ruleset.command_mode == CommandMode::Canonical
    {
        0.02 * f64::from(ruleset.command_steps.saturating_sub(2))
    } else {
        0.0
    };
    let top_deck_chaos_tax = if ruleset.luck_mode == LuckMode::TopDeckPower {
        0.025
    } else {
        0.0
    };
    let goal_swap_chaos_delta = if ruleset.void_behavior == VoidBehavior::OptionalSwap {
        match ruleset.goal_swap_mode {
            GoalSwapMode::BlindTop => 0.0,
            GoalSwapMode::Draw2Pick1 => -0.015,
            GoalSwapMode::Crossroads3 => -0.02,
        }
    } else {
        0.0
    };

    let arbitrary_chaos_risk = clamp_f64(
        0.08 + 0.32 * mean_sd
            + 0.22 * diag.prospect_loss_aversion_penalty
            + 0.32 * diag.exploit_gameyness_penalty
            + if has_sanctuary { 0.0 } else { 0.02 }
            + command_chaos_tax
            + top_deck_chaos_tax
            + goal_swap_chaos_delta
            + full_ricochet_chaos_tax
            - luck_filter_bonus,
        0.03,
        0.85,
    );

    let luck_combo_bonus = if ruleset.luck_mode == LuckMode::TopDeckPower {
        0.03
    } else {
        0.0
    };

    GameDesignProfile {
        id: permutation_id.to_owned(),
        name: label.to_owned(),
        weight: round4(weight),
        play_time_minutes,
        true_sweet_spot_max_players: sweet_max,
        brisk_pacing: round4(brisk_pacing),
        living_spatial_map: round4(playmat_spatial_score),
        multi_use_card_combo: round4(clamp_f64(
            0.72 + 0.012 * active_power_count + luck_combo_bonus,
            0.4,
            0.95,
        )),
        direct_conflict_teeth: round4(direct_conflict_teeth),
        peaceful_cozy_signal,
        agency_control: round4(agency_control),
        arbitrary_chaos_risk: round4(arbitrary_chaos_risk),
        stall_ap_lockout_risk: round4(stall_ap_lockout_risk),
        craft_visual_presence: round4(clamp_f64(0.9 + playmat_table_bonus, 0.0, 0.98)),
        ergonomic_legibility: round4(clamp_f64(
            0.91 + playmat_table_bonus * 0.5 - unprinted_legibility_tax,
            0.0,
            0.98,
        )),
        flimsy_micro_filler_signal: 0.0,
        sterile_nameless_abstract: 0.0,
        character_satire_warmth: 0.84,
        fomo_withheld_risk: 0.0,
        honest_expectation_framing: 0.94,
    }
}

fn score_cohort_system1(
    cohort_id: &str,
    p: &GameDesignProfile,
) -> (f64, Vec<TriggeredBounceGate>, f64, f64) {
    let w = p.weight;
    let mut triggered: Vec<TriggeredBounceGate> = Vec::new();
    let mut u = 6.02
        + 0.5 * p.craft_visual_presence
        + 0.48 * p.agency_control
        + 0.18 * p.ergonomic_legibility
        - 0.65 * p.stall_ap_lockout_risk
        - 0.9 * p.fomo_withheld_risk
        - 0.5 * p.arbitrary_chaos_risk;
    let mut top_pull = 0.35 + 0.25 * p.craft_visual_presence;
    let self_select_out;

    match cohort_id {
        "C1_combinatorial_power_tacticians" => {
            u += 0.8 * p.multi_use_card_combo
                + 0.3 * p.direct_conflict_teeth
                + 0.32 * clamp_f64((w - 1.6) / 1.2, 0.0, 1.0)
                - 0.35 * p.peaceful_cozy_signal;
            top_pull += 0.32 * p.multi_use_card_combo + 0.14 * p.agency_control
                - 0.25 * p.peaceful_cozy_signal
                - 0.2 * p.fomo_withheld_risk;
            if p.agency_control < 0.52 {
                u -= 2.0 * (0.52 - p.agency_control);
                triggered.push(TriggeredBounceGate {
                    reason: "Insufficient player agency over card/board outcomes (<0.52 agencyControl)",
                });
            }
            if w < 1.5 && p.multi_use_card_combo < 0.6 {
                u -= 0.7 * (1.5 - w);
                triggered.push(TriggeredBounceGate {
                    reason: "Too light (<1.50W) without deep multi-use card tension",
                });
            }
            if p.fomo_withheld_risk > 0.35 {
                triggered.push(TriggeredBounceGate {
                    reason: "Withheld procedural content undermines symmetric tactical competition",
                });
            }
            self_select_out = clamp_f64(
                0.15 + 0.5 * p.peaceful_cozy_signal - 0.25 * p.multi_use_card_combo,
                0.04,
                0.85,
            );
        }
        "C2_spatial_mischief_racers" => {
            u += 0.45 * p.direct_conflict_teeth
                + 0.32 * p.living_spatial_map
                + 0.32 * p.multi_use_card_combo
                + 0.22 * p.brisk_pacing
                + 0.18 * p.character_satire_warmth
                - 0.52 * p.peaceful_cozy_signal;
            top_pull += 0.22 * p.living_spatial_map
                + 0.2 * p.direct_conflict_teeth
                + 0.15 * p.character_satire_warmth
                - 0.3 * p.peaceful_cozy_signal;
            if w > 2.55 && p.stall_ap_lockout_risk > 0.45 {
                u -= 0.9 * p.stall_ap_lockout_risk;
                triggered.push(TriggeredBounceGate {
                    reason: "Heavy (>2.55W) megaturn AP or elimination stall kills 4–6P table momentum",
                });
            }
            if p.peaceful_cozy_signal > 0.65 && p.direct_conflict_teeth < 0.2 {
                u -= 0.5;
                triggered.push(TriggeredBounceGate {
                    reason: "Zero-conflict parallel puzzle triggers multiplayer-solitaire boredom",
                });
            }
            if p.ergonomic_legibility < 0.48 {
                u -= 0.85 * (0.48 - p.ergonomic_legibility);
                triggered.push(TriggeredBounceGate {
                    reason: "Low table legibility slows brisk multi-player banter and route reading",
                });
            }
            self_select_out = clamp_f64(
                0.12 + 0.55 * p.peaceful_cozy_signal - 0.2 * p.direct_conflict_teeth,
                0.03,
                0.85,
            );
        }
        "C4_design_spatial_strategists" => {
            u += 0.5 * p.craft_visual_presence
                + 0.25 * p.peaceful_cozy_signal
                + 0.2 * clamp_f64((w - 1.55) / 1.0, 0.0, 1.0)
                - 0.28 * p.direct_conflict_teeth;
            top_pull += 0.32 * p.craft_visual_presence + 0.15 * p.ergonomic_legibility
                - 0.3 * p.flimsy_micro_filler_signal
                - 0.25 * p.arbitrary_chaos_risk;
            if p.flimsy_micro_filler_signal > 0.5 {
                u -= 0.72;
                triggered.push(TriggeredBounceGate {
                    reason: "Reads as a slight card-only micro-filler lacking spatial table presence",
                });
            }
            if p.craft_visual_presence < 0.45 {
                u -= 0.8 * (0.45 - p.craft_visual_presence);
                triggered.push(TriggeredBounceGate {
                    reason: "Visual craft falls below gallery/modernist table-presence bar",
                });
            }
            if p.ergonomic_legibility < 0.55 {
                u -= 1.15 * (0.55 - p.ergonomic_legibility);
                triggered.push(TriggeredBounceGate {
                    reason: "60-degree orientation or uncoded 16-color legibility friction across seats",
                });
            }
            if p.arbitrary_chaos_risk > 0.35 {
                u -= 1.15 * (p.arbitrary_chaos_risk - 0.35);
                triggered.push(TriggeredBounceGate {
                    reason: "Slapstick randomness undermines clean spatial planning",
                });
            }
            self_select_out = clamp_f64(
                0.18 + 0.45 * (1.0 - p.craft_visual_presence) + 0.25 * p.arbitrary_chaos_risk,
                0.05,
                0.88,
            );
        }
        "C3_theme_seeking_card_comboists" => {
            u += 0.42 * p.multi_use_card_combo
                + 0.32 * p.character_satire_warmth
                + 0.18 * p.brisk_pacing;
            top_pull += 0.28 * p.character_satire_warmth + 0.22 * p.multi_use_card_combo
                - 0.45 * p.sterile_nameless_abstract;
            if p.sterile_nameless_abstract > 0.5 {
                u -= 1.15;
                triggered.push(TriggeredBounceGate {
                    reason: "Cold nameless lines-on-hexes presentation triggers dry-abstract bounce (47% empirical rate)",
                });
            } else if p.craft_visual_presence > 0.65
                && p.character_satire_warmth < 0.18
                && p.multi_use_card_combo < 0.3
            {
                u -= 0.6;
                triggered.push(TriggeredBounceGate {
                    reason: "Respects visual polish but lacks character hooks or card-combo verbs",
                });
            }
            self_select_out = clamp_f64(
                0.14 + 0.6 * p.sterile_nameless_abstract - 0.2 * p.character_satire_warmth,
                0.04,
                0.9,
            );
        }
        "C5_chaos_allergic_euro_purists" => {
            u += 0.42 * p.craft_visual_presence
                + 0.35 * p.peaceful_cozy_signal
                + 0.22 * p.agency_control
                - 0.62 * p.direct_conflict_teeth
                - 0.38 * p.living_spatial_map;
            if p.character_satire_warmth > 0.45
                && (p.arbitrary_chaos_risk > 0.2 || p.direct_conflict_teeth > 0.35)
            {
                u -= 1.8 * p.character_satire_warmth;
                triggered.push(TriggeredBounceGate {
                    reason: "Rejects satirical take-that and uncontrollable map mutation",
                });
            }
            if p.fomo_withheld_risk > 0.15 {
                u -= 1.05;
                triggered.push(TriggeredBounceGate {
                    reason: "Categorically rejects procedural/unique-box distribution models",
                });
            }
            let interactive_sharpness = p.direct_conflict_teeth.max(0.7 * p.living_spatial_map);
            self_select_out = clamp_f64(
                0.15 + 0.78 * interactive_sharpness * p.honest_expectation_framing
                    - 0.35 * p.peaceful_cozy_signal,
                0.05,
                0.94,
            );
            top_pull = clamp_f64(
                0.45 * p.craft_visual_presence + 0.35 * p.peaceful_cozy_signal
                    - 0.55 * interactive_sharpness * p.honest_expectation_framing,
                0.03,
                0.9,
            );
        }
        _ => {
            // C6_cozy_gateway_tile_layers
            u += 0.52 * p.peaceful_cozy_signal
                + 0.38 * p.brisk_pacing
                + 0.22 * p.craft_visual_presence
                - 0.52 * p.direct_conflict_teeth
                - 0.48 * p.multi_use_card_combo;
            if w > 2.05 {
                u -= 1.2 * (w - 2.05);
                triggered.push(TriggeredBounceGate {
                    reason: "Overwhelmed by >2.05W multi-power card lexicon and chaining rules",
                });
            }
            if p.direct_conflict_teeth > 0.4 {
                u -= 0.65 * (p.direct_conflict_teeth - 0.4);
                triggered.push(TriggeredBounceGate {
                    reason: "Aggressive route sabotage alienates casual/family gateway players",
                });
            }
            let complexity_or_conflict =
                clamp_f64((w - 1.75) / 0.9, 0.0, 1.0).max(p.direct_conflict_teeth);
            self_select_out = clamp_f64(
                0.12 + 0.8 * complexity_or_conflict * p.honest_expectation_framing
                    - 0.35 * p.peaceful_cozy_signal,
                0.04,
                0.95,
            );
            top_pull = clamp_f64(
                0.45 * p.peaceful_cozy_signal + 0.3 * p.brisk_pacing
                    - 0.55 * complexity_or_conflict * p.honest_expectation_framing,
                0.03,
                0.9,
            );
        }
    }

    (
        clamp_f64(u, 2.0, 9.2),
        triggered,
        round4(clamp_f64(top_pull, 0.03, 0.95)),
        round4(self_select_out),
    )
}

fn build_critique_response(
    profile: &GameDesignProfile,
    structural_rating: f64,
    primary_gate: Option<&TriggeredBounceGate>,
) -> String {
    if structural_rating >= 7.75 {
        format!(
            "Enthusiastic standout hit and instant buy: {} nails sharp interactive decisions, clean design craft, and endlessly replayable agency in {} minutes—something our group will gladly play dozens of times.",
            profile.name, profile.play_time_minutes
        )
    } else if structural_rating >= 7.05 {
        if let Some(g) = primary_gate {
            format!(
                "Solid keeper that I recommend: {} clicks together with brisk flow and engaging tactical choices, even if {} requires a quick table adjustment.",
                profile.name,
                g.reason.to_lowercase()
            )
        } else {
            format!(
                "Strong recommendation and solid keeper: {} delivers sharp interactive decisions, readable board state, and satisfying momentum that fits our game night well.",
                profile.name
            )
        }
    } else if structural_rating >= 6.2 {
        let suffix =
            primary_gate.map_or_else(String::new, |g| format!(" ({})", g.reason.to_lowercase()));
        format!(
            "Mixed and conditional situational filler: {} has some clever ideas, though caveats and table friction{} keep me on the fence.",
            profile.name, suffix
        )
    } else if structural_rating >= 5.25 {
        let reason = primary_gate.map_or("clunky friction and weak decisions", |g| g.reason);
        format!(
            "Disappointing lukewarm miss: {} mean the gimmick wears off fast, and I lean against bringing {} back given better alternatives.",
            reason, profile.name
        )
    } else {
        let reason = primary_gate.map_or("major dealbreakers ruin the session", |g| g.reason);
        format!(
            "Complete bounce and hard pass: {reason}—feels arbitrary, tedious, or soulless for our group, heading straight to the trade pile."
        )
    }
}

fn aggregate_metrics(
    items: &[CohortEvalSummary],
    weight_fn: impl Fn(&CohortEvalSummary) -> f64,
) -> AggregateAudienceMetrics {
    let mut w_sum = 0.0;
    let mut r_sum = 0.0;
    let mut c_sum = 0.0;
    for item in items {
        let w = weight_fn(item);
        w_sum += w;
        r_sum += w * item.expected_bgg_rating;
        c_sum += w * item.predicted_churn_rate;
    }
    let denom = if w_sum > 0.0 { w_sum } else { 1.0 };
    AggregateAudienceMetrics {
        expected_bgg_rating: round4(r_sum / denom),
        predicted_churn_rate: round4(c_sum / denom),
    }
}

pub struct AudienceInput<'a> {
    pub permutation_id: &'a str,
    pub label: &'a str,
    pub ruleset: &'a RulesetConfig,
    pub slices: &'a [PlayerCountTelemetrySlice],
}

pub fn evaluate_single_permutation(
    input: &AudienceInput<'_>,
    deck: &AvatarCohortDeck,
) -> RankedAudienceResult {
    let diag = compute_deduction_and_teach_diagnostics(input.ruleset, input.slices);
    let poll = predict_bgg_player_count_poll(input.ruleset, input.slices);
    let best_counts: Vec<String> = poll
        .iter()
        .filter(|p| p.verdict == "best")
        .map(|p| format!("{}P", p.p))
        .collect();
    let rec_counts: Vec<String> = poll
        .iter()
        .filter(|p| p.verdict == "best" || p.verdict == "recommended")
        .map(|p| format!("{}P", p.p))
        .collect();
    let best_part = if best_counts.is_empty() {
        rec_counts
            .first()
            .cloned()
            .unwrap_or_else(|| "3P".to_owned())
    } else {
        best_counts.join("/")
    };
    let rec_part = if rec_counts.is_empty() {
        "2P–4P".to_owned()
    } else {
        rec_counts.join("–")
    };
    let best_at = format!("Best: {best_part} · Rec: {rec_part}");

    let profile = translate_telemetry_to_design_profile(
        input.permutation_id,
        input.label,
        input.ruleset,
        input.slices,
        &diag,
        &poll,
    );

    let s1_rows: Vec<_> = deck
        .cohorts
        .iter()
        .map(|card| {
            let (sr, gates, pull, self_out) = score_cohort_system1(&card.cohort_id, &profile);
            let active_adoption = (1.0 - self_out) * (0.45 + 0.55 * pull);
            (card, sr, gates, pull, card.weight * active_adoption)
        })
        .collect();
    let total_buyer_w: f64 = s1_rows.iter().map(|x| x.4).sum();

    let cohort_results: Vec<CohortEvalSummary> = s1_rows
        .into_iter()
        .map(|(card, sr, gates, pull, buyer_w)| {
            let critique = build_critique_response(&profile, sr, gates.first());
            let ssr_pmf = compute_ssr_pmf(&critique);
            let ssr_expected: f64 = ORDINAL_BGG_CENTERS
                .iter()
                .zip(ssr_pmf.iter())
                .map(|(c, p)| c * p)
                .sum();
            let expected_bgg = round4(clamp_f64(0.92 * sr + 0.08 * ssr_expected, 2.0, 9.2));
            let pct_bounce = round4(clamp_f64(
                (1.0 / (1.0 + (1.45 * (expected_bgg - 5.55)).exp())) * 100.0,
                0.5,
                95.0,
            ));
            let pct_delight = round4(clamp_f64(
                (1.0 / (1.0 + (-1.55 * (expected_bgg - 7.45)).exp())) * 100.0,
                0.5,
                95.0,
            ));
            let ambush_mismatch = (1.0 - profile.honest_expectation_framing) * (pct_bounce / 100.0);
            let predicted_churn = round4(clamp_f64(
                0.004
                    + 0.065 * (pct_bounce / 100.0)
                    + 0.028 * profile.stall_ap_lockout_risk
                    + 0.03 * profile.fomo_withheld_risk
                    + 0.025 * ambush_mismatch,
                0.003,
                0.12,
            ));
            CohortEvalSummary {
                cohort_id: card.cohort_id.clone(),
                market_role: card.market_role.clone(),
                cohort_weight: card.weight,
                realized_buyer_share_weight: round4(if total_buyer_w > 0.0 {
                    buyer_w / total_buyer_w
                } else {
                    card.weight
                }),
                top_of_funnel_pull: pull,
                expected_bgg_rating: expected_bgg,
                pct_delight_8_plus: pct_delight,
                pct_bounce_5_minus: pct_bounce,
                predicted_churn_rate: predicted_churn,
                triggered_gates: gates,
            }
        })
        .collect();

    let core = aggregate_metrics(&cohort_results, |r| {
        if r.market_role == "core_target" {
            r.cohort_weight
        } else {
            0.0
        }
    });
    let addr = aggregate_metrics(&cohort_results, |r| {
        if r.market_role == "anti_avatar_guardrail" {
            0.0
        } else {
            r.cohort_weight
        }
    });
    let buyer = aggregate_metrics(&cohort_results, |r| r.realized_buyer_share_weight);

    let rating_of = |cid: &str| -> f64 {
        cohort_results
            .iter()
            .find(|c| c.cohort_id == cid)
            .map_or(6.5, |c| c.expected_bgg_rating)
    };
    let poll_approval = |cnt: usize| -> f64 {
        poll.iter()
            .find(|p| p.p == cnt)
            .map_or(0.65, |p| (p.best + p.rec) / 100.0)
    };

    let strategy_24p = round4(
        (0.42 * rating_of("C1_combinatorial_power_tacticians")
            + 0.58 * rating_of("C4_design_spatial_strategists"))
            * (0.75 + 0.25 * ((poll_approval(2) + poll_approval(3) + poll_approval(4)) / 3.0)),
    );
    let social_46p = round4(
        (0.52 * rating_of("C2_spatial_mischief_racers")
            + 0.48 * rating_of("C3_theme_seeking_card_comboists"))
            * (0.7 + 0.3 * ((poll_approval(4) + poll_approval(5) + 0.5 * poll_approval(6)) / 2.5)),
    );
    let coalition = round4(
        0.35 * core.expected_bgg_rating
            + 0.35 * addr.expected_bgg_rating
            + 0.3 * buyer.expected_bgg_rating
            - 4.0 * buyer.predicted_churn_rate,
    );

    let mut frictions: Vec<String> = Vec::new();
    if diag.prospect_loss_aversion_penalty >= 0.16 {
        frictions.push(format!(
            "[LossAversion] Negative deductions (-{} across {} channels) add +{:.2} prospect-loss sting",
            diag.deduction_magnitude_sum,
            diag.negative_deduction_channels,
            diag.prospect_loss_aversion_penalty
        ));
    }
    if diag.estimated_teach_minutes > 6.2 {
        frictions.push(format!(
            "[TeachTax] ~{:.1}m teach overhead approaches C2/C3 5-minute weeknight threshold",
            diag.estimated_teach_minutes
        ));
    }
    if diag.mean_dead_end_dodge_rate_per_100_turns >= 0.35 {
        frictions.push(format!(
            "[WallRamExploit] {:.2} intentional dead-end dodges/100t breaks maze spatial verisimilitude for C3/C4",
            diag.mean_dead_end_dodge_rate_per_100_turns
        ));
    }
    if diag.mean_live_goal_void_rate_per_100_turns >= 0.95 {
        frictions.push(format!(
            "[VoidCycleExploit] {:.2} live-goal voids/100t signals gamey 0-pt void suicide cycling to C1/C4",
            diag.mean_live_goal_void_rate_per_100_turns
        ));
    }
    if diag.low_stakes_flatness_penalty >= 0.2 {
        frictions.push(format!(
            "[ToothlessWalls] 0-pt maze walls eliminate corridor-trapping stakes (+{:.2} flatness penalty), deflating C1/C2/C4 spatial tension",
            diag.low_stakes_flatness_penalty
        ));
    }
    for cr in &cohort_results {
        if cr.market_role == "anti_avatar_guardrail" {
            continue;
        }
        let prefix = &cr.cohort_id[..cr.cohort_id.len().min(2)];
        for g in &cr.triggered_gates {
            frictions.push(format!("[{prefix}] {}", g.reason));
        }
    }

    let cohorts = cohort_results
        .into_iter()
        .map(|c| (c.cohort_id, c.expected_bgg_rating, c.predicted_churn_rate))
        .collect();
    let poll_rounded = poll
        .into_iter()
        .map(|row| BggPlayerCountPollRow {
            best: round1(row.best),
            rec: round1(row.rec),
            not_rec: round1(row.not_rec),
            ..row
        })
        .collect();

    RankedAudienceResult {
        permutation_id: input.permutation_id.to_owned(),
        coalition,
        core_bgg: core.expected_bgg_rating,
        addr_bgg: addr.expected_bgg_rating,
        buyer_bgg: buyer.expected_bgg_rating,
        churn_pct: buyer.predicted_churn_rate * 100.0,
        strategy_24p,
        social_46p,
        loss_aversion: diag.prospect_loss_aversion_penalty,
        teach_min: diag.estimated_teach_minutes,
        weight: profile.weight,
        play_time_min: profile.play_time_minutes,
        sweet_max_p: profile.true_sweet_spot_max_players,
        best_at,
        pareto_audience: false,
        frictions,
        cohorts,
        poll: poll_rounded,
    }
}

/// Parallel evaluation + exact 4-objective audience Pareto dominance check.
pub fn rank_permutations_on_audience_pareto_frontier(
    inputs: &[AudienceInput<'_>],
    deck: &AvatarCohortDeck,
) -> Vec<RankedAudienceResult> {
    let mut evaluated: Vec<RankedAudienceResult> = inputs
        .par_iter()
        .map(|inp| evaluate_single_permutation(inp, deck))
        .collect();

    let pareto_flags: Vec<bool> = (0..evaluated.len())
        .into_par_iter()
        .map(|idx| {
            let c = &evaluated[idx];
            let dominated = evaluated.iter().enumerate().any(|(jdx, o)| {
                if idx == jdx {
                    return false;
                }
                let ge_all = o.core_bgg >= c.core_bgg
                    && o.addr_bgg >= c.addr_bgg
                    && o.buyer_bgg >= c.buyer_bgg
                    && o.churn_pct <= c.churn_pct;
                let gt_one = o.core_bgg > c.core_bgg
                    || o.addr_bgg > c.addr_bgg
                    || o.buyer_bgg > c.buyer_bgg
                    || o.churn_pct < c.churn_pct;
                ge_all && gt_one
            });
            !dominated
        })
        .collect();

    for (item, is_p) in evaluated.iter_mut().zip(pareto_flags) {
        item.pareto_audience = is_p;
    }
    evaluated.sort_by(|a, b| b.coalition.total_cmp(&a.coalition));
    evaluated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v10_audience_recalibration_removes_hardcoded_sanctuary_distortion_and_rewards_scoring_turns() {
        let deck = AvatarCohortDeck {
            cohorts: vec![
                AvatarCohortCard {
                    cohort_id: "C1_combinatorial_power_tacticians".into(),
                    market_role: "core_target".into(),
                    weight: 0.28,
                },
                AvatarCohortCard {
                    cohort_id: "C2_spatial_mischief_racers".into(),
                    market_role: "core_target".into(),
                    weight: 0.28,
                },
                AvatarCohortCard {
                    cohort_id: "C3_theme_seeking_card_comboists".into(),
                    market_role: "secondary_addressable".into(),
                    weight: 0.22,
                },
                AvatarCohortCard {
                    cohort_id: "C4_design_spatial_strategists".into(),
                    market_role: "secondary_addressable".into(),
                    weight: 0.22,
                },
            ],
        };
        let mk_slices = |scoring_rate: f64| -> Vec<PlayerCountTelemetrySlice> {
            (2..=6)
                .map(|p| PlayerCountTelemetrySlice {
                    player_count: p,
                    avg_turns: 40.0,
                    dead_ends_per_game: 1.5,
                    voids_per_game: 2.0,
                    sudden_death_rate: 0.02,
                    deadlock_or_timeout_rate: 0.0,
                    mean_power_fizzle_rate: 0.02,
                    skill_win_rate: Some(1.0 / (p as f64) + (1.0 - 1.0 / (p as f64)) * 0.60),
                    negative_sting_turn_rate: Some(0.08),
                    dead_end_dodge_rate_per_100_turns: Some(0.1),
                    void_rate_when_goal_live_per_100_turns: Some(0.5),
                    scoring_turn_rate: Some(scoring_rate),
                })
                .collect()
        };

        let mut base = RulesetConfig::canonical();
        base.match_points = 3;
        base.mismatch_points = 0;
        base.dead_end_penalty = -1;
        base.void_points = -1;
        base.void_behavior = VoidBehavior::OptionalSwap;
        base.turn_order_mode = TurnOrderMode::PlayThenMove;

        let mut with_sanc = base.clone();
        with_sanc.know_how_mode = KnowHowMode::Sanctuary;

        let mut with_hijack = base.clone();
        with_hijack.command_mode = CommandMode::HijackScore;
        with_hijack.command_steps = 3;

        let mut with_opt = base.clone();
        with_opt.optional_power = true;

        let sl_low = mk_slices(0.38);
        let sl_high = mk_slices(0.58);

        let r_base_low = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "base-low",
                label: "base-low",
                ruleset: &base,
                slices: &sl_low,
            },
            &deck,
        );
        let r_base_high = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "base-high",
                label: "base-high",
                ruleset: &base,
                slices: &sl_high,
            },
            &deck,
        );
        let r_sanc = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "sanc",
                label: "sanc",
                ruleset: &with_sanc,
                slices: &sl_low,
            },
            &deck,
        );
        let r_hijack = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "hijack",
                label: "hijack",
                ruleset: &with_hijack,
                slices: &sl_low,
            },
            &deck,
        );
        let r_opt = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "opt",
                label: "opt",
                ruleset: &with_opt,
                slices: &sl_low,
            },
            &deck,
        );

        // 1. Cutting dead turns (38% -> 58% scoring turns) meaningfully lifts BGG coalition
        assert!(
            r_base_high.coalition > r_base_low.coalition + 0.025,
            "higher scoring_turn_rate should lift BGG: high={} vs low={}",
            r_base_high.coalition,
            r_base_low.coalition
        );
        // 2. Sanctuary hardcoded flag bonus is now modest (< 0.04 BGG instead of old +0.097 distortion)
        assert!(
            (r_sanc.coalition - r_base_low.coalition).abs() < 0.04,
            "Sanctuary hardcoded BGG distortion too large: {} vs {}",
            r_sanc.coalition,
            r_base_low.coalition
        );
        // 3. Hijack Command has strictly lower prospect-loss-aversion than Canon5
        assert!(
            r_hijack.loss_aversion < r_base_low.loss_aversion,
            "Hijack should lower loss aversion: {} vs {}",
            r_hijack.loss_aversion,
            r_base_low.loss_aversion
        );
        // 4. Optional powers reduce teach time
        assert!(
            r_opt.teach_min < r_base_low.teach_min,
            "optional_power should lower teach time: {} vs {}",
            r_opt.teach_min,
            r_base_low.teach_min
        );
    }
}
