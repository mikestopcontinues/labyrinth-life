use super::{
    WireActiveMoveContext, WireCardDef, WireExplorerState, WireGameEvent, WireGamePhase,
    WireRulesetConfig, state::core_phase_to_wire,
};
use lablife_core::{CardId, EdgeIdx};
use lablife_rules::BoardMap;
use lablife_rules::types::{AvatarAbility, GameState, HexCoord, PlacedCard, PlayerId, Power};
use serde::Serialize;
use std::borrow::Cow;
use std::collections::BTreeMap;

static EMPTY_CARDS: BTreeMap<String, WireCardDef> = BTreeMap::new();

#[inline]
pub fn empty_cards_map() -> &'static BTreeMap<String, WireCardDef> {
    &EMPTY_CARDS
}

#[inline]
fn write_i16_ascii(val: i16, buf: &mut [u8; 16], pos: &mut usize) {
    let mut mag = val.unsigned_abs();
    if val < 0 {
        buf[*pos] = b'-';
        *pos += 1;
    }
    let start = *pos;
    loop {
        buf[*pos] = b'0' + (mag % 10) as u8;
        *pos += 1;
        mag /= 10;
        if mag == 0 {
            break;
        }
    }
    buf[start..*pos].reverse();
}

#[inline]
fn format_coord_stack(c: HexCoord) -> ([u8; 16], u8) {
    let mut buf = [0u8; 16];
    let mut pos = 0usize;
    write_i16_ascii(c.q, &mut buf, &mut pos);
    buf[pos] = b',';
    pos += 1;
    write_i16_ascii(c.r, &mut buf, &mut pos);
    (buf, pos as u8)
}

/// Zero-per-card-alloc serializer for `core.board` preserving exact lexicographical `"q,r"` key
/// order matching `BTreeMap<String, WirePlacedCard>`.
pub struct WireBoardView<'a>(&'a BoardMap);

impl Serialize for WireBoardView<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut entries: Vec<([u8; 16], u8, &PlacedCard)> = Vec::with_capacity(self.0.len());
        for (&coord, placed) in self.0 {
            let (buf, len) = format_coord_stack(coord);
            entries.push((buf, len, placed));
        }
        entries.sort_unstable_by(|a, b| a.0[..a.1 as usize].cmp(&b.0[..b.1 as usize]));
        let mut map = serializer.serialize_map(Some(entries.len()))?;
        for (buf, len, placed) in entries {
            let key = core::str::from_utf8(&buf[..len as usize])
                .map_err(serde::ser::Error::custom)?;
            map.serialize_entry(key, &WirePlacedCardView::from_core(placed))?;
        }
        map.end()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePlacedCardView<'a> {
    pub card_id: CardId,
    pub coord: HexCoord,
    pub rotation: EdgeIdx,
    pub under_stack: &'a [CardId],
}

