use labyrinth_rules::types::Power;
use labyrinth_solo::config::{
    BoardGeometry, CharmCommandTreatment, ClockCoupling, DefenseSlot, ErosionRule,
    SoloArchetypeConfig, SoloConfig,
};
use labyrinth_solo::types::{ArchetypeState, SoloAction, SoloPhase, SoloState};

/// Fixed tensor dimensions matching 2P–6P `labyrinth-ai` / Metal GPU `FastNet`.
pub const RULE_DIM: usize = 64;
pub const STATE_DIM: usize = 384;
pub const ACTION_DIM: usize = 112;
pub const MAX_CANDIDATE_ACTIONS: usize = 64;

/// Encodes `SoloConfig` into a fixed `RULE_DIM = 64` feature vector.
pub fn encode_solo_rule_features(cfg: &SoloConfig) -> [f32; RULE_DIM] {
    let mut out = [0.0f32; RULE_DIM];
    // [0..7]: archetype one-hot
    let arch_idx = match cfg.archetype {
        SoloArchetypeConfig::TheOtherYou { .. } => 0,
        SoloArchetypeConfig::ShadowHunt { .. } => 1,
        SoloArchetypeConfig::DevilsArithmetic { .. } => 2,
        SoloArchetypeConfig::NoHonorAmongThieves { .. } => 3,
        SoloArchetypeConfig::UsurpersWake { .. } => 4,
        SoloArchetypeConfig::TheFerryman { .. } => 5,
        SoloArchetypeConfig::OuroborosHex { .. } => 6,
    };
    out[arch_idx] = 1.0;

    // [8..12]: Charm/Command treatment
    out[8 + match cfg.common.charm_command {
        CharmCommandTreatment::VerbatimPawn => 0,
        CharmCommandTreatment::ModeVerb => 1,
        CharmCommandTreatment::CursedSelf => 2,
        CharmCommandTreatment::StripDeck91 => 3,
    }] = 1.0;

    // [12..16]: Erosion rule
    out[12 + match cfg.common.erosion {
        ErosionRule::None => 0,
        ErosionRule::WakeCollapse => 1,
        ErosionRule::RemoveGoalMatching => 2,
        ErosionRule::RemoveAnyUninhabited => 3,
    }] = 1.0;

    // [16..18]: Defense slot
    out[16 + match cfg.common.defense_slot {
        DefenseSlot::Sanctuary => 0,
        DefenseSlot::KnowHow => 1,
    }] = 1.0;

    // [18..22]: Board geometry
    out[18 + match cfg.common.board {
        BoardGeometry::OpenTable => 0,
        BoardGeometry::ArenaR2 => 1,
        BoardGeometry::PlaymatR3Pm9 => 2,
        BoardGeometry::PlaymatR3Pm18 => 3,
    }] = 1.0;

    // [22..25]: Clock & flags
    out[22] = match cfg.common.clock {
        ClockCoupling::DeckAsClock { deck_size } => f32::from(deck_size) / 60.0,
        ClockCoupling::SeparateClock { clock_turns } => f32::from(clock_turns) / 30.0,
    };
    out[23] = if matches!(cfg.common.clock, ClockCoupling::DeckAsClock { .. }) {
        1.0
    } else {
        0.0
    };
    out[24] = if cfg.common.restless_labyrinth {
        1.0
    } else {
        0.0
    };
    out[25] = cfg.common.greed_chain_limit.map_or(1.0, |g| f32::from(g) / 4.0);

    // [32..40]: Key archetype scalars
    match &cfg.archetype {
        SoloArchetypeConfig::TheOtherYou {
            tether_radius,
            max_sync_gap,
            goal_entries_to_bank,
            goal_quota_each,
            lives,
            ..
        } => {
            out[32] = tether_radius.map_or(0.0, |r| f32::from(r) / 6.0);
            out[33] = max_sync_gap.map_or(0.0, |g| f32::from(g) / 3.0);
            out[34] = f32::from(*goal_entries_to_bank) / 5.0;
            out[35] = f32::from(*goal_quota_each) / 6.0;
            out[36] = f32::from(*lives) / 5.0;
        }
        SoloArchetypeConfig::ShadowHunt {
            hunter_count,
            hunger_ambush,
            torches,
            target_points,
            goal_entries_to_bank,
            ..
        } => {
            out[32] = f32::from(*hunter_count) / 2.0;
            out[33] = if *hunger_ambush { 1.0 } else { 0.0 };
            out[34] = f32::from(*torches) / 5.0;
            out[35] = f32::from(*target_points) / 24.0;
            out[36] = f32::from(*goal_entries_to_bank) / 5.0;
        }
        SoloArchetypeConfig::DevilsArithmetic {
            tribute_split,
            lives,
            contradiction_target,
            ..
        } => {
            out[32] = f32::from(tribute_split[0]) / 8.0;
            out[33] = f32::from(tribute_split[1]) / 8.0;
            out[34] = f32::from(tribute_split[2]) / 8.0;
            out[35] = f32::from(*lives) / 5.0;
            out[36] = f32::from(*contradiction_target) / 6.0;
        }
        SoloArchetypeConfig::NoHonorAmongThieves {
            bank_target,
            escapes,
            lives,
            ..
        } => {
            out[32] = f32::from(*bank_target) / 16.0;
            out[33] = f32::from(*escapes) / 5.0;
            out[34] = f32::from(*lives) / 4.0;
        }
        SoloArchetypeConfig::UsurpersWake {
            market_width,
            claim_cap_per_turn,
            net_target,
            ..
        } => {
            out[32] = f32::from(*market_width) / 4.0;
            out[33] = claim_cap_per_turn.map_or(1.0, |c| f32::from(c) / 4.0);
            out[34] = f32::from(*net_target) / 15.0;
        }
        SoloArchetypeConfig::TheFerryman {
            min_separation,
            delivery_quota,
            travel_allowance,
            ..
        } => {
            out[32] = f32::from(*min_separation) / 5.0;
            out[33] = f32::from(*delivery_quota) / 6.0;
            out[34] = f32::from(*travel_allowance) / 8.0;
        }
        SoloArchetypeConfig::OuroborosHex {
            max_circuit_cards,
            lives,
            filter_single_exit_gates,
            allow_single_non_gate_revisit,
            ..
        } => {
            out[32] = f32::from(*max_circuit_cards) / 24.0;
            out[33] = f32::from(*lives) / 4.0;
            out[34] = if *filter_single_exit_gates { 1.0 } else { 0.0 };
            out[35] = if *allow_single_non_gate_revisit {
                1.0
            } else {
                0.0
            };
        }
    }
    out
}

