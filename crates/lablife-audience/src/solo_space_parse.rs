//! Pure JSON parser mapping serialized `SoloConfig` blobs (stored in SQLite) onto their
//! exact canonical Wave-6 `MultiModeFactorSpace` `(mode_id, axis_levels)` and key strings.
//!
//! Mirrors every rejection rule in `crates/lablife-solo-train/src/bayes/space_map.rs`
//! (`is_control`, `!restless_labyrinth`, non-`DeckAsClock`, baseline fixed-field equality,
//! forbidden pairs, and exact serde `kebab-case` enum encodings).

use super::solo_space::{
    MODE_PATRON_TOUR, MODE_SHADOW_HUNT, MODE_THE_OTHER_YOU, MODE_USURPERS_WAKE,
    canonical_solo_wave6_space,
};
use serde_json::Value;
use std::collections::BTreeMap;

fn as_str<'a>(obj: &'a Value, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str)
}

fn as_bool(obj: &Value, key: &str) -> Option<bool> {
    obj.get(key).and_then(Value::as_bool)
}

fn as_bool_default(obj: &Value, key: &str, default: bool) -> Option<bool> {
    match obj.get(key) {
        None | Some(Value::Null) => Some(default),
        Some(v) => v.as_bool(),
    }
}

fn as_str_default<'a>(obj: &'a Value, key: &str, default: &'a str) -> Option<&'a str> {
    match obj.get(key) {
        None | Some(Value::Null) => Some(default),
        Some(v) => v.as_str(),
    }
}

fn as_u8(obj: &Value, key: &str) -> Option<u8> {
    let n = obj.get(key)?.as_u64()?;
    u8::try_from(n).ok()
}

fn as_u8_default(obj: &Value, key: &str, default: u8) -> Option<u8> {
    match obj.get(key) {
        None | Some(Value::Null) => Some(default),
        Some(v) => u8::try_from(v.as_u64()?).ok(),
    }
}

fn as_i16(obj: &Value, key: &str) -> Option<i16> {
    let n = obj.get(key)?.as_i64()?;
    i16::try_from(n).ok()
}

fn is_null_or_absent(obj: &Value, key: &str) -> bool {
    matches!(obj.get(key), None | Some(Value::Null))
}

fn parse_deck_as_clock(common: &Value) -> Option<u8> {
    let clock = common.get("clock")?.as_object()?;
    if clock.len() != 1 {
        return None;
    }
    let inner = clock.get("deck-as-clock")?.as_object()?;
    let n = inner.get("deck_size")?.as_u64()?;
    u8::try_from(n).ok()
}

fn parse_common_wave6(root: &Value) -> Option<(u8, &str)> {
    if as_bool(root, "is_control")? {
        return None;
    }
    let common = root.get("common")?;
    if !as_bool(common, "restless_labyrinth")? {
        return None;
    }
    if as_str(common, "charm_command")? != "verbatim-pawn"
        || as_str(common, "defense_slot")? != "sanctuary"
        || as_str(common, "board")? != "open-table"
        || as_u8(common, "greed_chain_limit")? != 1
        || as_str(common, "luck_mode")? != "draw2-keep3-return-bottom"
        || as_str(common, "turn_order")? != "play-then-move"
        || !as_bool(common, "starting_flower")?
    {
        return None;
    }
    let erosion = as_str(common, "erosion")?;
    let deck_size = parse_deck_as_clock(common)?;
    Some((deck_size, erosion))
}

fn validate_in_space(mode_id: &str, levels: &BTreeMap<String, String>) -> Option<()> {
    let space = canonical_solo_wave6_space();
    let mode = space.modes.iter().find(|m| m.mode_id == mode_id)?;
    if levels.len() != mode.axes.len() {
        return None;
    }
    for ax in mode.axes {
        let got = levels.get(ax.name)?;
        if !ax.options.iter().any(|o| o.value == got.as_str()) {
            return None;
        }
    }
    for &(ax_a, lv_a, ax_b, lv_b) in mode.forbidden_pairs {
        if levels.get(ax_a).map(String::as_str) == Some(lv_a)
            && levels.get(ax_b).map(String::as_str) == Some(lv_b)
        {
            return None;
        }
    }
    Some(())
}

fn insert_pair(map: &mut BTreeMap<String, String>, k: &str, v: impl Into<String>) {
    map.insert(k.to_owned(), v.into());
}

