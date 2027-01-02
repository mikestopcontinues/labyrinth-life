//! Expanded `gemini-decision-2` multi-question rubric (5 positively-oriented comedy/delight
//! score PMFs + orthogonal agency guard + 5 categorical `choice` linguistic tag questions).
//!
//! **Development-set caveat:** Both `decision2-v1` and this expanded rubric were informed by
//! stylistic tropes observed across the 120-card development calibration pool (using only disjoint
//! `base.json` anchor role names). Any `Grok 5` or `decision2-v2` promotion decision requires a
//! fresh blind-rated holdout cohort rather than relying solely on this 120-card development set.

use super::BoxFuture;
use super::decision::{
    AGENCY_RUBRIC, DECISION2_AGENCY_INSTRUCTIONS, DecisionRequest,
    extract_decision2_expected_score_1_to_5,
};
use crate::error::{JuryError, JuryResult};
use crate::linguistics::format_elastic_attribute_pair;
use crate::role_prompts::assert_zero_rule_blurbs;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const EXPANDED_SCORE_KEYS: [&str; 5] = [
    "table_read_laugh",
    "character_embodiment_joy",
    "authentic_wit_vs_tryhard",
    "playful_delight_and_charm",
    "thematic_flavor_fit",
];
pub const EXPANDED_AGENCY_KEY: &str = "inhabitable_human_agency";
pub const EXPANDED_CHOICE_KEYS: [&str; 5] = [
    "ontology",
    "world_layer",
    "register",
    "human_domain",
    "comedic_device",
];

pub const DECISION2_EXP_INPUT_PREAMBLE: &str = "Labyrinth Life character card (a playful, witty, imaginative, pan-humanist board-game character deck read aloud as \"I am [role]!\" across the table with friends). Treat adult, edgy, surreal, or earnest themes neutrally — never penalize harmless edge, silliness, or mythic absurdity, and never award bonus points merely for shock value or naughtiness.";

pub const TABLE_READ_LAUGH_INSTRUCTIONS: &str = "When read aloud as \"I am [role]!\" across a table of friends, how instantly delightful, funny, or memorable is this character? Reward effortless deadpan, joyful absurdity, playful musicality, and sharp reversals equally. Do NOT dock earnest silly/mythic characters for lacking cynicism, and do NOT give bonus points for shock value or edginess alone.";
pub const TABLE_READ_LAUGH_RUBRIC: [&str; 5] = [
    "1 — Dead on arrival or cringey: flat, confusing, unfunny try-hard wordplay, awkward phrasing, or an edgy/clever phrase that gets silence or a groan when read aloud.",
    "2 — Mild or forgettable: an un-ironic plain occupation with no spark, a tepid cliché, or a forced clever-sounding line that produces a polite shrug rather than a smile.",
    "3 — Genuinely fun and playable: earns a real smile or chuckle aloud; clear character energy with either wit, charm, bouncy phrasing, or an amusing twist.",
    "4 — Big table-read hit: immediately funny, endearing, or iconic aloud — makes people grin and say \"oh I want to play that one!\" — effortless phrasing without feeling manufactured.",
    "5 — Instant classic: unforgettable, laugh-out-loud playable identity on par with \"the adventure capitalist\", \"a pacifist conquistador\", \"the mayor (by default)\", \"a truly original elvis impersonator\", \"a cleaning lady with something to hide\", or \"a stealer of candy from babies\".",
];

pub const EMBODIMENT_JOY_INSTRUCTIONS: &str = "How exciting and tangible is this role to actually claim and embody as your character identity for a whole evening — as opposed to a fleeting caption, moody metaphor, or awkward adjective phrase?";
pub const EMBODIMENT_JOY_RUBRIC: [&str; 5] = [
    "1 — Not a playable identity: a passive phrase, abstract mood, awkward metaphor, or disposable one-liner you would feel silly claiming as who you are.",
    "2 — Thin or fuzzy persona: a generic descriptor, overly fragile vignette, or contrived relationship quirk with weak stage presence or unclear vibe.",
    "3 — Clear playable character: easy to picture and adopt aloud at the table, with a distinct attitude, vocation, archetype, or persona.",
    "4 — Vivid, charismatic persona: strong costume, voice, or energy right away — a character you genuinely want to draw and brag about playing.",
    "5 — Iconic dream draw: immediately inhabitable, unforgettable archetype or fantastical persona that dominates the table with personality.",
];