/// Strictly **observable-only** state encoder (`STATE_DIM = 384`).
/// Never inspects `draw_pile[known_top .. len-known_bottom]`, `clock_pile`, `unseen_reserve`,
/// or unrevealed `tribute_piles` card IDs!
pub fn encode_solo_state_features(state: &SoloState) -> [f32; STATE_DIM] {
    let mut out = [0.0f32; STATE_DIM];
    // [0..12]: phase one-hot
    let phase_idx = match state.phase {
        SoloPhase::SetupAssignTributes => 0,
        SoloPhase::ChooseTurnOrder => 1,
        SoloPhase::PlayCard { .. } => 2,
        SoloPhase::ChoosePower { .. } => 3,
        SoloPhase::ResolvePower { .. } => 4,
        SoloPhase::Move { .. } => 5,
        SoloPhase::ChooseSwapGoal { .. } => 6,
        SoloPhase::ChooseLuckDiscard { .. } => 7,
        SoloPhase::ChooseOuroborosRewardRotate => 8,
        SoloPhase::ChooseCasingTheft { .. } => 9,
        SoloPhase::ChoosePeekOrder { .. } => 10,
        SoloPhase::GameOver { .. } => 11,
    };
    out[phase_idx] = 1.0;

    // [12..24]: core global observable scalars
    out[12] = state.turn as f32 / 40.0;
    out[13] = state.remaining_clock() as f32 / 48.0;
    out[14] = state.board.len() as f32 / 37.0;
    out[15] = state.hand.len() as f32 / 5.0;
    out[16] = state.discard_pile.len() as f32 / 60.0;
    out[17] = if state.is_sanctuary_active() { 1.0 } else { 0.0 };
    out[18] = if state.is_sanctuary_on_cooldown() {
        1.0
    } else {
        0.0
    };
    out[19] = if state.turn_played_card { 1.0 } else { 0.0 };
    out[20] = if state.turn_moved { 1.0 } else { 0.0 };
    out[21] = if state.turn_loud { 1.0 } else { 0.0 };
    out[22] = f32::from(state.turn_score_gained) / 4.0;
    out[23] = if state.primary_triggered_hex.is_some() {
        1.0
    } else {
        0.0
    };

    // [24..28]: primary explorer coord & facing
    out[24] = f32::from(state.explorer.pos.coord.q) / 6.0;
    out[25] = f32::from(state.explorer.pos.coord.r) / 6.0;
    out[26] = f32::from(state.explorer.pos.world_edge) / 5.0;
    out[27] = state.explorer.facing as u8 as f32;

    // [32..48]: hand power counts
    for &cid in &state.hand {
        for p in state.card(cid).powers {
            out[32 + p.index()] += 0.33;
        }
    }

    // [48..64]: board power density (public!)
    let inv_board = if state.board.is_empty() {
        0.0
    } else {
        1.0 / state.board.len() as f32
    };
    for placed in state.board.values() {
        for p in state.card(placed.card_id).powers {
            out[48 + p.index()] += inv_board;
        }
    }

    // [64..80]: discard power counts (public — supports honest card counting!)
    for &cid in &state.discard_pile {
        for p in state.card(cid).powers {
            out[64 + p.index()] += 0.1;
        }
    }

    // [80..96]: active chain powers mask
    for p in Power::ALL {
        if (state.turn_chain_powers_mask & p.bit()) != 0 {
            out[80 + p.index()] = 1.0;
        }
    }

    // [96..112]: ONLY observable top peeked deck cards (never hidden draw order!)
    let kt = state.known_top_deck_count.min(state.draw_pile.len());
    for &cid in &state.draw_pile[..kt] {
        for p in state.card(cid).powers {
            out[96 + p.index()] += 0.5;
        }
    }

    // [112..128]: ONLY observable bottom-tucked deck cards
    let len = state.draw_pile.len();
    let kb = state.known_bottom_deck_count.min(len.saturating_sub(kt));
    for &cid in &state.draw_pile[len - kb..] {
        for p in state.card(cid).powers {
            out[112 + p.index()] += 0.5;
        }
    }

    // [128..144]: public goal / contract power mask
    let goal_mask = labyrinth_solo::modes::active_goal_power_mask(state);
    for p in Power::ALL {
        if (goal_mask & p.bit()) != 0 {
            out[128 + p.index()] = 1.0;
        }
    }

    // [160..208]: archetype-specific observable state
    match &state.mode {
        ArchetypeState::OtherYou(oy) => {
            out[160] = f32::from(oy.partner.pos.coord.q) / 6.0;
            out[161] = f32::from(oy.partner.pos.coord.r) / 6.0;
            out[162] = f32::from(oy.hits_a) / 4.0;
            out[163] = f32::from(oy.hits_b) / 4.0;
            out[164] = oy.banked_a.len() as f32 / 6.0;
            out[165] = oy.banked_b.len() as f32 / 6.0;
            out[166] = f32::from(oy.lives) / 4.0;
            out[167] = if oy.lead_is_a { 1.0 } else { 0.0 };
        }
        ArchetypeState::ShadowHunt(sh) => {
            out[160] = f32::from(sh.points) / 24.0;
            out[161] = f32::from(sh.torches) / 4.0;
            out[162] = f32::from(sh.goal_hits) / 4.0;
            for (i, h) in sh.hunters.iter().take(2).enumerate() {
                out[164 + i * 2] = f32::from(h.pos.pos.coord.q) / 6.0;
                out[165 + i * 2] = f32::from(h.pos.pos.coord.r) / 6.0;
            }
        }
        ArchetypeState::DevilsArithmetic(da) => {
            for i in 0..3 {
                out[160 + i] = f32::from(da.tribute_counts[i]) / 6.0;
                out[163 + i] = f32::from(da.contradiction_scores[i]) / 5.0;
            }
            out[166] = f32::from(da.role_offset) / 3.0;
            out[167] = f32::from(da.lives) / 4.0;
        }
        ArchetypeState::NoHonor(nh) => {
            out[160] = nh.haul.len() as f32 / 6.0;
            out[161] = nh.bank.len() as f32 / 10.0;
            out[162] = f32::from(nh.delve) / 10.0;
            out[163] = f32::from(nh.bank_points) / 16.0;
            out[164] = f32::from(nh.escapes_remaining) / 4.0;
            out[165] = f32::from(nh.lives) / 3.0;
            out[166] = if nh.cased_this_turn { 1.0 } else { 0.0 };
        }
        ArchetypeState::UsurpersWake(uw) => {
            out[160] = uw.player_claimed.len() as f32 / 15.0;
            out[161] = uw.rival_claimed.len() as f32 / 15.0;
            out[162] = f32::from(uw.hazard_debt) / 8.0;
            out[163] = f32::from(uw.rival_slot) / 4.0;
            out[164] = if uw.rival_dir_right { 1.0 } else { 0.0 };
        }
        ArchetypeState::Ferryman(f) => {
            out[160] = f32::from(f.passenger_coord.q) / 6.0;
            out[161] = f32::from(f.passenger_coord.r) / 6.0;
            out[162] = f32::from(f.dest_coord.q) / 6.0;
            out[163] = f32::from(f.dest_coord.r) / 6.0;
            out[164] = if f.carrying { 1.0 } else { 0.0 };
            out[165] = f32::from(f.validation_mask) / 3.0;
            out[166] = f.delivered_fares.len() as f32 / 5.0;
            out[167] = f32::from(f.travel_allowance) / 8.0;
        }
        ArchetypeState::Ouroboros(ob) => {
            for (i, g) in ob.gate_coords.iter().enumerate() {
                out[160 + i * 2] = f32::from(g.q) / 6.0;
                out[161 + i * 2] = f32::from(g.r) / 6.0;
            }
            out[166] = f32::from(ob.lives) / 4.0;
            out[167] = if ob.reward_available { 1.0 } else { 0.0 };
        }
    }

    out
}

