//! Pure linguistic feature extraction, syntactic frame classification, ontology/agency gate,
//! 16-power elastic attribute spectrum, and credible-band KL divergence matching canonical
//! `role-writers-room-32.json` and `LLLab` enum wire names verbatim.

use lablife_core::Power;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleOntology {
    HumanVocationalAspirational,
    HumanRelationalPersona,
    MythicCreatureOrOddity,
}

impl RoleOntology {
    pub const ALL: [Self; 3] = [
        Self::HumanVocationalAspirational,
        Self::HumanRelationalPersona,
        Self::MythicCreatureOrOddity,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleWorldLayer {
    DiegeticLabyrinthLore,
    LifeNavigationMetaphor,
    UniversalHumanMosaic,
}

impl RoleWorldLayer {
    pub const ALL: [Self; 3] = [
        Self::DiegeticLabyrinthLore,
        Self::LifeNavigationMetaphor,
        Self::UniversalHumanMosaic,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleRegister {
    HighbrowIntellectualWit,
    WryInstitutionalCivicSatire,
    AspirationalHumanWarmth,
    SlyAndMischievous,
    TransgressiveAdultBoundary,
    AbsurdistMythicPlay,
    DeadpanMetaRestraint,
}

impl RoleRegister {
    pub const ALL: [Self; 7] = [
        Self::HighbrowIntellectualWit,
        Self::WryInstitutionalCivicSatire,
        Self::AspirationalHumanWarmth,
        Self::SlyAndMischievous,
        Self::TransgressiveAdultBoundary,
        Self::AbsurdistMythicPlay,
        Self::DeadpanMetaRestraint,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleHumanDomain {
    AcademiaLetters,
    CivicPoliticsLaw,
    CommerceHustle,
    SkilledTradesLabor,
    ArtsMediaPerformance,
    FaithSeekers,
    ScienceMedicineTech,
    KinshipEveryday,
    AthleticsExploration,
    EspionageMargins,
    RomanceSubculture,
    SurrealMythicException,
}

impl RoleHumanDomain {
    pub const ALL: [Self; 12] = [
        Self::AcademiaLetters,
        Self::CivicPoliticsLaw,
        Self::CommerceHustle,
        Self::SkilledTradesLabor,
        Self::ArtsMediaPerformance,
        Self::FaithSeekers,
        Self::ScienceMedicineTech,
        Self::KinshipEveryday,
        Self::AthleticsExploration,
        Self::EspionageMargins,
        Self::RomanceSubculture,
        Self::SurrealMythicException,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleComedicDevice {
    LexicalBlendIdiomTwist,
    SelfDetonatingOxymoron,
    DiegeticInstitutionSatire,
    DeflatingQualifier,
    NamedCharacterPathos,
    HighLowVocationalCollision,
    DeadpanRelationalRestraint,
}

impl RoleComedicDevice {
    pub const ALL: [Self; 7] = [
        Self::LexicalBlendIdiomTwist,
        Self::SelfDetonatingOxymoron,
        Self::DiegeticInstitutionSatire,
        Self::DeflatingQualifier,
        Self::NamedCharacterPathos,
        Self::HighLowVocationalCollision,
        Self::DeadpanRelationalRestraint,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleSyntacticFrame {
    CompactArchetypeNp,
    GenitiveOfTitle,
    PrepositionalTraitPortrait,
    PossessiveGenitiveTitle,
    ParentheticalOrAppositiveTwist,
    NamedCharacterVignette,
    ParticipialOrRelativeClause,
}

impl RoleSyntacticFrame {
    pub const ALL: [Self; 7] = [
        Self::CompactArchetypeNp,
        Self::GenitiveOfTitle,
        Self::PrepositionalTraitPortrait,
        Self::PossessiveGenitiveTitle,
        Self::ParentheticalOrAppositiveTwist,
        Self::NamedCharacterVignette,
        Self::ParticipialOrRelativeClause,
    ];
}

/// Elastic character attribute descriptions for all 16 canonical powers (exhaustive match).
#[must_use]
pub const fn elastic_attribute_spectrum(power: Power) -> &'static str {
    match power {
        Power::Brawn => "physical strength, labor, athletic force, or bodily imposingness",
        Power::Charm => "magnetism, social grace, persuasion, or likability",
        Power::Command => "authority, leadership, bossiness, or institutional power",
        Power::Creativity => "imagination, artistry, invention, or self-expression",
        Power::Curiosity => {
            "inquisitiveness, investigation, secret hobbies, or personal/identity/sexual experimentation"
        }
        Power::Deviance => {
            "nonconformity, eccentricity, subculture, mischief, or living outside social norms"
        }
        Power::Faith => {
            "spiritual belief, devotion, superstition, blind trust, or religious zealotry"
        }
        Power::Greed => "acquisitiveness, financial ambition, hoarding, or commercial hustle",
        Power::Gusto => "zest, showmanship, enthusiasm, swagger, or appetite for life",
        Power::KnowHow => {
            "practical craft, technical skill, streetwise competence, or trade mastery"
        }
        Power::Logic => "deduction, formal rigor, calculation, or literal-minded order",
        Power::Luck => "fortune, serendipity, gambling, fluke survival, or coincidence",
        Power::Lust => {
            "passion, romantic desire, seduction, infatuation, or innocent puppy-love/crush"
        }
        Power::Philosophy => "existential inquiry, ethics, worldview, or grand theory of life",
        Power::Stealth => "secrecy, sneaking, discretion, double lives, or quietness",
        Power::Wit => "verbal cleverness, irony, humor, or sharp repartee",
    }
}

#[must_use]
pub fn format_elastic_attribute_pair(powers: [Power; 2]) -> String {
    format!(
        "{} ({}) + {} ({})",
        powers[0].id().to_ascii_uppercase(),
        elastic_attribute_spectrum(powers[0]),
        powers[1].id().to_ascii_uppercase(),
        elastic_attribute_spectrum(powers[1])
    )
}

#[must_use]
pub const fn is_boundary_power_pair(powers: [Power; 2]) -> bool {
    matches!(powers[0], Power::Lust | Power::Deviance)
        || matches!(powers[1], Power::Lust | Power::Deviance)
}

#[must_use]
pub fn infer_default_ontology_from_agency(inhabitable_agency10: f64) -> RoleOntology {
    if inhabitable_agency10 <= 5.8 {
        RoleOntology::MythicCreatureOrOddity
    } else {
        RoleOntology::HumanVocationalAspirational
    }
}

const STOP_WORDS: &[&str] = &[
    "a", "an", "the", "of", "in", "on", "at", "to", "for", "with", "by", "from", "and", "or",
    "who", "that", "as", "is", "are", "my", "your", "his", "her", "its", "their", "our", "one",
    "just", "very", "really", "too", "but", "not", "now", "all",
];

#[must_use]
pub fn extract_content_stems(flat_name: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in flat_name.split(|c: char| !c.is_alphanumeric() && c != '\'') {
        let lower = raw.trim_matches('\'').to_ascii_lowercase();
        if lower.len() < 3 || STOP_WORDS.contains(&lower.as_str()) {
            continue;
        }
        let stem = if lower.ends_with("ies") && lower.len() > 4 {
            format!("{}y", &lower[..lower.len() - 3])
        } else if lower.ends_with("ing") && lower.len() > 5 {
            lower[..lower.len() - 3].to_owned()
        } else if lower.ends_with('s') && !lower.ends_with("ss") && lower.len() > 3 {
            lower[..lower.len() - 1].to_owned()
        } else {
            lower
        };
        if !out.contains(&stem) {
            out.push(stem);
        }
    }
    out
}

fn rx_pun_place_suffix() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    #[allow(clippy::expect_used)]
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\bof\s+(?:(?:the\s+)?[a-z0-9']+(?:[\s-]+[a-z0-9']+){0,2}[\s-]+(?:row|ward|parish|alley|bend|abbey|priory|wick|lane|street|court|arch|terrace|college|borough|close|nave|mews|quay|wharf|viaduct|commons|cul-de-sac|reach|hollow|crossing|junction|square|quad)|(?:the\s+)?[a-z0-9'-]{3,}(?:wick|minster|thorpe|dale|burgh|shire|ford|bridge|haven|hollow|brook))\b",
        )
        .expect("static regex")
    })
}

fn rx_pun_place_possessive() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    #[allow(clippy::expect_used)]
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(?:(?:the\s+)?[a-z0-9-]+(?:[-\s]+)(?:street|lane|ward|borough|alley|court|row|wick|cul-de-sac|gazette|lodge|bend|viaduct|close|quay|mews)'s|[a-z]{4,}(?:wick|ton|ville|burgh|ford)'s)\b",
        )
        .expect("static regex")
    })
}

fn rx_household_icon_leads() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    #[allow(clippy::expect_used)]
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(?:sisyphus|robin\s+hood|conan|drake|theseus|minotaur|icarus|midas|king\s+midas|pandora|prometheus|atlas|medusa|cerberus|ariadne|charon|orpheus|sherlock|frankenstein|dracula|godzilla|bigfoot|santa|tooth\s+fairy|grim\s+reaper|darth|yoda|gandalf|homer|bart|barbie|ken|elvis|einstein|darwin|freud|pavlov|schrodinger|schrödinger|machiavelli|nostradamus|casanova|rasputin|genghis|dalai|cleopatra|napoleon|caesar|joan\s+of\s+arc|blackbeard|pinocchio|cinderella|rapunzel|dad|mom)\b",
        )
        .expect("static regex")
    })
}