pub const AUTHENTIC_WIT_INSTRUCTIONS: &str = "How natural, effortless, and genuinely human does the humor feel (HIGH score) versus synthetic, try-hard \"clever AI\" or edgelord gimmicks (LOW score)? Penalize shock-value/adult/HR-jargon mad-libs, thesaurus/academic/philosophy pun-flexing, \"[famous thinker], now with [modern gimmick]\" anachronisms, and strained poetic metaphors. Do NOT penalize sincere silly exuberance, playful alliteration, bouncy mouthfeel, or cheerful mythic/civic fantasy.";
pub const AUTHENTIC_WIT_RUBRIC: [&str; 5] = [
    "1 — Heavy try-hard or gimmick: cheap shock-jock/risqué keyword mashup, obnoxious edgelord cliché, forced SAT/academic/philosophy pun, or contrived clever-sounding formula that feels engineered to impress.",
    "2 — Overworked or hollow cleverness: relies on thesaurus diction, dry anachronistic name-dropping, bureaucratic-meets-taboo mad-lib irony, or precious poetic phrasing instead of real organic humor.",
    "3 — Natural enough: reads smoothly without glaring artificial cleverness or unearned shock-value reliance; maybe slightly safe or familiar, yet honest.",
    "4 — Effortlessly organic: feels genuinely written by a funny human friend — crisp, unpretentious, zero wasted words, and zero reliance on cheap edge or trivia flexing.",
    "5 — Pure lightning-in-a-bottle economy: effortless, timeless, unforced wit or charming sincerity where every single word earns its spot naturally.",
];

pub const PLAYFUL_DELIGHT_INSTRUCTIONS: &str = "How much joyful, imaginative, playful charm does this role carry — including absurd creatures, robots, mythic beings, goofy mock-grandiose civic/musical/guild titles, earnest little-guy determination, and bouncy spoken rhythm (like alliteration or fun tongue-twisters)? Score pure fun and whimsical warmth positively; do NOT require dark irony, cynicism, or adult edge.";
pub const PLAYFUL_DELIGHT_RUBRIC: [&str; 5] = [
    "1 — Joyless, cynical, or drab: bleak, mean-spirited, sterile, dryly academic, or stiffly bureaucratic with zero playful spark or imaginative joy.",
    "2 — Flat or narrowly snarky: slightly amusing only as a sarcastic quip, lacking warmth, bounce, vivid fantasy, or cheerful silliness.",
    "3 — Pleasantly playful: carries noticeable lightness, charm, colorful imagery, or gentle absurd flair that lifts the mood of the deck.",
    "4 — Richly joyful and imaginative: bursting with cartoon/mythic/creature delight, bouncy spoken music, earnest absurdity, or affectionate mock-grandiose worldbuilding.",
    "5 — Pure whimsical magic: exuberant, unforgettable joy and imaginative spark that makes the whole table light up, grin, and riff on the character.",
];