fn parse_shadow_hunt(
    arch: &Value,
    deck_size: u8,
    erosion: &str,
) -> Option<BTreeMap<String, String>> {
    if erosion != "none"
        || as_u8(arch, "hunter_count")? != 1
        || as_bool(arch, "hunger_ambush")?
        || as_str_default(arch, "strike_relocation", "farthest")? != "stay-put-stun1"
        || as_bool_default(arch, "stalker_signature", false)?
        || as_str_default(arch, "predator_mode", "classic")? != "the-gaze"
        || as_bool_default(arch, "dare_bonus", false)?
        || as_str_default(arch, "stalker_bounty", "none")? != "none"
        || !as_bool_default(arch, "gaze_dare", false)?
    {
        return None;
    }
    let hm = match as_str(arch, "hunter_motion")? {
        "always-one-hex-toward" => "always-1",
        "clockwork-pursue" => "clockwork-pursue",
        "score-triggered-one-hex" => "score-1",
        _ => return None,
    };
    let sev = match as_str(arch, "strike_severity")? {
        "one-torch-only" => "torch-only",
        "one-torch-minus1" => "torch-minus1",
        _ => return None,
    };
    let mut map = BTreeMap::new();
    insert_pair(&mut map, "deck_size", deck_size.to_string());
    insert_pair(
        &mut map,
        "goal_entries_to_bank",
        as_u8(arch, "goal_entries_to_bank")?.to_string(),
    );
    insert_pair(&mut map, "hunter_motion", hm);
    insert_pair(
        &mut map,
        "open_goal_count",
        as_u8_default(arch, "open_goal_count", 1)?.to_string(),
    );
    insert_pair(
        &mut map,
        "stalker_stun_on_match",
        as_bool_default(arch, "stalker_stun_on_match", false)?.to_string(),
    );
    insert_pair(&mut map, "strike_severity", sev);
    insert_pair(
        &mut map,
        "target_points",
        as_i16(arch, "target_points")?.to_string(),
    );
    insert_pair(&mut map, "torches", as_u8(arch, "torches")?.to_string());
    Some(map)
}

fn parse_usurpers_wake(
    arch: &Value,
    deck_size: u8,
    erosion: &str,
) -> Option<BTreeMap<String, String>> {
    if !as_bool_default(arch, "auditor_spotlight", false)?
        || as_str(arch, "rival_motion")? != "bounce"
        || as_u8(arch, "claim_cap_per_turn")? != 1
        || as_str(arch, "rival_sanctuary")? != "embargo"
        || as_i16(arch, "net_target")? != 10
        || as_str_default(arch, "coup", "none")? != "none"
    {
        return None;
    }
    let er = match erosion {
        "none" => "none",
        "wake-collapse" => "wake-collapse",
        _ => return None,
    };
    let rbm = match as_str_default(arch, "rival_board_mode", "off-board-market")? {
        "clockwork-advance-gap-pause" => "gap-pause",
        "clockwork-advance" => "advance",
        "hex-arrow-seek-fast" => "seek-fast",
        _ => return None,
    };
    let obs = match as_str_default(arch, "obsession", "none")? {
        "fixed-redirect-deny-stun" => "fixed-stun",
        "none" => "none",
        _ => return None,
    };
    let mut map = BTreeMap::new();
    insert_pair(&mut map, "deck_size", deck_size.to_string());
    insert_pair(&mut map, "erosion", er);
    insert_pair(
        &mut map,
        "market_width",
        as_u8(arch, "market_width")?.to_string(),
    );
    insert_pair(&mut map, "obsession", obs);
    insert_pair(
        &mut map,
        "restless_burn_cards",
        as_u8_default(arch, "restless_burn_cards", 1)?.to_string(),
    );
    insert_pair(&mut map, "rival_board_mode", rbm);
    insert_pair(
        &mut map,
        "rival_race_target",
        as_u8(arch, "rival_race_target")?.to_string(),
    );
    insert_pair(
        &mut map,
        "rival_starting_claims",
        as_u8_default(arch, "rival_starting_claims", 0)?.to_string(),
    );
    insert_pair(
        &mut map,
        "win_race_target",
        as_u8(arch, "win_race_target")?.to_string(),
    );
    Some(map)
}

fn parse_the_other_you(
    arch: &Value,
    deck_size: u8,
    erosion: &str,
) -> Option<BTreeMap<String, String>> {
    let zero_death_burn = as_u8_default(arch, "zero_death_burn_cards", 0)?;
    let expected_lives = if zero_death_burn == 0 { 3 } else { 4 };
    if erosion != "none"
        || !is_null_or_absent(arch, "tether_radius")
        || !is_null_or_absent(arch, "max_sync_gap")
        || as_str(arch, "cadence")? != "both5"
        || as_u8(arch, "goal_entries_to_bank")? != 2
        || as_u8(arch, "lives")? != expected_lives
        || !as_bool_default(arch, "choose_lead", false)?
        || as_bool_default(arch, "mentor_persona", false)?
        || as_bool_default(arch, "spent_reunion", false)?
    {
        return None;
    }
    let syn = match as_str_default(arch, "synergy", "none")? {
        "twin-sightline" => "twin-sightline",
        "cross-twin-resonance" => "cross-twin",
        _ => return None,
    };
    let coll = match as_str_default(arch, "collision_rule", "lose-life")? {
        "swap-goals" => "swap-goals",
        "lose-life" => "lose-life",
        _ => return None,
    };
    let mut map = BTreeMap::new();
    insert_pair(&mut map, "collision_rule", coll);
    insert_pair(&mut map, "deck_size", deck_size.to_string());
    insert_pair(
        &mut map,
        "follow_steps",
        as_u8_default(arch, "follow_steps", 5)?.to_string(),
    );
    insert_pair(
        &mut map,
        "goal_quota_each",
        as_u8(arch, "goal_quota_each")?.to_string(),
    );
    insert_pair(
        &mut map,
        "muse_on_bank",
        as_bool_default(arch, "muse_on_bank", false)?.to_string(),
    );
    insert_pair(&mut map, "synergy", syn);
    insert_pair(
        &mut map,
        "zero_death_burn_cards",
        zero_death_burn.to_string(),
    );
    Some(map)
}

