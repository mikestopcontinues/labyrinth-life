//! Content-stem extraction, Maze-World hapax proper-noun normalization, ontology normalization,
//! and live role tier derivation for Role Deck Health.

use std::collections::BTreeSet;

pub const ROLE_DIMENSIONS: [&str; 5] = [
    "ontology",
    "worldLayer",
    "register",
    "comedicDevice",
    "humanDomain",
];

const MYTHIC_CREATURE_OR_ODDITY: &str = "mythic_creature_or_oddity";

const STOPWORDS: &[&str] = &[
    "a",
    "after",
    "all",
    "an",
    "and",
    "another",
    "any",
    "anyone",
    "anything",
    "at",
    "back",
    "before",
    "best",
    "better",
    "between",
    "but",
    "by",
    "could",
    "dead",
    "else",
    "end",
    "everyone",
    "everything",
    "fellow",
    "first",
    "for",
    "found",
    "free",
    "from",
    "good",
    "guy",
    "half",
    "her",
    "high",
    "higher",
    "his",
    "in",
    "into",
    "its",
    "just",
    "last",
    "late",
    "least",
    "life",
    "live",
    "local",
    "long",
    "lost",
    "made",
    "make",
    "man",
    "men",
    "most",
    "move",
    "mover",
    "moving",
    "new",
    "nobody",
    "non",
    "not",
    "nothing",
    "of",
    "old",
    "on",
    "one",
    "only",
    "or",
    "other",
    "our",
    "over",
    "own",
    "paid",
    "plus",
    "pro",
    "right",
    "self",
    "short",
    "should",
    "some",
    "someone",
    "something",
    "take",
    "taking",
    "that",
    "the",
    "their",
    "this",
    "three",
    "time",
    "to",
    "true",
    "truly",
    "turn",
    "turned",
    "two",
    "under",
    "very",
    "who",
    "whose",
    "will",
    "with",
    "without",
    "woman",
    "work",
    "worker",
    "working",
    "would",
    "wrong",
    "you",
    "your",
];

const CONTRACTIONS: &[&str] = &[
    "aren't",
    "can't",
    "couldn't",
    "didn't",
    "doesn't",
    "don't",
    "hadn't",
    "hasn't",
    "haven't",
    "here's",
    "isn't",
    "it's",
    "let's",
    "shouldn't",
    "that's",
    "there's",
    "wasn't",
    "weren't",
    "what's",
    "who's",
    "won't",
    "wouldn't",
];

const LORE_PHRASES: &[(&str, &str)] = &[
    ("labyrinth life university", " lore_llu "),
    ("hallball", " lore_hallball "),
    ("old mazonian", " lore_mazonia "),
    ("old mazonia", " lore_mazonia "),
    ("mazonian", " lore_mazonia "),
    ("mazonia", " lore_mazonia "),
    ("mazeton", " lore_mazeton "),
    ("new mazeland", " lore_mazeland "),
    ("mazeland", " lore_mazeland "),
    ("mazeman industries", " lore_mazeman "),
    ("mazeman", " lore_mazeman "),
    ("brawntown", " lore_brawntown "),
    ("leftward province", " lore_leftward_province "),
    ("exit-seekers society", " lore_exit_seekers "),
    ("exit seekers society", " lore_exit_seekers "),
    ("exit-seekers", " lore_exit_seekers "),
    ("exit seekers", " lore_exit_seekers "),
    ("junior maze explorers", " lore_junior_maze_explorers "),
    ("gingerbread hallways", " lore_gingerbread_hallways "),
    ("whose maze is this anyway", " lore_whose_maze_show "),
    ("critical maze theory", " lore_critical_maze_theory "),
    ("maze pope", " lore_maze_pope "),
];

#[inline]
fn is_stopword(word: &str) -> bool {
    STOPWORDS.binary_search(&word).is_ok()
}

/// Generic spatial/occupational nouns allowed >1× across 120 cards; specific named
/// Maze-World places and institutions remain strictly hapax (`allowance = 1`).
#[must_use]
pub fn lore_stem_allowance(stem: &str) -> usize {
    match stem {
        "maze" => 5,
        "quadrangle" | "corridor" | "hallway" | "shortcut" | "detour" | "theseus" | "professor"
        | "minister" => 2,
        _ => 1,
    }
}