/// Fixed `ACTION_DIM = 112` encoding for Phase-2 GPU policy/Q-head compatibility.
pub fn encode_solo_action_features(state: &SoloState, action: SoloAction) -> [f32; ACTION_DIM] {
    let mut out = [0.0f32; ACTION_DIM];
    match action {
        SoloAction::AssignTributes { counts } => {
            out[0] = 1.0;
            out[32] = f32::from(counts[0]) / 8.0;
            out[33] = f32::from(counts[1]) / 8.0;
            out[34] = f32::from(counts[2]) / 8.0;
        }
        SoloAction::ChooseTurnOrder { play_first } => {
            out[1] = 1.0;
            out[32] = if play_first { 1.0 } else { -1.0 };
        }
        SoloAction::PlayCard {
            card_id,
            coord,
            rotation,
        } => {
            out[2] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
            out[34] = f32::from(rotation) / 5.0;
            for p in state.card(card_id).powers {
                out[48 + p.index()] = 1.0;
            }
        }
        SoloAction::PassSealedPlacement => out[3] = 1.0,
        SoloAction::ChoosePower { power } => {
            out[4] = 1.0;
            out[48 + power.index()] = 1.0;
        }
        SoloAction::DeclinePower => out[5] = 1.0,
        SoloAction::PowerFizzle => out[6] = 1.0,
        SoloAction::StepMove { branch } => {
            out[7] = 1.0;
            out[32] = branch.map_or(0.0, |b| b as u8 as f32 + 1.0) / 3.0;
        }
        SoloAction::SplitPivot { facing } => {
            out[8] = 1.0;
            out[32] = facing as u8 as f32;
        }
        SoloAction::ChooseSwapGoal { swap, .. } => {
            out[9] = 1.0;
            out[32] = if swap { 1.0 } else { 0.0 };
        }
        SoloAction::DiscardLuckCard { card_id } => {
            out[10] = 1.0;
            for p in state.card(card_id).powers {
                out[48 + p.index()] = 1.0;
            }
        }
        SoloAction::ChooseCasingTheft { keep_index } => {
            out[11] = 1.0;
            out[32] = f32::from(keep_index);
        }
        SoloAction::ChoosePeekOrder { swap_top_two } => {
            out[12] = 1.0;
            out[32] = if swap_top_two { 1.0 } else { 0.0 };
        }
        SoloAction::OuroborosFreeRotate { coord, rotation } => {
            out[13] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
            out[34] = f32::from(rotation) / 5.0;
        }
        SoloAction::OuroborosSkipRotate => out[14] = 1.0,
        SoloAction::PowerCuriosity { facing } => {
            out[15] = 1.0;
            out[32] = facing as u8 as f32;
        }
        SoloAction::PowerCharmPawn { facing, .. } => {
            out[16] = 1.0;
            out[32] = facing as u8 as f32;
        }
        SoloAction::PowerCharmSwapTributes { slot_a, slot_b } => {
            out[16] = 1.0;
            out[32] = f32::from(slot_a) / 3.0;
            out[33] = f32::from(slot_b) / 3.0;
        }
        SoloAction::PowerCharmRotateContracts { delta } => {
            out[16] = 1.0;
            out[32] = f32::from(delta);
        }
        SoloAction::PowerCharmConcealPower { power } => {
            out[16] = 1.0;
            out[48 + power.index()] = 1.0;
        }
        SoloAction::PowerCharmRivalBounce | SoloAction::PowerCharmPeekTop2 => out[16] = 1.0,
        SoloAction::PowerCharmFerryMove { coord, .. } => {
            out[16] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
        }
        SoloAction::PowerCharmRotateGate { gate_idx, delta } => {
            out[16] = 1.0;
            out[32] = f32::from(gate_idx) / 3.0;
            out[33] = f32::from(delta);
        }
        SoloAction::PowerGusto => out[17] = 1.0,
        SoloAction::PowerCommandPawn { .. }
        | SoloAction::PowerCommandSplitMove
        | SoloAction::PowerCommandSwapGateTaboo
        | SoloAction::PowerCommandSprint => out[18] = 1.0,
        SoloAction::PowerCommandRivalPlace { slot, swap_others } => {
            out[18] = 1.0;
            out[32] = f32::from(slot) / 4.0;
            out[33] = if swap_others { 1.0 } else { 0.0 };
        }
        SoloAction::PowerCommandFerryMove2 { coord, .. } => {
            out[18] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
        }
        SoloAction::PowerCommandTeleportGate {
            gate_idx,
            portal_edge,
        } => {
            out[18] = 1.0;
            out[32] = f32::from(gate_idx) / 3.0;
            out[33] = f32::from(portal_edge) / 5.0;
        }
        SoloAction::PowerStealth { dest, .. } => {
            out[19] = 1.0;
            out[32] = f32::from(dest.coord.q) / 6.0;
            out[33] = f32::from(dest.coord.r) / 6.0;
        }
        SoloAction::PowerLogic { coord, rotation } => {
            out[20] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
            out[34] = f32::from(rotation) / 5.0;
        }
        SoloAction::PowerBrawn { from, to, rotation } => {
            out[21] = 1.0;
            out[32] = f32::from(from.q) / 6.0;
            out[33] = f32::from(from.r) / 6.0;
            out[34] = f32::from(to.q) / 6.0;
            out[35] = f32::from(to.r) / 6.0;
            out[36] = f32::from(rotation) / 5.0;
        }
        SoloAction::PowerDeviance {
            coord_a, coord_b, ..
        } => {
            out[22] = 1.0;
            out[32] = f32::from(coord_a.q) / 6.0;
            out[33] = f32::from(coord_a.r) / 6.0;
            out[34] = f32::from(coord_b.q) / 6.0;
            out[35] = f32::from(coord_b.r) / 6.0;
        }
        SoloAction::PowerCreativity {
            hand_card_id,
            target,
            ..
        } => {
            out[23] = 1.0;
            out[32] = f32::from(target.q) / 6.0;
            out[33] = f32::from(target.r) / 6.0;
            for p in state.card(hand_card_id).powers {
                out[48 + p.index()] = 1.0;
            }
        }
        SoloAction::PowerKnowHow { coord } => {
            out[24] = 1.0;
            out[32] = f32::from(coord.q) / 6.0;
            out[33] = f32::from(coord.r) / 6.0;
        }
        SoloAction::PowerSanctuary => out[25] = 1.0,
        SoloAction::PowerLuck => out[26] = 1.0,
        SoloAction::PowerPhilosophy { hand_card_id, slot } => {
            out[27] = 1.0;
            out[32] = f32::from(slot) / 3.0;
            for p in state.card(hand_card_id).powers {
                out[48 + p.index()] = 1.0;
            }
        }
        SoloAction::PowerPhilosophyPermute { slot_a, slot_b } => {
            out[27] = 1.0;
            out[32] = f32::from(slot_a) / 3.0;
            out[33] = f32::from(slot_b) / 3.0;
        }
        SoloAction::PowerFaith { power } => {
            out[28] = 1.0;
            out[48 + power.index()] = 1.0;
        }
        SoloAction::PowerWit { power } => {
            out[29] = 1.0;
            out[48 + power.index()] = 1.0;
        }
        SoloAction::PowerGreed => out[30] = 1.0,
        SoloAction::PowerLust {
            hand_card_id,
            power,
        } => {
            out[31] = 1.0;
            out[48 + power.index()] = 1.0;
            for p in state.card(hand_card_id).powers {
                out[64 + p.index()] = 1.0;
            }
        }
    }
    out
}
