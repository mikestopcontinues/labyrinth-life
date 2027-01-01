use super::wire::{WireSoloEvent, WireSoloModeState, WireSoloOutcome, WireSoloPhase};
use crate::error::WasmResult;
use crate::wire::{WireCardDef, WireExplorerState, WirePlacedCard, coord_key};
use lablife_rules::types::CardId;
use lablife_solo::modes::cumulative_score;
use lablife_solo::session::solo_target_points;
use lablife_solo::types::{SoloPhase, SoloState};
use serde::Serialize;
use std::collections::BTreeMap;

/// Zero-clone borrowed serialization view matching [`super::wire::WireSoloState`] field-for-field
/// so `WasmSoloSession` avoids cloning `cards_by_id`, `hand`, `crossroads_cards`, and historical
/// `wire_events` on every solo action.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
struct WireSoloStateView<'a> {
    preset_id: &'a str,
    config_label: &'a str,
    seed: &'a str,
    turn: u32,
    score: i32,
    target_points: i16,
    remaining_clock: usize,
    board: BTreeMap<String, WirePlacedCard>,
    cards_by_id: &'a BTreeMap<String, WireCardDef>,
    explorer: WireExplorerState,
    hand: &'a [CardId],
    draw_pile_count: usize,
    clock_pile_count: usize,
    discard_pile_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    discard_top: Option<CardId>,
    crossroads_cards: &'a [CardId],
    turn_played_card: bool,
    turn_moved: bool,
    sanctuary_active: bool,
    sanctuary_on_cooldown: bool,
    phase: WireSoloPhase,
    mode: WireSoloModeState,
    #[serde(skip_serializing_if = "Option::is_none")]
    outcome: Option<WireSoloOutcome>,
    action_count: usize,
    // Keep `events` last so pre-serialized `cached_events_json` can be spliced in O(1).
    events: &'a [WireSoloEvent],
}

pub(super) fn append_solo_wire_event_json(buf: &mut String, ev: &WireSoloEvent) -> WasmResult<()> {
    if !buf.is_empty() {
        buf.push(',');
    }
    let encoded = serde_json::to_string(ev)?;
    buf.push_str(&encoded);
    Ok(())
}