fn rx_academic_sat_jargon() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    #[allow(clippy::expect_used)]
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(?:peripatetic|epistemolog\w*|ontolog\w*|hermeneut\w*|teleolog\w*|solipsis\w*|eschatolog\w*|hagiograph\w*|casuist\w*|sublapsarian|latitudinarian|antinomian|millenarian|plenipotentiary|amanuensis|flaneur|flâneur|usufruct\w*|prolegomen\w*|weltanschauung)\b",
        )
        .expect("static regex")
    })
}

fn rx_fake_first_name() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    #[allow(clippy::expect_used)]
    RE.get_or_init(|| Regex::new(r"(?i)^[a-z\u{00e0}-\u{00ff}]{2,14},\s+").expect("static regex"))
}

fn rx_common_determiner_lead() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    #[allow(clippy::expect_used)]
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(?:a|an|the|your|our|one|just|some|someone|any|every|that|this|no|sole|first|last|old|new|patron|matron|saint|st\.|mother|father|sister|brother|heir|holder|keeper|master|minister|dean|abbot|abbess|prior|prioress|vicar|bishop|pope|chair|chief|head|senior|junior|deputy|vice|acting|founder|mayor|senator|captain|judge|clerk|bursar|assessor|auditor|notary|curator|archivist|librarian|professor|adjunct|fellow|doctor|coach|scout|guide|chef|baker|barber|tailor|carpenter|plumber|mechanic|engineer|architect|surveyor|cartographer|naturalist|oracle|prophet|poet|editor|critic|correspondent|host|emcee|star|king|queen|prince|princess|duke|duchess|lord|lady|knight|jester|spy|agent|stowaway|hermit|pilgrim|tourist|neighbor|stranger|widow|widower|bride|groom|fiance|fiancé|fiancée|ghost|vampire|robot|night|day|shop|court|guild|hall|club|house|maître|maitre)\b",
        )
        .expect("static regex")
    })
}