fn parse_patron_scoring(val: Option<&Value>) -> Option<&'static str> {
    match val {
        None | Some(Value::Null) => Some("strict"),
        Some(Value::String(s)) => match s.as_str() {
            "strict-sightline" => Some("strict"),
            "dual-lens" => Some("dual-lens"),
            _ => None,
        },
        Some(Value::Object(obj)) => {
            if obj.len() != 1 {
                return None;
            }
            let cap = obj.get("distance-scaled")?.get("cap")?.as_u64()?;
            match cap {
                2 => Some("panorama-2"),
                3 => Some("panorama-3"),
                _ => None,
            }
        }
        Some(_) => None,
    }
}

fn parse_patron_tour(
    arch: &Value,
    deck_size: u8,
    erosion: &str,
) -> Option<BTreeMap<String, String>> {
    if erosion != "none" || as_u8_default(arch, "taste_bonus_pts", 1)? != 1 {
        return None;
    }
    let mot = match as_str_default(arch, "motion", "rotate60-cw")? {
        "wandering-celebrity" => "wandering",
        "rotate60-cw" => "rotate-60",
        _ => return None,
    };
    let scoring = parse_patron_scoring(arch.get("scoring"))?;
    let mut map = BTreeMap::new();
    insert_pair(&mut map, "deck_size", deck_size.to_string());
    insert_pair(
        &mut map,
        "diva_selfie",
        as_bool_default(arch, "diva_selfie", false)?.to_string(),
    );
    insert_pair(&mut map, "motion", mot);
    insert_pair(
        &mut map,
        "open_commissions",
        as_u8(arch, "open_commissions")?.to_string(),
    );
    insert_pair(
        &mut map,
        "restless_burn_cards",
        as_u8_default(arch, "restless_burn_cards", 1)?.to_string(),
    );
    insert_pair(&mut map, "scoring", scoring);
    insert_pair(
        &mut map,
        "target_points",
        as_i16(arch, "target_points")?.to_string(),
    );
    insert_pair(
        &mut map,
        "taste_persona",
        as_bool_default(arch, "taste_persona", false)?.to_string(),
    );
    Some(map)
}

/// Parses a serialized `SoloConfig` JSON blob into its canonical Wave-6
/// `(mode_id, sorted axis_levels)` tuple, returning `None` for control, ablation, or
/// out-of-grid configurations (exact parity with `space_map.rs::solo_config_to_cell`).
#[must_use]
pub fn solo_config_json_to_wave6_parts(
    config_json: &str,
) -> Option<(&'static str, BTreeMap<String, String>)> {
    let root: Value = serde_json::from_str(config_json).ok()?;
    let (deck_size, erosion) = parse_common_wave6(&root)?;
    let arch = root.get("archetype")?;
    let (mode_id, levels) = match as_str(arch, "archetype")? {
        MODE_SHADOW_HUNT => (
            MODE_SHADOW_HUNT,
            parse_shadow_hunt(arch, deck_size, erosion)?,
        ),
        MODE_USURPERS_WAKE => (
            MODE_USURPERS_WAKE,
            parse_usurpers_wake(arch, deck_size, erosion)?,
        ),
        MODE_THE_OTHER_YOU => (
            MODE_THE_OTHER_YOU,
            parse_the_other_you(arch, deck_size, erosion)?,
        ),
        MODE_PATRON_TOUR => (
            MODE_PATRON_TOUR,
            parse_patron_tour(arch, deck_size, erosion)?,
        ),
        _ => return None,
    };
    validate_in_space(mode_id, &levels)?;
    Some((mode_id, levels))
}

/// Parses a serialized `SoloConfig` JSON blob into its canonical `MultiModeFactorSpace`
/// key `"{mode_id}:{sorted axis=level|...}"`.
#[must_use]
pub fn solo_config_json_to_wave6_key(config_json: &str) -> Option<String> {
    let (mode_id, levels) = solo_config_json_to_wave6_parts(config_json)?;
    let mut key = String::with_capacity(mode_id.len() + 96);
    key.push_str(mode_id);
    key.push(':');
    for (idx, (ax, lv)) in levels.iter().enumerate() {
        if idx > 0 {
            key.push('|');
        }
        key.push_str(ax);
        key.push('=');
        key.push_str(lv);
    }
    Some(key)
}
