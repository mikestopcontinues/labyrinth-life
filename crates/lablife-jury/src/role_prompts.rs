//! Role-copy prompt templates, JSON schemas, and zero-rule-blurb invariant checks.

use crate::error::{JuryError, JuryResult};
use crate::linguistics::format_elastic_attribute_pair;
use lablife_core::Power;
use serde_json::{Value, json};
use std::fmt::Write as _;

pub const FORBIDDEN_RULE_BLURBS: [&str; 16] = [
    "choose goal",
    "take shortcut",
    "swap cards",
    "remove card",
    "replace card",
    "replace hand",
    "rotate card",
    "move card",
    "move other",
    "reorient other",
    "reorient self",
    "use goal power",
    "use hand power",
    "use maze power",
    "play again",
    "move again",
];

pub const SINGLE_CRITIC_SYSTEM_PROMPT: &str =
    "You are an objective Labyrinth Life comedy critic returning strict JSON.";

pub const SINGLE_ROLE_BIBLE: &str = "\
## How to Judge **Labyrinth Life** Character Roles (Table-Read Comedy First)
1. **Table-Read Laugh & Playable Identity First (~70% of score):** Read *\"I am [role]!\"* aloud across a game table with real friends. Reward instant 1-second laughs, deadpan plainspoken absurdity, sharp everyday human contradictions, sly reversals, and colorful playable characters. Keep pan-humanist zero-taboo freedom intact — never penalize edgy or adult humor on HR/sensitivity grounds.
2. **Elastic Attributes as Loose Flavor, NOT a Literal Crossword Check (~30% of score):** Treat the two elastic attributes as loose thematic vibe or energy — NOT a mandatory literal synonym checklist. If a genuinely funny, vivid character hits one attribute clearly and evokes the other loosely, ironically, or through pure attitude, do NOT dock it 2–4 points for skipping a literal synonym. Only penalize fit when a role feels bland, flat, or totally unrelated. NEVER guess, reference, or reward puns on board-game rules, card actions, turns, hands, decks, tiles, or tabletop mechanics.
3. **Anti-AI-Slop Penalties (cap `labyrinthWit10` and `deckFitAndAppeal10` at `2.0–4.5 / 10`):**
   - *Proper-noun / historical-figure syllable splices & trivia-team portmanteaus:* mashing two famous names (or a famous name + pun) merely to signal cleverness without an actual playable character laugh.
   - *Twee invented Victorian/Dickensian streets, parishes, wards, boroughs, alleys, viaducts, or gazettes:* formulaic whimsical worldbuilding wallpaper that sounds exhausting read aloud.
   - *Hollow poetic/whimsical first-name vignettes:* `\"[Name], who [precious cliché]\"` or lyrical mood-board lines with no real punchline.
   - *Stock contractor/bureaucratic boilerplate pinned onto a mythic name:* `\"[God/Legend], [dry credential/title]\"` when it reads like an automated mad-lib rather than a genuine laugh.
   - *Flat, un-ironic plain job titles:* literal occupations with zero comedic twist, irony, or edge (`3.0–4.5 / 10`).
4. **Full-Scale Calibration Anchors (Use `1.0–10.0` Honestly):** Reserve `8.0–10.0` for memorable, effortless table-read hits — whether sharp contradiction, deadpan framing, or sly portrait — on par with *\"the adventure capitalist\"*, *\"a pacifist conquistador\"*, *\"the mayor (by default)\"*, *\"a truly original elvis impersonator\"*, *\"a cleaning lady with something to hide\"*, or *\"a stealer of candy from babies\"*. Place try-hard cleverness and AI-slop formulas firmly at `2.0–4.5`, NOT `8.0+`.
5. **Orthogonal Sentient Agency (`inhabitableAgency10`):** Score `labyrinthWit10` and `deckFitAndAppeal10` purely on comedic craft — never dock a funny absurdist role just because it is unusual, non-human, or surreal. Record ontology and intentional agency separately (`8.0–10.0` sentient characters, `3.5–5.8` low-agency ordinary animals, `1.0–3.0` inanimate props).";

/// Enforces the hard invariant that zero tabletop rule blurbs ever leak into LLM prompts.
pub fn assert_zero_rule_blurbs(prompt_text: &str, context: &str) -> JuryResult<()> {
    let lower = prompt_text.to_ascii_lowercase();
    for blurb in FORBIDDEN_RULE_BLURBS {
        if lower.contains(blurb) {
            return Err(JuryError::RuleBlurbLeak {
                blurb: blurb.to_owned(),
                context: context.to_owned(),
            });
        }
    }
    Ok(())
}