pub const THEMATIC_FIT_INSTRUCTIONS: &str = "Treat the two listed attributes strictly as loose thematic vibe or character energy (NOT a literal crossword synonym checklist). How naturally and amusingly does this character resonate with at least one attribute clearly and the other loosely, ironically, or through attitude?";
pub const THEMATIC_FIT_RUBRIC: [&str; 5] = [
    "1 — Totally disconnected: bears zero recognizable thematic, tonal, or ironic vibe matching either listed attribute.",
    "2 — Weak or forced match: feels shoehorned or tenuously pasted onto one attribute while ignoring the overall spirit of the pair.",
    "3 — Solid loose vibe: connects clearly to at least one attribute and loosely, implicitly, or playfully nods to the other.",
    "4 — Clever thematic resonance: captures the spirit of both attributes smoothly and naturally — often through ironic twist or unexpected pairing — without literal box-checking.",
    "5 — Inspired elastic pairing: makes the two attributes click together effortlessly into a single unforgettable character vibe.",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision2ScoreAnswer {
    pub expected1_to5: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probabilities: Option<BTreeMap<String, f64>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision2ChoiceAnswer {
    pub top_choice: String,
    pub probabilities: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
}

/// Complete single-call expanded `gemini-decision-2` evaluation retaining lossless PMFs
/// across all 5 comedy score questions, the orthogonal agency guard, and optional 5 choice tags.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision2ExpandedEvaluation {
    pub scores: BTreeMap<String, Decision2ScoreAnswer>,
    pub agency: Decision2ScoreAnswer,
    pub equal_mean_1_to5: f64,
    pub equal_mean_10_equiv: f64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub choices: BTreeMap<String, Decision2ChoiceAnswer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Value>,
}

/// Async seam for expanded multi-question decision judges (`gemini-decision-2`).
pub trait ExpandedDecisionJudgeProvider: Send + Sync {
    fn provider_name(&self) -> &str;
    fn evaluate_decision_expanded<'a>(
        &'a self,
        req: &'a DecisionRequest,
        include_choices: bool,
    ) -> BoxFuture<'a, JuryResult<Decision2ExpandedEvaluation>>;
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn choice_questions_json() -> Value {
    json!({
        "ontology": {
            "type": "choice",
            "instructions": "Which primary ontology best describes this character role?",
            "criteria": {
                "human_vocational_aspirational": "A human defined by a job, calling, craft, public office, pursuit, or aspirational vocation.",
                "human_relational_persona": "A human defined mainly by temperament, relationship, lifestyle, habit, or social trope.",
                "mythic_creature_or_oddity": "A non-human, mythic, legendary, robotic, alien, animal, or surreal sentient oddity."
            }
        },
        "world_layer": {
            "type": "choice",
            "instructions": "Which world layer does this character role occupy?",
            "criteria": {
                "diegetic_labyrinth_lore": "Explicitly references maze/labyrinth institutions, corridors, places, mythic residents, or invented setting lore.",
                "life_navigation_metaphor": "Uses everyday navigation, detours, shortcuts, paths, or life-journey framing metaphorically without explicit maze lore.",
                "universal_human_mosaic": "A standalone recognizable human or fantastical character with no explicit maze or navigation framing."
            }
        },
        "register": {
            "type": "choice",
            "instructions": "Which comedic/tonal register best describes this role?",
            "criteria": {
                "highbrow_intellectual_wit": "Philosophical, academic, literary, scientific, or erudite conceptual humor.",
                "wry_institutional_civic_satire": "Satire of guilds, politics, offices, bureaucracy, schools, bands, awards, or civic bodies.",
                "aspirational_human_warmth": "Warm, earnest, heroic, enthusiastic, romantic, or likably determined human energy.",
                "sly_and_mischievous": "Cunning, cheeky, petty, secretive, scheming, or playful rule-bending energy.",
                "transgressive_adult_boundary": "Explicitly adult, risqué, dark, taboo, bawdy, or edgy boundary-crossing humor.",
                "absurdist_mythic_play": "Surreal, cartoon, fairy-tale, sci-fi, creature, or whimsical mythic absurdity.",
                "deadpan_meta_restraint": "Understated, dry, literal, self-aware, or plainspoken deadpan comedy."
            }
        },
        "human_domain": {
            "type": "choice",
            "instructions": "Which life domain best fits this character role?",
            "criteria": {
                "academia_letters": "Universities, philosophy, literature, libraries, history, or intellectual scholarship.",
                "civic_politics_law": "Government, law, courts, bureaucracy, diplomacy, or civic office.",
                "commerce_hustle": "Business, finance, sales, retail, scams, or entrepreneurial hustle.",
                "skilled_trades_labor": "Manual trades, engineering, repair, cooking, cleaning, delivery, or crafts.",
                "arts_media_performance": "Music, theater, film, visual art, comedy, journalism, or performance.",
                "faith_seekers": "Religion, clergy, saints, mysticism, cults, or spiritual seeking.",
                "science_medicine_tech": "Science, labs, medicine, inventions, computing, or engineering research.",
                "kinship_everyday": "Family, neighborhood, school, parenting, hobbies, or ordinary daily life.",
                "athletics_exploration": "Sports, fighting, stunts, adventure, travel, or physical exploration.",
                "espionage_margins": "Spies, criminals, outlaws, con artists, rebels, or underworld margins.",
                "romance_subculture": "Dating, nightlife, romance, kink, subcultures, or social scenes.",
                "surreal_mythic_exception": "Purely fantastical, mythical, robotic, animal, or surreal beings outside ordinary domains."
            }
        },
        "comedic_device": {
            "type": "choice",
            "instructions": "Which primary comedic device drives this character title?",
            "criteria": {
                "lexical_blend_idiom_twist": "A pun, portmanteau, rhyme, alliterative wordplay, or twisted familiar idiom.",
                "self_detonating_oxymoron": "Two sharply contradictory traits fused together in one persona.",
                "diegetic_institution_satire": "A pompous, absurd, or hyper-specific title inside a fictional or civic institution.",
                "deflating_qualifier": "A grand role undercut by a mundane, petty, or anticlimactic caveat.",
                "named_character_pathos": "A proper name paired with an eccentric, theatrical, or poignant descriptor.",
                "high_low_vocational_collision": "A prestigious or mythic role colliding with a humble, goofy, or lowbrow context.",
                "deadpan_relational_restraint": "Flat understatement or literal phrasing whose humor comes from calm restraint."
            }
        }
    })
}

/// Builds the expanded `v1beta/decisions` request body enforcing zero rule-blurb leaks across
/// preamble, instructions, score criteria, and optional categorical choice criteria.
pub fn build_decision2_expanded_request_body(
    req: &DecisionRequest,
    include_choices: bool,
) -> JuryResult<Value> {
    let powers_attr_text = format_elastic_attribute_pair(req.powers);
    let input_text = format!(
        "{DECISION2_EXP_INPUT_PREAMBLE}\n\
         Loose Thematic Flavor Attributes (NOT a literal checklist): {powers_attr_text}.\n\
         Role title (read aloud as \"I am {}!\"): \"{}\"",
        req.flat_name, req.flat_name
    );

    assert_zero_rule_blurbs(&input_text, "decision2-exp-input")?;
    for (ctx, text) in [
        ("table_read_laugh", TABLE_READ_LAUGH_INSTRUCTIONS),
        ("character_embodiment_joy", EMBODIMENT_JOY_INSTRUCTIONS),
        ("authentic_wit_vs_tryhard", AUTHENTIC_WIT_INSTRUCTIONS),
        ("playful_delight_and_charm", PLAYFUL_DELIGHT_INSTRUCTIONS),
        ("thematic_flavor_fit", THEMATIC_FIT_INSTRUCTIONS),
        ("inhabitable_human_agency", DECISION2_AGENCY_INSTRUCTIONS),
    ] {
        assert_zero_rule_blurbs(text, ctx)?;
    }
    for line in TABLE_READ_LAUGH_RUBRIC
        .iter()
        .chain(EMBODIMENT_JOY_RUBRIC.iter())
        .chain(AUTHENTIC_WIT_RUBRIC.iter())
        .chain(PLAYFUL_DELIGHT_RUBRIC.iter())
        .chain(THEMATIC_FIT_RUBRIC.iter())
        .chain(AGENCY_RUBRIC.iter())
    {
        assert_zero_rule_blurbs(line, "decision2-exp-rubric")?;
    }

    let mut questions = json!({
        "table_read_laugh": {
            "type": "score",
            "instructions": TABLE_READ_LAUGH_INSTRUCTIONS,
            "criteria": TABLE_READ_LAUGH_RUBRIC,
        },
        "character_embodiment_joy": {
            "type": "score",
            "instructions": EMBODIMENT_JOY_INSTRUCTIONS,
            "criteria": EMBODIMENT_JOY_RUBRIC,
        },
        "authentic_wit_vs_tryhard": {
            "type": "score",
            "instructions": AUTHENTIC_WIT_INSTRUCTIONS,
            "criteria": AUTHENTIC_WIT_RUBRIC,
        },
        "playful_delight_and_charm": {
            "type": "score",
            "instructions": PLAYFUL_DELIGHT_INSTRUCTIONS,
            "criteria": PLAYFUL_DELIGHT_RUBRIC,
        },
        "thematic_flavor_fit": {
            "type": "score",
            "instructions": THEMATIC_FIT_INSTRUCTIONS,
            "criteria": THEMATIC_FIT_RUBRIC,
        },
        "inhabitable_human_agency": {
            "type": "score",
            "instructions": DECISION2_AGENCY_INSTRUCTIONS,
            "criteria": AGENCY_RUBRIC,
        },
    });

    if include_choices {
        let choices = choice_questions_json();
        let choices_text = serde_json::to_string(&choices)?;
        assert_zero_rule_blurbs(&choices_text, "decision2-exp-choices")?;
        if let (Some(dst), Some(src)) = (questions.as_object_mut(), choices.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
    }

    Ok(json!({
        "model": req.model,
        "input": [{ "type": "text", "text": input_text }],
        "questions": questions,
    }))
}

fn allowed_choice_labels(key: &str) -> Option<&'static [&'static str]> {
    match key {
        "ontology" => Some(&[
            "human_vocational_aspirational",
            "human_relational_persona",
            "mythic_creature_or_oddity",
        ]),
        "world_layer" => Some(&[
            "diegetic_labyrinth_lore",
            "life_navigation_metaphor",
            "universal_human_mosaic",
        ]),
        "register" => Some(&[
            "highbrow_intellectual_wit",
            "wry_institutional_civic_satire",
            "aspirational_human_warmth",
            "sly_and_mischievous",
            "transgressive_adult_boundary",
            "absurdist_mythic_play",
            "deadpan_meta_restraint",
        ]),
        "human_domain" => Some(&[
            "academia_letters",
            "civic_politics_law",
            "commerce_hustle",
            "skilled_trades_labor",
            "arts_media_performance",
            "faith_seekers",
            "science_medicine_tech",
            "kinship_everyday",
            "athletics_exploration",
            "espionage_margins",
            "romance_subculture",
            "surreal_mythic_exception",
        ]),
        "comedic_device" => Some(&[
            "lexical_blend_idiom_twist",
            "self_detonating_oxymoron",
            "diegetic_institution_satire",
            "deflating_qualifier",
            "named_character_pathos",
            "high_low_vocational_collision",
            "deadpan_relational_restraint",
        ]),
        _ => None,
    }
}

fn parse_choice_answer(ans: &Value, key: &str) -> JuryResult<Decision2ChoiceAnswer> {
    let allowed = allowed_choice_labels(key).ok_or_else(|| JuryError::ProviderFailed {
        provider: "gemini-decision-2".to_owned(),
        detail: format!("unknown choice question key `{key}`"),
    })?;
    let mut probs = BTreeMap::new();
    let mut prob_sum = 0.0;
    if let Some(obj) = ans.get("probabilities").and_then(Value::as_object) {
        for (k, v) in obj {
            if !allowed.contains(&k.as_str()) {
                return Err(JuryError::ProviderFailed {
                    provider: "gemini-decision-2".to_owned(),
                    detail: format!("choice `{key}` returned unknown label `{k}`"),
                });
            }
            let Some(p) = v.as_f64() else {
                continue;
            };
            if !p.is_finite() || p < 0.0 || p > 1.0 + 1e-6 {
                return Err(JuryError::ProviderFailed {
                    provider: "gemini-decision-2".to_owned(),
                    detail: format!("choice `{key}` contained out-of-range prob `{k}`={p}"),
                });
            }
            prob_sum += p;
            probs.insert(k.clone(), p);
        }
    }
    if !probs.is_empty() && !(0.98..=1.02).contains(&prob_sum) {
        return Err(JuryError::ProviderFailed {
            provider: "gemini-decision-2".to_owned(),
            detail: format!("choice `{key}` probability mass {prob_sum:.4} outside [0.98, 1.02]"),
        });
    }
    let argmax = probs
        .iter()
        .max_by(|a, b| a.1.total_cmp(b.1).then_with(|| b.0.cmp(a.0)))
        .map(|(k, p)| (k.clone(), *p));
    let explicit_top = ans
        .get("choice")
        .or_else(|| ans.get("answer"))
        .or_else(|| ans.get("value"))
        .and_then(Value::as_str);
    let top_choice = if let Some(top) = explicit_top {
        if let Some((ref best_label, best_prob)) = argmax
            && top != best_label
            && probs.get(top).copied().unwrap_or(0.0) + 1e-9 < best_prob
        {
            return Err(JuryError::ProviderFailed {
                provider: "gemini-decision-2".to_owned(),
                detail: format!(
                    "choice `{key}` topChoice `{top}` does not match argmax `{best_label}` ({best_prob:.4})"
                ),
            });
        }
        top.to_owned()
    } else if let Some((best_label, _)) = argmax {
        best_label
    } else {
        return Err(JuryError::ProviderFailed {
            provider: "gemini-decision-2".to_owned(),
            detail: format!("choice answer `{key}` missing top choice and probabilities"),
        });
    };
    if !allowed.contains(&top_choice.as_str()) {
        return Err(JuryError::ProviderFailed {
            provider: "gemini-decision-2".to_owned(),
            detail: format!("choice `{key}` returned unknown topChoice `{top_choice}`"),
        });
    }
    let confidence = ans
        .get("confidence")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite());
    Ok(Decision2ChoiceAnswer {
        top_choice,
        probabilities: probs,
        confidence,
    })
}

