use crate::board::count_outer_portals;
use crate::config::{CharmCommandTreatment, SoloArchetypeConfig};
use crate::types::{ArchetypeState, SoloPhase, SoloState};
use labyrinth_rules::graph::is_valid_tile_pos;
use labyrinth_rules::hex::hex_distance;
use labyrinth_rules::types::{CardId, HexCoord, Power};

/// Unconditional state-machine invariant verifier (active in both debug and `--release`!).
/// Returns an empty `Vec` iff every invariant holds.
pub fn assert_solo_invariants(state: &SoloState) -> Vec<String> {
    let mut violations = Vec::new();
    let expected_n = state.cards.len();
    let mut counts = vec![0u8; expected_n];
    let mut record = |id: CardId, zone: &str, violations: &mut Vec<String>| {
        if id == 0 || (id as usize) > expected_n {
            violations.push(format!("out-of-range card_id {id} in {zone}"));
            return;
        }
        counts[(id as usize) - 1] = counts[(id as usize) - 1].saturating_add(1);
    };

    for placed in state.board.values() {
        record(placed.card_id, "board", &mut violations);
        for &uid in placed.under_stack_slice() {
            record(uid, "board.under_stack", &mut violations);
        }
        if let Some(lim) = state.config.common.board.board_radius_limit()
            && hex_distance(HexCoord::ORIGIN, placed.coord) > lim
        {
            violations.push(format!(
                "board card {} at {:?} exceeds radius limit {lim}",
                placed.card_id, placed.coord
            ));
        }
    }

    for &id in &state.hand {
        record(id, "hand", &mut violations);
    }
    for &id in &state.draw_pile {
        record(id, "draw_pile", &mut violations);
    }
    for &id in &state.clock_pile {
        record(id, "clock_pile", &mut violations);
    }
    for &id in &state.discard_pile {
        record(id, "discard_pile", &mut violations);
    }
    for &id in &state.crossroads_cards {
        record(id, "crossroads", &mut violations);
    }
    for &id in state.stripped_reserve.iter() {
        record(id, "stripped_reserve", &mut violations);
    }
    for &id in state.unseen_reserve.iter() {
        record(id, "unseen_reserve", &mut violations);
    }

    if let SoloPhase::ChooseCasingTheft { options } = state.phase {
        for id in options {
            record(id, "phase.casing_options", &mut violations);
        }
    }

    // Archetype-specific card zones and state invariants.
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            if let Some(g) = oy.goal_a {
                record(g, "other_you.goal_a", &mut violations);
            }
            if let Some(g) = oy.goal_b {
                record(g, "other_you.goal_b", &mut violations);
            }
            if let Some(mp) = oy.mentor_persona {
                record(mp, "other_you.mentor_persona", &mut violations);
            }
            for &id in &oy.banked_a {
                record(id, "other_you.banked_a", &mut violations);
            }
            for &id in &oy.banked_b {
                record(id, "other_you.banked_b", &mut violations);
            }
            if !is_valid_tile_pos(&state.board, &state.cards, oy.partner.pos) {
                violations.push(format!("other_you partner on invalid pos {:?}", oy.partner.pos));
            }
        }
        ArchetypeState::ShadowHunt(sh) => {
            if sh.goals.len() != sh.goal_hits.len() {
                violations.push(format!(
                    "shadow_hunt goals len {} != goal_hits len {}",
                    sh.goals.len(),
                    sh.goal_hits.len()
                ));
            }
            for g in sh.goals.iter().flatten() {
                record(*g, "shadow_hunt.goals", &mut violations);
            }
            if let Some(sp) = sh.stalker_persona {
                record(sp, "shadow_hunt.stalker_persona", &mut violations);
            }
            for &id in &sh.banked_goals {
                record(id, "shadow_hunt.banked_goals", &mut violations);
            }
            for (i, h) in sh.hunters.iter().enumerate() {
                if !is_valid_tile_pos(&state.board, &state.cards, h.pos.pos) {
                    violations.push(format!("hunter {i} on invalid pos {:?}", h.pos.pos));
                }
                if let Some(m) = h.mislead_edge
                    && m >= 6
                {
                    violations.push(format!("hunter {i} invalid mislead_edge {m}"));
                }
                if h.gaze_edge >= 6 {
                    violations.push(format!("hunter {i} invalid gaze_edge {}", h.gaze_edge));
                }
            }
            if sh.points < 0 {
                violations.push(format!("shadow_hunt negative points {}", sh.points));
            }
        }
        ArchetypeState::DevilsArithmetic(da) => {
            for &c in &da.contracts {
                record(c, "devils_arithmetic.contracts", &mut violations);
            }
            for (i, pile) in da.tribute_piles.iter().enumerate() {
                if pile.len() != da.tribute_counts[i] as usize {
                    violations.push(format!(
                        "devils_arithmetic tribute count mismatch slot {i}: {} != {}",
                        da.tribute_counts[i],
                        pile.len()
                    ));
                }
                for &id in pile {
                    record(id, "devils_arithmetic.tribute_pile", &mut violations);
                }
            }
            if da.role_offset >= 3 {
                violations.push(format!("devils_arithmetic invalid role_offset {}", da.role_offset));
            }
            if let Some(ms) = da.muted_slot
                && ms >= 3
            {
                violations.push(format!("devils_arithmetic invalid muted_slot {ms}"));
            }
            let is_fine_print = matches!(
                state.config.archetype,
                SoloArchetypeConfig::DevilsArithmetic {
                    contract_law: crate::config::ArithmeticContractLaw::FinePrint,
                    sub_mode: crate::config::ArithmeticSubMode::ExactTribute,
                    ..
                }
            );
            for i in 0..3 {
                let c_mask = state.card(da.contracts[i]).power_mask();
                if let Some(lp) = da.locked_power[i]
                    && (c_mask & lp.bit()) == 0
                {
                    violations.push(format!(
                        "devils_arithmetic slot {i} locked_power {lp:?} not printed on contract {}",
                        da.contracts[i]
                    ));
                }
                if let Some(tp) = da.turn_locked_power[i]
                    && (c_mask & tp.bit()) == 0
                {
                    violations.push(format!(
                        "devils_arithmetic slot {i} turn_locked_power {tp:?} not printed on contract {}",
                        da.contracts[i]
                    ));
                }
                if is_fine_print && da.tribute_counts[i] == 1 && da.locked_power[i].is_none() {
                    violations.push(format!(
                        "devils_arithmetic FinePrint slot {i} at 1 tribute missing locked_power"
                    ));
                }
            }
        }
        ArchetypeState::NoHonor(nh) => {
            if let Some(g) = nh.goal {
                record(g, "no_honor.goal", &mut violations);
            }
            for v in nh.vault_slots.iter().flatten() {
                record(*v, "no_honor.vault_slots", &mut violations);
            }
            for &id in &nh.haul {
                record(id, "no_honor.haul", &mut violations);
            }
            for &id in &nh.bank {
                record(id, "no_honor.bank", &mut violations);
            }
            if let Some(w) = nh.watchman {
                if !is_valid_tile_pos(&state.board, &state.cards, w.pos) {
                    violations.push(format!("no_honor watchman on invalid pos {:?}", w.pos));
                }
                if nh.watchman_edge >= 6 {
                    violations.push(format!("no_honor invalid watchman_edge {}", nh.watchman_edge));
                }
            }
            if !state.board.contains_key(&HexCoord::ORIGIN) {
                violations.push("no_honor origin (0,0) must remain pinned on board".into());
            }
        }
        ArchetypeState::UsurpersWake(uw) => {
            for (i, slot) in uw.slots.iter().enumerate() {
                if let Some(c) = slot {
                    record(*c, "usurpers_wake.slot", &mut violations);
                }
                if i >= uw.protected_this_turn.len() || i >= uw.pending_refill.len() {
                    violations.push("usurpers_wake slot vec len mismatch".into());
                }
            }
            if let Some(up) = uw.usurper_persona {
                record(up, "usurpers_wake.usurper_persona", &mut violations);
            }
            for &id in &uw.player_claimed {
                record(id, "usurpers_wake.player_claimed", &mut violations);
            }
            for &id in &uw.rival_claimed {
                record(id, "usurpers_wake.rival_claimed", &mut violations);
            }
            if (uw.rival_slot as usize) >= uw.slots.len() {
                violations.push(format!("usurpers_wake rival_slot {} out of bounds", uw.rival_slot));
            }
            if let Some(rp) = uw.rival_pawn {
                if !is_valid_tile_pos(&state.board, &state.cards, rp.pos) {
                    violations.push(format!("usurpers_wake rival_pawn on invalid pos {:?}", rp.pos));
                }
                if uw.rival_edge >= 6 {
                    violations.push(format!("usurpers_wake invalid rival_edge {}", uw.rival_edge));
                }
            }
        }
        ArchetypeState::PatronTour(pt) => {
            for c in pt.commissions.iter().flatten() {
                record(*c, "patron_tour.commissions", &mut violations);
            }
            for &id in &pt.banked_commissions {
                record(id, "patron_tour.banked_commissions", &mut violations);
            }
            if let Some(tp) = pt.taste_persona {
                record(tp, "patron_tour.taste_persona", &mut violations);
            }
            if !is_valid_tile_pos(&state.board, &state.cards, pt.patron.pos) {
                violations.push(format!("patron_tour patron on invalid pos {:?}", pt.patron.pos));
            }
            if pt.patron_edge >= 6 {
                violations.push(format!("patron_tour invalid patron_edge {}", pt.patron_edge));
            }
            if pt.points < 0 {
                violations.push(format!("patron_tour negative points {}", pt.points));
            }
        }
        ArchetypeState::Ferryman(f) => {
            if let Some(g) = f.goal {
                record(g, "ferryman.goal", &mut violations);
            }
            for &id in &f.delivered_fares {
                record(id, "ferryman.delivered_fares", &mut violations);
            }
            if !state.board.contains_key(&f.dest_coord) {
                violations.push(format!("ferryman dest {:?} missing from board", f.dest_coord));
            }
            if !f.carrying && !state.board.contains_key(&f.passenger_coord) {
                violations.push(format!(
                    "ferryman passenger {:?} missing from board",
                    f.passenger_coord
                ));
            }
        }
        ArchetypeState::Ouroboros(ob) => {
            if let Some(g) = ob.goal {
                record(g, "ouroboros.goal", &mut violations);
            }
            for (i, &gc) in ob.gate_coords.iter().enumerate() {
                match state.board.get(&gc) {
                    None => violations.push(format!("ouroboros gate {i} at {gc:?} missing")),
                    Some(placed) => {
                        if let SoloArchetypeConfig::OuroborosHex {
                            filter_single_exit_gates: true,
                            ..
                        } = &state.config.archetype
                            && count_outer_portals(&state.card(placed.card_id).tiles) < 2
                        {
                            violations.push(format!(
                                "ouroboros gate {i} card {} has <2 outer portals",
                                placed.card_id
                            ));
                        }
                    }
                }
            }
        }
    }

    // Exact 120-card partition conservation!
    for (idx, &cnt) in counts.iter().enumerate() {
        if cnt != 1 {
            violations.push(format!("card_id {} appeared {cnt} times (expected 1)", idx + 1));
        }
    }

    // StripDeck91 check: stripped_reserve must hold exact Charm/Command cards.
    if state.config.common.charm_command == CharmCommandTreatment::StripDeck91 {
        let expected_stripped = state
            .cards
            .iter()
            .filter(|c| c.has_power(Power::Charm) || c.has_power(Power::Command))
            .count();
        if state.stripped_reserve.len() != expected_stripped {
            violations.push(format!(
                "StripDeck91 expected {expected_stripped} stripped cards, got {}",
                state.stripped_reserve.len()
            ));
        }
    } else if !state.stripped_reserve.is_empty() {
        violations.push("non-StripDeck91 config has non-empty stripped_reserve".into());
    }

    // Explorer position validity.
    if !is_valid_tile_pos(&state.board, &state.cards, state.explorer.pos) {
        violations.push(format!("explorer on invalid pos {:?}", state.explorer.pos));
    }

    // Deck knowledge bounds.
    if state.known_top_deck_count + state.known_bottom_deck_count > state.draw_pile.len() {
        violations.push(format!(
            "known deck bounds overflow: top={} + bottom={} > len={}",
            state.known_top_deck_count,
            state.known_bottom_deck_count,
            state.draw_pile.len()
        ));
    }

    // Global Sanctuary cooldown sanity.
    if let (Some(active), Some(last)) = (state.sanctuary_active_turn, state.sanctuary_last_turn)
        && active > last
    {
        violations.push(format!(
            "sanctuary_active_turn ({active}) > sanctuary_last_turn ({last})"
        ));
    }

    violations
}