/// Normalizes legacy non-human ontology slugs onto `mythic_creature_or_oddity`.
#[must_use]
pub fn normalize_ontology_slug(slug: &str) -> &str {
    match slug {
        "mythic_creature_or_oddity"
        | "sentient_mythic_or_anthropomorphic_agent"
        | "low_agency_creature"
        | "inanimate_object_or_abstract"
        | "nonhuman_creature_entity" => MYTHIC_CREATURE_OR_ODDITY,
        other => other,
    }
}

/// Derives a role's live quality tier from its active `0..=100` composite score.
#[must_use]
pub fn derive_live_role_tier(score100: f64) -> &'static str {
    if score100 >= 80.0 {
        "top_classic"
    } else if score100 >= 65.0 {
        "solid_keeper"
    } else if score100 >= 50.0 {
        "borderline_polish"
    } else {
        "consensus_iterate"
    }
}

#[inline]
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn replace_whole_phrase(haystack: &str, needle: &str, replacement: &str) -> String {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return haystack.to_owned();
    }
    let mut out = String::with_capacity(haystack.len());
    let mut i = 0;
    while i < h.len() {
        if i + n.len() <= h.len() && &h[i..i + n.len()] == n {
            let left_ok = i == 0 || !is_word_byte(h[i - 1]);
            let right_idx = i + n.len();
            let right_ok = right_idx == h.len() || !is_word_byte(h[right_idx]);
            if left_ok && right_ok {
                out.push_str(replacement);
                i = right_idx;
                continue;
            }
        }
        let ch = haystack[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn replace_llu_acronyms(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let left_ok = i == 0 || !is_word_byte(bytes[i - 1]);
        if left_ok && bytes[i] == b'l' {
            let mut j = i + 1;
            if j < bytes.len() && bytes[j] == b'.' {
                j += 1;
            }
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'l' {
                j += 1;
                if j < bytes.len() && bytes[j] == b'.' {
                    j += 1;
                }
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'u' {
                    j += 1;
                    if j < bytes.len() && bytes[j] == b'.' {
                        j += 1;
                    }
                    let right_ok = j == bytes.len() || !is_word_byte(bytes[j]);
                    if right_ok {
                        out.push_str(" lore_llu ");
                        i = j;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Extracts normalized whole-word content stems from a role's active display copy,
/// normalizing canonical Maze-World proper nouns into `lore_*` tokens without splitting
/// contractions or keeping possessive `'s`.
#[must_use]
pub fn extract_role_content_stems(text: &str) -> Vec<String> {
    let flat: String = text
        .replace(['\u{2018}', '\u{2019}'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    if flat.is_empty() {
        return Vec::new();
    }

    let mut s = flat;
    for &c in CONTRACTIONS {
        if s.contains(c) {
            s = replace_whole_phrase(&s, c, " ");
        }
    }

    s = replace_llu_acronyms(&s);
    for &(phrase, token) in LORE_PHRASES {
        if s.contains(phrase) {
            s = replace_whole_phrase(&s, phrase, token);
        }
    }
    if s.contains("n.a.s.t.y.") {
        s = s.replace("n.a.s.t.y.", "nasty");
    }

    let bytes = s.as_bytes();
    let mut no_poss = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\''
            && i + 1 < bytes.len()
            && bytes[i + 1] == b's'
            && (i + 2 == bytes.len() || !is_word_byte(bytes[i + 2]))
        {
            i += 2;
            continue;
        }
        let ch = s[i..].chars().next().unwrap_or(' ');
        no_poss.push(ch);
        i += ch.len_utf8();
    }

    let cleaned: String = no_poss
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                ' '
            }
        })
        .collect();

    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for tok in cleaned.split_whitespace() {
        if tok.len() < 3 || is_stopword(tok) {
            continue;
        }
        if tok.starts_with("lore_") {
            if seen.insert(tok.to_owned()) {
                out.push(tok.to_owned());
            }
            continue;
        }
        let stemmed = if tok.len() > 5 && (tok.ends_with("ing") || tok.ends_with("ers")) {
            &tok[..tok.len() - 3]
        } else if tok.len() > 4 && tok.ends_with("es") {
            &tok[..tok.len() - 2]
        } else if tok.len() > 4
            && tok.ends_with('s')
            && !tok.ends_with("ss")
            && !tok.ends_with("us")
        {
            &tok[..tok.len() - 1]
        } else {
            tok
        };
        if stemmed.len() >= 3 && !is_stopword(stemmed) && seen.insert(stemmed.to_owned()) {
            out.push(stemmed.to_owned());
        }
    }
    out
}