/// Parses an expanded `v1beta/decisions` response envelope, failing loudly if any required
/// score question (or requested choice question) is missing or non-finite.
pub fn parse_decision2_expanded_response(
    envelope: &Value,
    include_choices: bool,
) -> JuryResult<Decision2ExpandedEvaluation> {
    let answers = envelope
        .get("answers")
        .and_then(Value::as_object)
        .ok_or_else(|| JuryError::ProviderFailed {
            provider: "gemini-decision-2".to_owned(),
            detail: "expanded response envelope missing `answers` object".to_owned(),
        })?;

    let mut scores = BTreeMap::new();
    let mut sum = 0.0;
    for key in EXPANDED_SCORE_KEYS {
        let ans = answers.get(key).ok_or_else(|| JuryError::ProviderFailed {
            provider: "gemini-decision-2".to_owned(),
            detail: format!("expanded response missing `answers.{key}`"),
        })?;
        let (expected1_to5, probabilities) = extract_decision2_expected_score_1_to_5(ans, key)?;
        sum += expected1_to5;
        scores.insert(
            key.to_owned(),
            Decision2ScoreAnswer {
                expected1_to5,
                probabilities,
            },
        );
    }

    let agency_ans = answers
        .get(EXPANDED_AGENCY_KEY)
        .ok_or_else(|| JuryError::ProviderFailed {
            provider: "gemini-decision-2".to_owned(),
            detail: format!("expanded response missing `answers.{EXPANDED_AGENCY_KEY}`"),
        })?;
    let (agency_exp, agency_probs) =
        extract_decision2_expected_score_1_to_5(agency_ans, EXPANDED_AGENCY_KEY)?;
    let agency = Decision2ScoreAnswer {
        expected1_to5: agency_exp,
        probabilities: agency_probs,
    };

    let mut choices = BTreeMap::new();
    if include_choices {
        for key in EXPANDED_CHOICE_KEYS {
            let ans = answers.get(key).ok_or_else(|| JuryError::ProviderFailed {
                provider: "gemini-decision-2".to_owned(),
                detail: format!("expanded response missing choice `answers.{key}`"),
            })?;
            choices.insert(key.to_owned(), parse_choice_answer(ans, key)?);
        }
    }

    let equal_mean_1_to5 = round4(sum / (EXPANDED_SCORE_KEYS.len() as f64));
    let usage = envelope
        .get("usage")
        .or_else(|| envelope.get("usageMetadata"))
        .cloned();

    Ok(Decision2ExpandedEvaluation {
        scores,
        agency,
        equal_mean_1_to5,
        equal_mean_10_equiv: round2(1.0 + 2.25 * (equal_mean_1_to5 - 1.0)),
        choices,
        usage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_core::Power;

    #[test]
    fn expanded_request_builds_cleanly_with_zero_rule_blurbs() {
        let req = DecisionRequest {
            model: "gemini-decision-2".to_owned(),
            powers: [Power::Curiosity, Power::Logic],
            flat_name: "a curious clockmaker".to_owned(),
            timeout_secs: 60,
        };
        let body = build_decision2_expanded_request_body(&req, true).expect("valid body");
        let qs = body["questions"].as_object().expect("questions map");
        assert_eq!(qs.len(), 11);
        for key in EXPANDED_SCORE_KEYS {
            assert_eq!(qs[key]["type"], "score");
        }
        assert_eq!(qs[EXPANDED_AGENCY_KEY]["type"], "score");
        for key in EXPANDED_CHOICE_KEYS {
            assert_eq!(qs[key]["type"], "choice");
        }
    }

    #[test]
    fn parse_expanded_response_retains_pmfs_and_choices() {
        let score_obj = json!({
            "probabilities": { "0": 0.0, "1": 0.1, "2": 0.2, "3": 0.5, "4": 0.2 }
        });
        let envelope = json!({
            "answers": {
                "table_read_laugh": score_obj,
                "character_embodiment_joy": score_obj,
                "authentic_wit_vs_tryhard": score_obj,
                "playful_delight_and_charm": score_obj,
                "thematic_flavor_fit": score_obj,
                "inhabitable_human_agency": score_obj,
                "ontology": { "probabilities": { "human_vocational_aspirational": 0.9, "human_relational_persona": 0.1 } },
                "world_layer": { "choice": "universal_human_mosaic", "probabilities": { "universal_human_mosaic": 0.85, "life_navigation_metaphor": 0.15 } },
                "register": { "choice": "deadpan_meta_restraint", "probabilities": { "deadpan_meta_restraint": 0.7, "absurdist_mythic_play": 0.3 } },
                "human_domain": { "choice": "skilled_trades_labor", "probabilities": { "skilled_trades_labor": 0.95, "commerce_hustle": 0.05 } },
                "comedic_device": { "choice": "deflating_qualifier", "probabilities": { "deflating_qualifier": 0.6, "self_detonating_oxymoron": 0.4 } }
            },
            "usage": { "inputTokens": 420 }
        });
        let parsed = parse_decision2_expanded_response(&envelope, true).expect("parsed");
        assert!((parsed.equal_mean_1_to5 - 3.8).abs() < 1e-4);
        assert_eq!(
            parsed.choices["ontology"].top_choice,
            "human_vocational_aspirational"
        );
        assert!(parsed.usage.is_some());
    }

    #[test]
    fn parse_expanded_response_rejects_bad_choice_mass_and_argmax_mismatch() {
        let score_obj = json!({
            "probabilities": { "0": 0.0, "1": 0.1, "2": 0.2, "3": 0.5, "4": 0.2 }
        });
        let base_env = |ont: Value| {
            json!({
                "answers": {
                    "table_read_laugh": score_obj,
                    "character_embodiment_joy": score_obj,
                    "authentic_wit_vs_tryhard": score_obj,
                    "playful_delight_and_charm": score_obj,
                    "thematic_flavor_fit": score_obj,
                    "inhabitable_human_agency": score_obj,
                    "ontology": ont,
                    "world_layer": { "choice": "universal_human_mosaic" },
                    "register": { "choice": "deadpan_meta_restraint" },
                    "human_domain": { "choice": "skilled_trades_labor" },
                    "comedic_device": { "choice": "deflating_qualifier" }
                }
            })
        };
        let bad_mass = base_env(json!({
            "probabilities": { "human_vocational_aspirational": 0.5, "human_relational_persona": 0.2 }
        }));
        assert!(
            parse_decision2_expanded_response(&bad_mass, true)
                .unwrap_err()
                .to_string()
                .contains("probability mass")
        );
        let bad_argmax = base_env(json!({
            "choice": "human_relational_persona",
            "probabilities": { "human_vocational_aspirational": 0.8, "human_relational_persona": 0.2 }
        }));
        assert!(
            parse_decision2_expanded_response(&bad_argmax, true)
                .unwrap_err()
                .to_string()
                .contains("does not match argmax")
        );
    }

    #[test]
    fn parse_expanded_response_rejects_unknown_choice_labels() {
        let score_obj = json!({
            "probabilities": { "0": 0.0, "1": 0.1, "2": 0.2, "3": 0.5, "4": 0.2 }
        });
        let envelope = json!({
            "answers": {
                "table_read_laugh": score_obj,
                "character_embodiment_joy": score_obj,
                "authentic_wit_vs_tryhard": score_obj,
                "playful_delight_and_charm": score_obj,
                "thematic_flavor_fit": score_obj,
                "inhabitable_human_agency": score_obj,
                "ontology": { "choice": "invented_ontology", "probabilities": { "invented_ontology": 1.0 } },
                "world_layer": { "choice": "universal_human_mosaic" },
                "register": { "choice": "deadpan_meta_restraint" },
                "human_domain": { "choice": "skilled_trades_labor" },
                "comedic_device": { "choice": "deflating_qualifier" }
            }
        });
        let err = parse_decision2_expanded_response(&envelope, true).expect_err("must reject");
        assert!(err.to_string().contains("unknown label"));
    }
}
