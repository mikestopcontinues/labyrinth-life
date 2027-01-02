//! HTTP-free `DecisionJudgeProvider` seam, canonical `gemini-decision-2` rubrics & request
//! builder, lossless PMF extraction, and deterministic offline `MockDecisionProvider`.

use super::BoxFuture;
use crate::error::{JuryError, JuryResult};
use crate::linguistics::format_elastic_attribute_pair;
use crate::role_eval::Decision2SingleEvaluation;
use crate::role_prompts::assert_zero_rule_blurbs;
use lablife_core::Power;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const VOICE_RUBRIC: [&str; 5] = [
    "1 — AI slop, unfunny try-hard, or dead on arrival: proper-noun/historical syllable splices or trivia portmanteaus with no playable joke; twee invented Victorian/Dickensian streets, parishes, wards, boroughs, alleys, viaducts, or gazettes; hollow poetic first-name vignettes (\"[Name], who [precious cliché]\"); stock contractor/bureaucratic boilerplate pinned onto a mythic name like a mad-lib; or totally random nonsense.",
    "2 — Flat plain job or thin stock line: an un-ironic literal occupation with zero twist/edge, or a mild cliché / overwrought cleverness that fails to get an actual laugh when read aloud (cap plain jobs and forced AI wordplay here).",
    "3 — Solid table-read character: clear, playable identity with a genuine smile, wry contrast, or vivid deadpan energy, hitting at least one attribute clearly and the other loosely or ironically (do not penalize missing literal synonyms).",
    "4 — Big table-read laugh: effortless, sharp, memorable phrasing — deadpan plainspoken absurdity, sly everyday reversal, or colorful playable voice — with strong loose thematic energy.",
    "5 — Instant classic: unforgettable, laugh-out-loud playable identity on par with \"the adventure capitalist\", \"a pacifist conquistador\", \"the mayor (by default)\", \"a truly original elvis impersonator\", \"a cleaning lady with something to hide\", or \"a stealer of candy from babies\".",
];

pub const AGENCY_RUBRIC: [&str; 5] = [
    "1 — Zero-agency inanimate object or prop: a physical object, tool, garment, body part, or disembodied phrase that cannot act as a character.",
    "2 — Unpersonified abstraction or passive sight-gag: an abstract noun or static gag rather than an intentional agent.",
    "3 — Low-agency creature: an ordinary non-anthropomorphic animal acting only with animal-level agency.",
    "4 — Intentional character persona: a sentient person or anthropomorphic/mythic/robotic character with clear agency, attitude, or social role.",
    "5 — Archetypal sentient role or calling: an iconic human or sentient mythic/labyrinth persona with full agency, vocation, or life purpose.",
];

pub const DECISION2_INPUT_PREAMBLE: &str = "Labyrinth Life character card (a witty, deadpan, pan-humanist satirical board-game character deck with zero HR taboos: judge as friends reading \"I am [role]!\" aloud across the table, prioritizing effortless laughs over literal attribute checklists).";
pub const DECISION2_VOICE_INSTRUCTIONS: &str = "Judge table-read laugh and playable identity first (~70%), treating the two elastic attributes strictly as loose thematic flavor (~30%) — do NOT dock a funny deadpan or absurdist role for missing a literal synonym. Cap proper-noun syllable splices, twee invented parishes/wards/viaducts/gazettes, hollow poetic first-name vignettes, stock mythic-contractor mad-libs, and flat un-ironic plain jobs at 1–2.";
pub const DECISION2_AGENCY_INSTRUCTIONS: &str = "How much intentional character agency and personhood does this role possess (scored separately from comedy: 5 = sentient human or sentient mythic/folkloric/robotic persona; 3 = low-agency ordinary animal; 1 = zero-agency inanimate object or prop)?";

/// Structured request dispatched to any `DecisionJudgeProvider`.
#[derive(Debug, Clone)]
pub struct DecisionRequest {
    pub model: String,
    pub powers: [Power; 2],
    pub flat_name: String,
    pub timeout_secs: u64,
}