pub(super) fn build_solo_wire_events_cache(
    init_event: &WireSoloEvent,
    core_events: &[lablife_solo::SoloEvent],
) -> WasmResult<(Vec<WireSoloEvent>, String)> {
    let mut events = Vec::with_capacity(core_events.len() + 1);
    let mut json_buf = String::with_capacity((core_events.len() + 1).saturating_mul(128));
    append_solo_wire_event_json(&mut json_buf, init_event)?;
    events.push(init_event.clone());
    for ev in core_events {
        let mut shifted = WireSoloEvent::from(ev);
        shifted.seq += 1;
        append_solo_wire_event_json(&mut json_buf, &shifted)?;
        events.push(shifted);
    }
    Ok((events, json_buf))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn serialize_solo_state_with_cached_events(
    state: &SoloState,
    preset_id: &str,
    seed: &str,
    cards_by_id: &BTreeMap<String, WireCardDef>,
    cached_events: &[WireSoloEvent],
    cached_events_json: &str,
    action_count: usize,
    wrap_ok: bool,
) -> WasmResult<String> {
    const EMPTY_EVENTS: &[WireSoloEvent] = &[];
    const TRAILING_EMPTY_EVENTS: &str = ",\"events\":[]}";

    let board = state
        .board
        .iter()
        .map(|(&coord, placed)| (coord_key(coord), WirePlacedCard::from_core(placed)))
        .collect();
    let outcome = match state.phase {
        SoloPhase::GameOver { outcome } => Some(WireSoloOutcome::from_core(outcome)),
        SoloPhase::ChooseLead
        | SoloPhase::ChooseTurnOrder
        | SoloPhase::PlayCard { .. }
        | SoloPhase::ChoosePower { .. }
        | SoloPhase::ResolvePower { .. }
        | SoloPhase::Move { .. }
        | SoloPhase::ChooseSwapGoal { .. }
        | SoloPhase::ChooseLuckDiscard { .. } => None,
    };

    let view = WireSoloStateView {
        preset_id,
        config_label: &state.config.label,
        seed,
        turn: state.turn,
        score: cumulative_score(state),
        target_points: solo_target_points(&state.config),
        remaining_clock: state.remaining_clock(),
        board,
        cards_by_id,
        explorer: WireExplorerState::from_core(state.explorer),
        hand: &state.hand,
        draw_pile_count: state.draw_pile.len(),
        clock_pile_count: state.clock_pile.len(),
        discard_pile_count: state.discard_pile.len(),
        discard_top: state.discard_pile.last().copied(),
        crossroads_cards: &state.crossroads_cards,
        turn_played_card: state.turn_played_card,
        turn_moved: state.turn_moved,
        sanctuary_active: state.is_sanctuary_active(),
        sanctuary_on_cooldown: state.is_sanctuary_on_cooldown(),
        phase: WireSoloPhase::from_core(&state.phase),
        mode: WireSoloModeState::from_core(&state.mode, &state.config),
        outcome,
        action_count,
        events: EMPTY_EVENTS,
    };

    let mut base = serde_json::to_string(&view)?;
    if base.ends_with(TRAILING_EMPTY_EVENTS) {
        let suffix_len = cached_events_json.len() + 4;
        if wrap_ok {
            let mut out = String::with_capacity(20 + base.len() + suffix_len);
            out.push_str("{\"ok\":true,\"value\":");
            out.push_str(&base[..base.len() - 2]);
            out.push_str(cached_events_json);
            out.push_str("]}}");
            return Ok(out);
        }
        base.reserve(suffix_len);
        base.truncate(base.len() - 2);
        base.push_str(cached_events_json);
        base.push_str("]}");
        return Ok(base);
    }

    let fallback = WireSoloStateView {
        events: cached_events,
        ..view
    };
    if wrap_ok {
        Ok(serde_json::to_string(&crate::WireResult::Ok {
            ok: true,
            value: fallback,
        })?)
    } else {
        Ok(serde_json::to_string(&fallback)?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::wire::core_solo_state_to_wire;
    use super::super::{SOLO_PRESET_SHADOW_HUNT, WasmSoloSession, WireSoloState};

    #[test]
    fn cached_solo_wire_serialization_matches_owned_wire_state_across_steps_and_rewind() {
        let mut sess =
            WasmSoloSession::from_preset_inner("wasm-solo-view-parity", SOLO_PRESET_SHADOW_HUNT)
                .expect("solo session");

        let assert_parity = |s: &WasmSoloSession, include_cards: bool| {
            let streamed_json = s.state_json_inner(include_cards).expect("streamed json");
            let streamed_val: serde_json::Value =
                serde_json::from_str(&streamed_json).expect("valid json");
            let parsed_back: WireSoloState =
                serde_json::from_str(&streamed_json).expect("deserializes as WireSoloState");
            let ref_cards = if include_cards {
                parsed_back.cards_by_id.clone()
            } else {
                std::collections::BTreeMap::new()
            };
            let ref_wire = core_solo_state_to_wire(
                s.inner.state(),
                &s.preset_id,
                s.inner.seed().as_str(),
                ref_cards,
                s.wire_events.clone(),
                s.inner.action_log().len(),
            );
            let ref_val = serde_json::to_value(&ref_wire).expect("ref val");
            assert_eq!(streamed_val, ref_val);
        };

        assert_parity(&sess, true);
        assert_parity(&sess, false);

        for _ in 0..8 {
            if sess.is_game_over() {
                break;
            }
            let acts_json = sess.legal_actions_json_inner(8).expect("legal actions");
            let acts: Vec<serde_json::Value> = serde_json::from_str(&acts_json).expect("acts");
            let act_str = serde_json::to_string(&acts[0]).expect("act str");
            let res_json = sess
                .apply_action_and_state_inner(&act_str, false)
                .expect("apply_action_and_state");
            let wrapped: serde_json::Value = serde_json::from_str(&res_json).expect("wrapped");
            assert_eq!(wrapped["ok"], serde_json::json!(true));
            assert_parity(&sess, false);
        }

        let _ = sess.rewind_to_inner(2, false).expect("rewind");
        assert_parity(&sess, false);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&sess.events_json_inner().expect("events"))
                .expect("events json"),
            serde_json::to_value(&sess.wire_events).expect("wire events val")
        );
    }
}
