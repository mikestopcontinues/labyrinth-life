use crate::encoder::ctx::SoloActionEncodeCtx;
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{CardId, HexCoord, Power};
use lablife_solo::board::sightline_ray;
use lablife_solo::config::{SoloArchetypeConfig, UsurperObsession};
use lablife_solo::engine::is_power_live;
use lablife_solo::types::{ArchetypeState, SoloState};

/// Computes `(positive_goal_mask, hazard_poison_mask, secondary_mask)` cleanly without conflating
/// distinct targets (fixes Carbon High's `encoder.rs` blocker!).
pub(super) fn observable_target_masks(state: &SoloState) -> (u16, u16, u16) {
    match (&state.config.archetype, &state.mode) {
        (SoloArchetypeConfig::TheOtherYou { .. }, ArchetypeState::OtherYou(oy)) => {
            // Zero out a Spent Twin's Goal mask so heuristics immediately prioritize Reunion / sibling bank!
            let ma = if oy.spent_a {
                0
            } else {
                oy.goal_a.map_or(0, |id| state.card(id).power_mask())
            };
            let mb = if oy.spent_b {
                0
            } else {
                oy.goal_b.map_or(0, |id| state.card(id).power_mask())
            };
            (ma, 0, mb)
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                open_goal_count,
                goal_entries_to_bank,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => {
            let bank_blocked = *open_goal_count >= 2 && sh.banked_this_turn;
            let gm = sh
                .goals
                .iter()
                .enumerate()
                .filter(|&(i, _)| {
                    !bank_blocked
                        || sh.goal_hits.get(i).copied().unwrap_or(0)
                            < goal_entries_to_bank.saturating_sub(1)
                })
                .filter_map(|(_, g)| *g)
                .fold(0u16, |acc, id| acc | state.card(id).power_mask());
            let sec = if let Some(sp) = sh.stalker_persona {
                state.card(sp).power_mask()
            } else {
                state
                    .crossroads_cards
                    .iter()
                    .fold(0u16, |acc, &c| acc | state.card(c).power_mask())
            };
            (gm, 0, sec)
        }
        (
            SoloArchetypeConfig::UsurpersWake { obsession, .. },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            let mut open_mask = 0u16;
            for (i, slot) in uw.slots.iter().enumerate() {
                if !uw.protected_this_turn[i]
                    && let Some(cid) = slot
                {
                    open_mask |= state.card(*cid).power_mask();
                }
            }
            let obs_card = match obsession {
                UsurperObsession::LivingObsession => {
                    uw.rival_claimed.last().copied().or(uw.usurper_persona)
                }
                UsurperObsession::FixedRedirectDenyStun => uw.usurper_persona,
                UsurperObsession::None => None,
            };
            let sec_mask = if let Some(oc) = obs_card {
                state.card(oc).power_mask()
            } else {
                uw.slots
                    .get(uw.rival_slot as usize)
                    .and_then(|s| *s)
                    .map_or(0, |cid| state.card(cid).power_mask())
            };
            (open_mask, 0, sec_mask)
        }
        (SoloArchetypeConfig::PatronTour { .. }, ArchetypeState::PatronTour(pt)) => {
            let cm = pt
                .commissions
                .iter()
                .flatten()
                .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
            let sec = pt.taste_persona.map_or(0, |tp| state.card(tp).power_mask());
            (cm, 0, sec)
        }
        _ => (0, 0, 0),
    }
}

/// Returns the primary geometric navigation destination for spatial solo archetypes.
pub(super) fn primary_nav_target(state: &SoloState) -> Option<HexCoord> {
    match (&state.config.archetype, &state.mode) {
        (_, ArchetypeState::OtherYou(oy)) => Some(if oy.lead_is_a {
            oy.partner.pos.coord
        } else {
            state.explorer.pos.coord
        }),
        (_, ArchetypeState::PatronTour(pt)) => {
            let exp_c = state.explorer.pos.coord;
            let comm_mask = pt
                .commissions
                .iter()
                .flatten()
                .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
            let (ray, ext) = sightline_ray(
                &state.board,
                pt.patron.pos.coord,
                pt.patron_edge,
                state.config.common.board.playmat_spec(),
            );
            // Prefer nearest Commission-matching hex inside Patron's Sightline ray, else nearest ray hex / extension!
            ray.as_slice()
                .iter()
                .copied()
                .filter(|&c| {
                    state
                        .board
                        .get(&c)
                        .is_some_and(|p| (state.card(p.card_id).power_mask() & comm_mask) != 0)
                })
                .min_by_key(|&c| hex_distance(exp_c, c))
                .or_else(|| {
                    ray.as_slice()
                        .iter()
                        .copied()
                        .min_by_key(|&c| hex_distance(exp_c, c))
                })
                .or(ext)
                .or(Some(pt.patron.pos.coord))
        }
        (
            SoloArchetypeConfig::UsurpersWake {
                auditor_spotlight: true,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if let Some(rp) = uw.rival_pawn {
                let exp_c = state.explorer.pos.coord;
                let open_mask = uw
                    .slots
                    .iter()
                    .flatten()
                    .fold(0u16, |acc, &id| acc | state.card(id).power_mask());
                let (ray, _) = sightline_ray(
                    &state.board,
                    rp.pos.coord,
                    uw.rival_edge,
                    state.config.common.board.playmat_spec(),
                );
                ray.as_slice()
                    .iter()
                    .copied()
                    .filter(|&c| {
                        state
                            .board
                            .get(&c)
                            .is_some_and(|p| (state.card(p.card_id).power_mask() & open_mask) != 0)
                    })
                    .min_by_key(|&c| hex_distance(exp_c, c))
            } else {
                None
            }
        }
        (_, ArchetypeState::ShadowHunt(_) | ArchetypeState::UsurpersWake(_)) => None,
    }
}

/// Computes causal Persona target union (`PatronTour` Taste-matched Commissions, `UsurpersWake`
/// Obsessed Contracts, `ShadowHunt` `S5` Stalker-matched Open Goals, `TheOtherYou` `O5` Muse-matched
/// active Goals) — fixes `PlayCard` `out[93]` raw-persona blindspot!
pub(crate) fn causal_persona_target_mask(state: &SoloState) -> u16 {
    match (&state.config.archetype, &state.mode) {
        (_, ArchetypeState::PatronTour(pt)) => pt.taste_persona.map_or(0u16, |tp| {
            let tp_m = state.card(tp).power_mask();
            pt.commissions
                .iter()
                .flatten()
                .map(|&cid| state.card(cid).power_mask())
                .filter(|&m| (m & tp_m) != 0)
                .fold(0u16, |acc, m| acc | m)
        }),
        (_, ArchetypeState::UsurpersWake(uw)) => uw.usurper_persona.map_or(0u16, |up| {
            let up_m = state.card(up).power_mask();
            uw.slots
                .iter()
                .flatten()
                .map(|&cid| state.card(cid).power_mask())
                .filter(|&m| (m & up_m) != 0)
                .fold(0u16, |acc, m| acc | m)
        }),
        (
            SoloArchetypeConfig::ShadowHunt {
                stalker_stun_on_match: true,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) => sh.stalker_persona.map_or(0u16, |sp| {
            let sp_m = state.card(sp).power_mask();
            sh.goals
                .iter()
                .flatten()
                .map(|&cid| state.card(cid).power_mask())
                .filter(|&m| (m & sp_m) != 0)
                .fold(0u16, |acc, m| acc | m)
        }),
        (_, ArchetypeState::ShadowHunt(sh)) => sh
            .stalker_persona
            .map_or(0u16, |sp| state.card(sp).power_mask()),
        (
            SoloArchetypeConfig::TheOtherYou {
                muse_on_bank: true, ..
            },
            ArchetypeState::OtherYou(oy),
        ) => oy.mentor_persona.map_or(0u16, |mp| {
            let mp_m = state.card(mp).power_mask();
            let mut acc = 0u16;
            for gid in [oy.goal_a, oy.goal_b].into_iter().flatten() {
                let gm = state.card(gid).power_mask();
                if (gm & mp_m) != 0 {
                    acc |= gm;
                }
            }
            acc
        }),
        (_, ArchetypeState::OtherYou(oy)) => oy
            .mentor_persona
            .map_or(0u16, |mp| state.card(mp).power_mask()),
    }
}

/// Returns true if `card_id` carries live `Charm` (or `Faith`/`Wit`/`Lust` while `Charm` is live).
pub(super) fn card_can_invoke_live_charm(state: &SoloState, card_id: CardId) -> bool {
    if !is_power_live(state, Power::Charm) {
        return false;
    }
    state.card(card_id).powers.iter().any(|&p| {
        (p == Power::Charm)
            || (matches!(p, Power::Faith | Power::Wit | Power::Lust) && is_power_live(state, p))
    })
}

/// Memoized variant of `card_can_invoke_live_charm` reusing `SoloActionEncodeCtx`'s `is_power_live` cache.
pub(super) fn card_can_invoke_live_charm_with_ctx(
    state: &SoloState,
    ctx: &SoloActionEncodeCtx,
    card_id: CardId,
) -> bool {
    if !ctx.is_power_live(state, Power::Charm) {
        return false;
    }
    state.card(card_id).powers.iter().any(|&p| {
        (p == Power::Charm)
            || (matches!(p, Power::Faith | Power::Wit | Power::Lust) && ctx.is_power_live(state, p))
    })
}