impl<'a> WirePlacedCardView<'a> {
    #[inline]
    pub fn from_core(p: &'a PlacedCard) -> Self {
        Self {
            card_id: p.card_id,
            coord: p.coord,
            rotation: p.rotation,
            under_stack: p.under_stack_slice(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePlayerStateView<'a> {
    pub id: PlayerId,
    pub name: Cow<'a, str>,
    pub control: &'a str,
    pub color: &'a str,
    pub score: i16,
    pub goal_card_id: Option<CardId>,
    pub hand: &'a [CardId],
    pub explorer: Option<WireExplorerState>,
    pub last_score_change_turn: u32,
    pub avatar_ability: AvatarAbility,
    pub avatar_charges: u8,
    pub ward_until_turn: u32,
    pub sabotage_immune_until_turn: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub perimeter_shield_coord: Option<HexCoord>,
    pub perimeter_shield_until_turn: u32,
    pub perimeter_protects_inhabitants: bool,
    pub chapters_completed: u8,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireGameStateView<'a, E: Serialize> {
    pub seed: &'a str,
    pub rng_state: u32,
    pub ruleset: &'a WireRulesetConfig,
    pub target_points: i16,
    pub cards_by_id: &'a BTreeMap<String, WireCardDef>,
    pub draw_pile: &'a [CardId],
    pub discard_pile: &'a [CardId],
    pub board: WireBoardView<'a>,
    pub players: Vec<WirePlayerStateView<'a>>,
    pub active_player_index: PlayerId,
    pub turn: u32,
    pub sudden_death: bool,
    pub reshuffles: u32,
    pub turn_moved: bool,
    pub turn_played_card: bool,
    pub turn_used_avatar: bool,
    pub pending_hand_trim: bool,
    pub bonus_move_steps: u8,
    pub crossroads_cards: &'a [CardId],
    pub market_cards: &'a [CardId],
    pub market_blind_streak: u8,
    pub pending_chapter_pivots: u8,
    pub is_twin_explorers: bool,
    pub turn_scored_coords: &'a [(PlayerId, HexCoord)],
    pub final_round_triggered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side_hustle_followup: Option<(CardId, Power, u16)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused_move: Option<WireActiveMoveContext>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deferred_greed_depth: Option<u8>,
    pub phase: WireGamePhase,
    pub events: E,
}

struct ChainedEvents<'a>(&'a [WireGameEvent], &'a [WireGameEvent]);

impl Serialize for ChainedEvents<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().chain(self.1.iter()))
    }
}

pub fn core_state_to_wire_view<'a, E: Serialize>(
    core: &'a GameState,
    seed: &'a str,
    ruleset: &'a WireRulesetConfig,
    player_meta: &'a [(String, String, String)],
    cards_by_id: &'a BTreeMap<String, WireCardDef>,
    events: E,
) -> WireGameStateView<'a, E> {
    let board = WireBoardView(&core.board);

    let players: Vec<WirePlayerStateView<'a>> = core
        .players
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (name, control, color): (Cow<'a, str>, &'a str, &'a str) =
                if let Some((n, ctrl, col)) = player_meta.get(i) {
                    if core.is_twin_explorers && player_meta.len() == 2 {
                        (Cow::Owned(format!("{n} · A")), ctrl.as_str(), col.as_str())
                    } else {
                        (Cow::Borrowed(n.as_str()), ctrl.as_str(), col.as_str())
                    }
                } else if !player_meta.is_empty() {
                    let (n, ctrl, col) = &player_meta[i % player_meta.len()];
                    if core.is_twin_explorers {
                        (Cow::Owned(format!("{n} · B")), ctrl.as_str(), col.as_str())
                    } else {
                        (Cow::Borrowed(n.as_str()), ctrl.as_str(), col.as_str())
                    }
                } else {
                    (Cow::Owned(format!("P{}", i + 1)), "human", "#888888")
                };
            WirePlayerStateView {
                id: p.id,
                name,
                control,
                color,
                score: p.score,
                goal_card_id: p.goal_card_id,
                hand: &p.hand,
                explorer: p.explorer.map(WireExplorerState::from_core),
                last_score_change_turn: p.last_score_change_turn,
                avatar_ability: p.avatar_ability,
                avatar_charges: p.avatar_charges,
                ward_until_turn: p.ward_until_turn,
                sabotage_immune_until_turn: p.sabotage_immune_until_turn,
                perimeter_shield_coord: p.perimeter_shield_coord,
                perimeter_shield_until_turn: p.perimeter_shield_until_turn,
                perimeter_protects_inhabitants: p.perimeter_protects_inhabitants,
                chapters_completed: p.chapters_completed,
            }
        })
        .collect();

    let phase = core_phase_to_wire(core, |idx| players[idx].name.as_ref());

    WireGameStateView {
        seed,
        rng_state: core.rng_state,
        ruleset,
        target_points: core.target_points,
        cards_by_id,
        draw_pile: &core.draw_pile,
        discard_pile: &core.discard_pile,
        board,
        players,
        active_player_index: core.active_player_index,
        turn: core.turn,
        sudden_death: core.sudden_death,
        reshuffles: core.telemetry.reshuffles,
        turn_moved: core.turn_moved,
        turn_played_card: core.turn_played_card,
        turn_used_avatar: core.turn_used_avatar,
        pending_hand_trim: core.pending_hand_trim,
        bonus_move_steps: core.bonus_move_steps,
        crossroads_cards: &core.crossroads_cards,
        market_cards: &core.market_cards,
        market_blind_streak: core.market_blind_streak,
        pending_chapter_pivots: core.pending_chapter_pivots,
        is_twin_explorers: core.is_twin_explorers,
        turn_scored_coords: &core.turn_scored_coords,
        final_round_triggered: core.final_round_triggered,
        side_hustle_followup: core.side_hustle_followup,
        paused_move: core.paused_move.map(WireActiveMoveContext::from_core),
        deferred_greed_depth: core.deferred_greed_depth,
        phase,
        events,
    }
}