/// Narrow async seam for ordinal PMF decision judges (`gemini-decision-2` or offline mock).
pub trait DecisionJudgeProvider: Send + Sync {
    fn provider_name(&self) -> &str;
    fn evaluate_decision<'a>(
        &'a self,
        req: &'a DecisionRequest,
    ) -> BoxFuture<'a, JuryResult<Decision2SingleEvaluation>>;
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

/// Builds the Google Gemini `v1beta/decisions` request body matching the original
/// `customRoleEvaluator.ts` wire contract, enforcing zero board-game rule-blurb leaks.
pub fn build_decision2_request_body(req: &DecisionRequest) -> JuryResult<Value> {
    let powers_attr_text = format_elastic_attribute_pair(req.powers);
    let input_text = format!(
        "{DECISION2_INPUT_PREAMBLE}\n\
         Loose Thematic Flavor Attributes (NOT a literal checklist): {powers_attr_text}.\n\
         Role title (read aloud as \"I am {}!\"): \"{}\"",
        req.flat_name, req.flat_name
    );
    assert_zero_rule_blurbs(&input_text, "decision2-input")?;
    assert_zero_rule_blurbs(DECISION2_VOICE_INSTRUCTIONS, "decision2-voice-instructions")?;
    assert_zero_rule_blurbs(
        DECISION2_AGENCY_INSTRUCTIONS,
        "decision2-agency-instructions",
    )?;
    for line in VOICE_RUBRIC.iter().chain(AGENCY_RUBRIC.iter()) {
        assert_zero_rule_blurbs(line, "decision2-rubric")?;
    }

    Ok(json!({
        "model": req.model,
        "input": [{ "type": "text", "text": input_text }],
        "questions": {
            "labyrinth_highbrow_wit": {
                "type": "score",
                "instructions": DECISION2_VOICE_INSTRUCTIONS,
                "criteria": VOICE_RUBRIC,
            },
            "inhabitable_human_agency": {
                "type": "score",
                "instructions": DECISION2_AGENCY_INSTRUCTIONS,
                "criteria": AGENCY_RUBRIC,
            },
        },
    }))
}

/// Extracts the expected `1..=5` score and optional lossless PMF map from one `v1beta/decisions`
/// question answer object. Fails loudly when neither valid probabilities nor a finite numeric
/// `score` is present.
pub fn extract_decision2_expected_score_1_to_5(
    ans: &Value,
    question_key: &str,
) -> JuryResult<(f64, Option<BTreeMap<String, f64>>)> {
    let mut probs_map: Option<BTreeMap<String, f64>> = None;
    if let Some(obj) = ans.get("probabilities").and_then(Value::as_object) {
        let mut collected = BTreeMap::new();
        for (k, v) in obj {
            let Some(p) = v.as_f64() else {
                continue;
            };
            if !p.is_finite() || p < 0.0 || p > 1.0 + 1e-6 {
                return Err(JuryError::ProviderFailed {
                    provider: "gemini-decision-2".to_owned(),
                    detail: format!(
                        "decision answer `{question_key}` contained out-of-range probability `{k}`={p}"
                    ),
                });
            }
            collected.insert(k.clone(), p);
        }
        if !collected.is_empty() {
            let mut exp = 0.0;
            let mut sum = 0.0;
            for i in 0..5 {
                let p = collected.get(&i.to_string()).copied().unwrap_or(0.0);
                sum += p;
                exp += f64::from(i + 1) * p;
            }
            if sum > 1.02 {
                return Err(JuryError::ProviderFailed {
                    provider: "gemini-decision-2".to_owned(),
                    detail: format!(
                        "decision answer `{question_key}` contained invalid probability mass sum={sum:.4} (> 1.02)"
                    ),
                });
            }
            if sum >= 0.98 {
                let expected = round4(exp / sum);
                if !(1.0..=5.0).contains(&expected) {
                    return Err(JuryError::ProviderFailed {
                        provider: "gemini-decision-2".to_owned(),
                        detail: format!(
                            "decision answer `{question_key}` produced out-of-range expected score {expected}"
                        ),
                    });
                }
                return Ok((expected, Some(collected)));
            }
            probs_map = Some(collected);
        }
    }

    if let Some(raw_score) = ans.get("score").and_then(Value::as_f64)
        && raw_score.is_finite()
    {
        if !(0.0..=4.0).contains(&raw_score) {
            return Err(JuryError::ProviderFailed {
                provider: "gemini-decision-2".to_owned(),
                detail: format!(
                    "decision answer `{question_key}` returned out-of-range score {raw_score} (expected 0..=4)"
                ),
            });
        }
        return Ok((round4(raw_score + 1.0), probs_map));
    }

    Err(JuryError::ProviderFailed {
        provider: "gemini-decision-2".to_owned(),
        detail: format!(
            "decision answer `{question_key}` contained neither valid probabilities (mass in [0.98, 1.02]) nor a finite numeric score"
        ),
    })
}