/// Builds the single-critic evaluation prompt for one candidate role and power pair.
pub fn build_single_critic_prompt(powers: [Power; 2], flat_name: &str) -> JuryResult<String> {
    let attr_pair = format_elastic_attribute_pair(powers);
    let prompt = format!(
        "{SINGLE_ROLE_BIBLE}\n\n\
         ## Evaluate Candidate Character Role\n\
         - **Loose Thematic Flavor Attributes (NOT a literal crossword checklist)**: {attr_pair}\n\
         - **Candidate Role Title (read aloud as *\"I am {flat_name}!\"*)**: \"{flat_name}\"\n\n\
         Use the full `1..10` scale honestly (table-read laugh first; cap try-hard AI slop and flat plain jobs at `2.0–4.5`). \
         Return a strict JSON object with fields: `note`, `labyrinthWit10` (1..10), \
         `deckFitAndAppeal10` (1..10), `inhabitableAgency10` (1..10), `ontology`, \
         `worldLayer`, `register`, `humanDomain`, `comedicDevice`."
    );
    assert_zero_rule_blurbs(&prompt, "single-critic-prompt")?;
    Ok(prompt)
}

#[derive(Debug, Clone)]
pub struct QueuedCardPromptSpec {
    pub card_id: String,
    pub powers: [Power; 2],
    pub current_active_flat_name: String,
    pub existing_option_flats: Vec<String>,
}

/// Builds the multi-card writer-pod brainstorm prompt (enforcing zero rule-blurb leaks).
pub fn build_queued_writer_pod_prompt(
    pod_specs: &[QueuedCardPromptSpec],
    active_deck_flats: &[String],
    pod_label: &str,
    target_per_card: usize,
) -> JuryResult<String> {
    let per_card = target_per_card.clamp(1, 12);
    let total_pitches = pod_specs.len().saturating_mul(per_card);
    let mut cards_block = String::new();
    for spec in pod_specs {
        let attr_pair = format_elastic_attribute_pair(spec.powers);
        let _ = writeln!(
            cards_block,
            "### {} · Elastic Character Attributes: {attr_pair}\nCurrent role on card: \"{}\"",
            spec.card_id, spec.current_active_flat_name
        );
        if !spec.existing_option_flats.is_empty() {
            let avoid: Vec<String> = spec
                .existing_option_flats
                .iter()
                .take(14)
                .map(|s| format!("\"{s}\""))
                .collect();
            let _ = writeln!(
                cards_block,
                "- **Already Pitched on This Card (DO NOT repeat)**: {}",
                avoid.join(", ")
            );
        }
        cards_block.push('\n');
    }

    let avoid_deck: Vec<String> = active_deck_flats
        .iter()
        .take(60)
        .map(|s| format!("\"{s}\""))
        .collect();

    let prompt = format!(
        "You are a sharp comedy, cultural, and worldbuilding writer crafting character roles for \
         **Labyrinth Life** ({pod_label}).\n\n{SINGLE_ROLE_BIBLE}\n\n\
         ## Structural Requirements\n\
         - Generate exactly **{per_card}** distinct role pitches for EACH card below ({total_pitches} pitches total across {} card(s)).\n\
         - Strictly lowercase, 2 to 7 words (<= 38 chars preferred), habitable sentient characters.\n\
         - Zero board-game card/tile/turn mechanics, zero pun-street/parish clichés, zero fake \
           civilian first-name vignettes, and zero SAT jargon.\n\
         - Avoid duplicating key nouns in active deck: {}.\n\n\
         Return strict JSON: `{{ \"pitches\": [{{ \"cardId\": \"base-XXX\", \"slotTag\": \"COMPACT_BADGE\", \"rawLine\": \"...\" }}] }}`.\n\n\
         {cards_block}",
        pod_specs.len(),
        avoid_deck.join(", ")
    );
    assert_zero_rule_blurbs(&prompt, "queued-writer-pod-prompt")?;
    Ok(prompt)
}

#[must_use]
pub fn single_critic_json_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": [
            "note",
            "labyrinthWit10",
            "deckFitAndAppeal10",
            "inhabitableAgency10",
            "ontology",
            "worldLayer",
            "register",
            "humanDomain",
            "comedicDevice"
        ],
        "properties": {
            "note": { "type": "string" },
            "labyrinthWit10": { "type": "number" },
            "deckFitAndAppeal10": { "type": "number" },
            "inhabitableAgency10": { "type": "number" },
            "ontology": {
                "type": "string",
                "enum": [
                    "human_vocational_aspirational",
                    "human_relational_persona",
                    "mythic_creature_or_oddity"
                ]
            },
            "worldLayer": {
                "type": "string",
                "enum": [
                    "diegetic_labyrinth_lore",
                    "life_navigation_metaphor",
                    "universal_human_mosaic"
                ]
            },
            "register": {
                "type": "string",
                "enum": [
                    "highbrow_intellectual_wit",
                    "wry_institutional_civic_satire",
                    "aspirational_human_warmth",
                    "sly_and_mischievous",
                    "transgressive_adult_boundary",
                    "absurdist_mythic_play",
                    "deadpan_meta_restraint"
                ]
            },
            "humanDomain": {
                "type": "string",
                "enum": [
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
                    "surreal_mythic_exception"
                ]
            },
            "comedicDevice": {
                "type": "string",
                "enum": [
                    "lexical_blend_idiom_twist",
                    "self_detonating_oxymoron",
                    "diegetic_institution_satire",
                    "deflating_qualifier",
                    "named_character_pathos",
                    "high_low_vocational_collision",
                    "deadpan_relational_restraint"
                ]
            }
        }
    })
}