/// Serializes `core` as a `WireGameState` JSON object (or `{"ok":true,"value":...}` envelope when
/// `wrap_ok` is `true`) with zero `Vec<WireGameEvent>` clones and `O(1)` historical event
/// serialization by splicing pre-serialized `cached_events_json` into the trailing `"events":[]}`
/// field.
#[allow(clippy::too_many_arguments)]
pub fn serialize_wire_state_with_cached_events(
    core: &GameState,
    seed: &str,
    ruleset: &WireRulesetConfig,
    player_meta: &[(String, String, String)],
    cards_by_id: &BTreeMap<String, WireCardDef>,
    cached_events: &[WireGameEvent],
    cached_events_json: &str,
    extra_events: &[WireGameEvent],
    wrap_ok: bool,
) -> Result<String, String> {
    const EMPTY_EVENTS: &[WireGameEvent] = &[];
    const TRAILING_EMPTY_EVENTS: &str = ",\"events\":[]}";

    let view = core_state_to_wire_view(core, seed, ruleset, player_meta, cards_by_id, EMPTY_EVENTS);
    let mut base = serde_json::to_string(&view).map_err(|e| e.to_string())?;
    if base.ends_with(TRAILING_EMPTY_EVENTS) {
        let extra_est = extra_events.len().saturating_mul(128);
        let suffix_len = cached_events_json.len() + extra_est + 4;
        if wrap_ok {
            let mut out = String::with_capacity(20 + base.len() + suffix_len);
            out.push_str("{\"ok\":true,\"value\":");
            out.push_str(&base[..base.len() - 2]);
            out.push_str(cached_events_json);
            let mut need_comma = !cached_events_json.is_empty();
            for ev in extra_events {
                if need_comma {
                    out.push(',');
                }
                let encoded = serde_json::to_string(ev).map_err(|e| e.to_string())?;
                out.push_str(&encoded);
                need_comma = true;
            }
            out.push_str("]}}");
            return Ok(out);
        }
        base.reserve(suffix_len);
        base.truncate(base.len() - 2);
        base.push_str(cached_events_json);
        let mut need_comma = !cached_events_json.is_empty();
        for ev in extra_events {
            if need_comma {
                base.push(',');
            }
            let encoded = serde_json::to_string(ev).map_err(|e| e.to_string())?;
            base.push_str(&encoded);
            need_comma = true;
        }
        base.push_str("]}");
        return Ok(base);
    }

    // Defensive fallback if `WireGameStateView` field ordering ever changes.
    let fallback_view = core_state_to_wire_view(
        core,
        seed,
        ruleset,
        player_meta,
        cards_by_id,
        ChainedEvents(cached_events, extra_events),
    );
    if wrap_ok {
        serde_json::to_string(&crate::WireResult::Ok {
            ok: true,
            value: fallback_view,
        })
        .map_err(|e| e.to_string())
    } else {
        serde_json::to_string(&fallback_view).map_err(|e| e.to_string())
    }
}