fn rx_bare_verb_lead() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    #[allow(clippy::expect_used)]
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:kept|still|never|always|barely|quietly|secretly)\s+[a-z]+ing\b")
            .expect("static regex")
    })
}

fn normalize_quotes_ws(s: &str) -> String {
    s.replace(['\u{2018}', '\u{2019}'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[must_use]
pub fn is_formulaic_pun_place_cliche(flat_name: &str) -> bool {
    let norm = normalize_quotes_ws(flat_name);
    rx_pun_place_suffix().is_match(&norm) || rx_pun_place_possessive().is_match(&norm)
}

#[must_use]
pub fn is_fake_first_name_vignette(flat_name: &str, is_canonical: bool) -> bool {
    if is_canonical {
        return false;
    }
    let norm = normalize_quotes_ws(flat_name).to_lowercase();
    rx_fake_first_name().is_match(&norm) && !rx_household_icon_leads().is_match(&norm)
}

#[must_use]
pub fn is_bare_proper_name_pun(flat_name: &str, is_canonical: bool) -> bool {
    if is_canonical {
        return false;
    }
    let norm = normalize_quotes_ws(flat_name)
        .trim_start_matches(['"', '\'', '\u{201c}', '\u{201d}', '\u{2018}', '\u{2019}'])
        .to_lowercase();
    if norm.contains(',') || norm.contains("'s") {
        return false;
    }
    if rx_common_determiner_lead().is_match(&norm) || rx_household_icon_leads().is_match(&norm) {
        return false;
    }
    true
}

/// Deterministic 7-frame grammatical construction classifier matching `deckRoleOptimizer.ts`.
#[must_use]
pub fn classify_role_syntactic_frame(raw_flat_name: &str) -> RoleSyntacticFrame {
    let norm = normalize_quotes_ws(raw_flat_name).to_lowercase();
    if norm.is_empty() {
        return RoleSyntacticFrame::CompactArchetypeNp;
    }
    if norm.contains('(') && norm.contains(')') {
        return RoleSyntacticFrame::ParentheticalOrAppositiveTwist;
    }
    if norm.contains(", ") {
        if rx_fake_first_name().is_match(&norm) || rx_household_icon_leads().is_match(&norm) {
            return RoleSyntacticFrame::NamedCharacterVignette;
        }
        return RoleSyntacticFrame::ParentheticalOrAppositiveTwist;
    }
    let words: Vec<&str> = norm.split_whitespace().collect();
    if words.iter().any(|w| matches!(*w, "who" | "whose" | "that"))
        || words
            .iter()
            .skip(1)
            .any(|w| w.ends_with("ing") && w.len() > 5)
    {
        return RoleSyntacticFrame::ParticipialOrRelativeClause;
    }
    if norm.contains("'s ") {
        return RoleSyntacticFrame::PossessiveGenitiveTitle;
    }
    if words.contains(&"of") {
        return RoleSyntacticFrame::GenitiveOfTitle;
    }
    if words.iter().any(|w| {
        matches!(
            *w,
            "with" | "without" | "in" | "on" | "at" | "from" | "by" | "for"
        )
    }) {
        return RoleSyntacticFrame::PrepositionalTraitPortrait;
    }
    RoleSyntacticFrame::CompactArchetypeNp
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleSlopSignal {
    PunPlaceCliche,
    FakeFirstNameVignette,
    BareProperNamePun,
    AcademicSatJargon,
    BareVerbFragment,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleLinguisticFeatures {
    pub word_count: usize,
    pub char_count: usize,
    pub syntactic_frame: RoleSyntacticFrame,
    pub content_stems: Vec<String>,
    pub slop_signals: Vec<RoleSlopSignal>,
    pub has_alliteration_or_assonance: bool,
}

impl RoleLinguisticFeatures {
    #[must_use]
    pub fn has_signal(&self, sig: RoleSlopSignal) -> bool {
        self.slop_signals.contains(&sig)
    }
}

#[must_use]
pub fn extract_role_linguistic_features(flat_name: &str) -> RoleLinguisticFeatures {
    extract_role_linguistic_features_with_canon(flat_name, false)
}

#[must_use]
pub fn extract_role_linguistic_features_with_canon(
    flat_name: &str,
    is_canonical: bool,
) -> RoleLinguisticFeatures {
    let norm = normalize_quotes_ws(flat_name);
    let words: Vec<&str> = norm.split_whitespace().collect();
    let stems = extract_content_stems(&norm);
    let mut initials: Vec<char> = stems.iter().filter_map(|s| s.chars().next()).collect();
    let orig_len = initials.len();
    initials.sort_unstable();
    initials.dedup();
    let has_allit = orig_len >= 2 && initials.len() < orig_len;

    let mut slop_signals = Vec::new();
    if is_formulaic_pun_place_cliche(&norm) {
        slop_signals.push(RoleSlopSignal::PunPlaceCliche);
    }
    if is_fake_first_name_vignette(&norm, is_canonical) {
        slop_signals.push(RoleSlopSignal::FakeFirstNameVignette);
    }
    if is_bare_proper_name_pun(&norm, is_canonical) {
        slop_signals.push(RoleSlopSignal::BareProperNamePun);
    }
    if rx_academic_sat_jargon().is_match(&norm) {
        slop_signals.push(RoleSlopSignal::AcademicSatJargon);
    }
    if rx_bare_verb_lead().is_match(&norm) {
        slop_signals.push(RoleSlopSignal::BareVerbFragment);
    }

    RoleLinguisticFeatures {
        word_count: words.len(),
        char_count: norm.chars().count(),
        syntactic_frame: classify_role_syntactic_frame(&norm),
        content_stems: stems,
        slop_signals,
        has_alliteration_or_assonance: has_allit,
    }
}

/// Computes the ontology-agency z-score gate penalizing inanimate/low-agency roles while
/// preserving expressive mythic and human characters.
#[must_use]
pub fn compute_ontology_agency_gate_z(
    ontology: RoleOntology,
    inhabitable_agency10: f64,
    is_canonical: bool,
) -> f64 {
    if is_canonical {
        return 0.0;
    }
    let floor = match ontology {
        RoleOntology::HumanVocationalAspirational => 6.8,
        RoleOntology::HumanRelationalPersona => 6.6,
        RoleOntology::MythicCreatureOrOddity => 7.2,
    };
    let deficit = (floor - inhabitable_agency10).max(0.0);
    let non_human_tax =
        if ontology == RoleOntology::MythicCreatureOrOddity && inhabitable_agency10 < 5.5 {
            0.55
        } else {
            0.0
        };
    -(0.45 * deficit + non_human_tax)
}

const ZERO_Q_EPS: f64 = 1e-6;

/// Single-category generalized KL (Bregman I-divergence) term:
///   `D_I(p || q) = p * ln(p / q) - p + q` for `p > 0, q > 0`,
///   continuous limit `D_I(0 || q) = q`, and `0` when `p == q`.
/// Strictly non-negative and convex for both under-representation (`p < q`) and
/// over-representation (`p > q`), matching `apps/lllab/src/lib/domain/roleHealth.ts`.
#[inline]
fn generalized_kl_term(p: f64, q: f64) -> f64 {
    let p = if p.is_finite() && p > 0.0 { p } else { 0.0 };
    let q = if q.is_finite() && q > 0.0 { q } else { 0.0 };
    if (p - q).abs() <= 1e-12 {
        return 0.0;
    }
    if p == 0.0 {
        return q;
    }
    let q_safe = if q > 0.0 { q } else { ZERO_Q_EPS };
    (p * (p / q_safe).ln() - p + q_safe).max(0.0)
}

/// Credible-band generalized KL (Bregman I-divergence) measuring how closely a deck's
/// category share distribution matches target credible bands `(lo, hi)` (zero penalty
/// anywhere inside `[lo, hi]`, strictly positive for both under- and over-representation,
/// and continuous at `p == 0` where `D_I(0 || lo) = lo`).
#[must_use]
pub fn credible_band_kl_divergence<K, S1, S2>(
    observed_shares: &HashMap<K, f64, S1>,
    bands: &HashMap<K, (f64, f64), S2>,
) -> f64
where
    K: Eq + std::hash::Hash,
    S1: std::hash::BuildHasher,
    S2: std::hash::BuildHasher,
{
    let mut kl = 0.0;
    for (k, &(lo, hi)) in bands {
        let lo = if lo.is_finite() && lo > 0.0 { lo } else { 0.0 };
        let hi = if hi.is_finite() && hi > lo { hi } else { lo };
        let raw_p = observed_shares.get(k).copied().unwrap_or(0.0);
        let p = if raw_p.is_finite() && raw_p > 0.0 {
            raw_p
        } else {
            0.0
        };
        let q = if p < lo {
            lo
        } else if p > hi {
            hi
        } else {
            p
        };
        kl += generalized_kl_term(p, q);
    }
    kl.max(0.0)
}