/// Parses a `v1beta/decisions` response envelope into a `Decision2SingleEvaluation`, retaining
/// per-question probability maps when returned by the API.
pub fn parse_decision2_response(envelope: &Value) -> JuryResult<Decision2SingleEvaluation> {
    let answers = envelope
        .get("answers")
        .and_then(Value::as_object)
        .ok_or_else(|| JuryError::ProviderFailed {
            provider: "gemini-decision-2".to_owned(),
            detail: "response envelope missing `answers` object".to_owned(),
        })?;
    let voice_ans =
        answers
            .get("labyrinth_highbrow_wit")
            .ok_or_else(|| JuryError::ProviderFailed {
                provider: "gemini-decision-2".to_owned(),
                detail: "response missing `answers.labyrinth_highbrow_wit`".to_owned(),
            })?;
    let agency_ans =
        answers
            .get("inhabitable_human_agency")
            .ok_or_else(|| JuryError::ProviderFailed {
                provider: "gemini-decision-2".to_owned(),
                detail: "response missing `answers.inhabitable_human_agency`".to_owned(),
            })?;
    let (voice1_to5, voice_probabilities) =
        extract_decision2_expected_score_1_to_5(voice_ans, "labyrinth_highbrow_wit")?;
    let (agency1_to5, agency_probabilities) =
        extract_decision2_expected_score_1_to_5(agency_ans, "inhabitable_human_agency")?;
    Ok(Decision2SingleEvaluation {
        voice1_to5,
        agency1_to5,
        score10_equiv: round2(1.0 + 2.25 * (voice1_to5 - 1.0)),
        voice_probabilities,
        agency_probabilities,
    })
}

/// Deterministic offline `DecisionJudgeProvider` returning a fixed `Decision2SingleEvaluation`.
pub struct MockDecisionProvider {
    name: String,
    response: Decision2SingleEvaluation,
}

impl MockDecisionProvider {
    #[must_use]
    pub fn new(name: impl Into<String>, response: Decision2SingleEvaluation) -> Self {
        Self {
            name: name.into(),
            response,
        }
    }

    #[must_use]
    pub fn default_mock() -> Self {
        let voice1_to5 = 4.15;
        let agency1_to5 = 4.4;
        Self::new(
            "mock-decision2",
            Decision2SingleEvaluation {
                voice1_to5,
                agency1_to5,
                score10_equiv: round2(1.0 + 2.25 * (voice1_to5 - 1.0)),
                voice_probabilities: Some(BTreeMap::from([
                    ("0".to_owned(), 0.0),
                    ("1".to_owned(), 0.05),
                    ("2".to_owned(), 0.15),
                    ("3".to_owned(), 0.40),
                    ("4".to_owned(), 0.40),
                ])),
                agency_probabilities: Some(BTreeMap::from([
                    ("0".to_owned(), 0.0),
                    ("1".to_owned(), 0.0),
                    ("2".to_owned(), 0.10),
                    ("3".to_owned(), 0.40),
                    ("4".to_owned(), 0.50),
                ])),
            },
        )
    }
}

impl DecisionJudgeProvider for MockDecisionProvider {
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn evaluate_decision<'a>(
        &'a self,
        _req: &'a DecisionRequest,
    ) -> BoxFuture<'a, JuryResult<Decision2SingleEvaluation>> {
        Box::pin(async move { Ok(self.response.clone()) })
    }
}
