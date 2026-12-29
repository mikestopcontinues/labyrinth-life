use super::RulesLabAxes;
use super::axes::{RulesLabSpec, count_rules_weight, make_spec};
use anyhow::Result;
use std::collections::HashSet;

pub(super) fn build_mechanics_specs(specs: &mut Vec<RulesLabSpec>) -> Result<()> {
    // Decoupled standard-play engine mechanics across top Open-Table archetypes.
    let make_ax = |to: &str,
                   hz: &str,
                   vr: &str,
                   hm: &str,
                   lk: &str,
                   ss: &str,
                   sm: &str,
                   cmd: &str,
                   kho: &str,
                   de: &str,
                   toff: i16| {
        let mut ax = RulesLabAxes {
            board: "open".into(),
            turn_order: to.into(),
            hazards: hz.into(),
            void_rule: vr.into(),
            hazard_move: hm.into(),
            luck: lk.into(),
            sanctuary_slot: ss.into(),
            sanctuary_mode: sm.into(),
            command: cmd.into(),
            rules_weight: 0,
            know_how_override: kho.into(),
            deck_exhaustion: de.into(),
            target_offset: toff,
            ..Default::default()
        };
        ax.rules_weight = count_rules_weight(&ax);
        ax
    };

    let mut seen = HashSet::new();
    let mut push_unique = |ax: RulesLabAxes| -> Result<()> {
        let sp = make_spec(ax)?;
        if seen.insert(sp.id.clone()) {
            specs.push(sp);
        }
        Ok(())
    };

    // 4 core archetypes (Kit 2, Kit 1, Kit 3, Kit 4)
    let kit2 = (
        "choice",
        "physical-only",
        "optional-swap",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
    );
    let kit1 = (
        "choice",
        "canonical",
        "auto-replace",
        "stop",
        "draw2-keep3",
        "deviance",
        "perim-inhab",
        "pos3",
    );
    let kit3 = (
        "choice",
        "mismatch-only",
        "auto-replace",
        "stop",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
    );
    let kit4 = (
        "move-first",
        "physical-only",
        "optional-swap",
        "stop",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
    );
    let arch4 = [kit2, kit1, kit3, kit4];
    let arch3 = [kit2, kit1, kit3];

    // 1A. Wall-Ricochet + Void-Stop (`ricochet-walls-stop-void`) across 6 spatial contexts
    for (to, hz, vr, _, lk, ss, sm, cmd) in arch4 {
        push_unique(make_ax(
            to,
            hz,
            vr,
            "ricochet-walls-stop-void",
            lk,
            ss,
            sm,
            cmd,
            "",
            "",
            0,
        ))?;
    }
    push_unique(make_ax(
        "choice",
        "physical-only",
        "auto-replace",
        "ricochet-walls-stop-void",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "",
        0,
    ))?;
    push_unique(make_ax(
        "choice",
        "all-three",
        "optional-swap",
        "ricochet-walls-stop-void",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "",
        0,
    ))?;

    // 1B. Decoupled Command across top 3 Choice archetypes
    for (to, hz, vr, hm, lk, ss, sm, _) in arch3 {
        for cmd in ["canon5", "canon3", "pos5", "pos3", "hijack3"] {
            push_unique(make_ax(to, hz, vr, hm, lk, ss, sm, cmd, "", "", 0))?;
        }
    }

    // 1C. 1-Edit Deviance->Sanctuary + Printed Know-How (RemoveOnly) across 3 scopes x 4 archetypes
    for (to, hz, vr, hm, lk, _, _, cmd) in arch4 {
        for sm in ["self-and-perim", "perim-inhab", "perim-only"] {
            push_unique(make_ax(
                to,
                hz,
                vr,
                hm,
                lk,
                "deviance",
                sm,
                cmd,
                "remove-only",
                "",
                0,
            ))?;
        }
    }

    // 1D. Target Point Ladder (T-2 and T+2; plus T+1/+2 on Choice Physical-Only to test 2P T=19/20!)
    for (to, hz, vr, hm, lk, ss, sm, cmd) in arch4 {
        push_unique(make_ax(to, hz, vr, hm, lk, ss, sm, cmd, "", "", -2))?;
        push_unique(make_ax(to, hz, vr, hm, lk, ss, sm, cmd, "", "", 2))?;
    }
    push_unique(make_ax(
        "choice",
        "physical-only",
        "optional-swap",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "",
        1,
    ))?;
    push_unique(make_ax(
        "choice",
        "all-three",
        "optional-swap",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "",
        -2,
    ))?;
    push_unique(make_ax(
        "choice",
        "all-three",
        "optional-swap",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "",
        2,
    ))?;

    // 1E. No-Reshuffle Deck Exhaustion (SuddenDeathOnly) across 8 contexts
    for (to, hz, vr, hm, lk, ss, sm, cmd) in arch4 {
        push_unique(make_ax(
            to,
            hz,
            vr,
            hm,
            lk,
            ss,
            sm,
            cmd,
            "",
            "no-reshuffle-sd",
            0,
        ))?;
    }
    push_unique(make_ax(
        "choice",
        "physical-only",
        "auto-replace",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "no-reshuffle-sd",
        0,
    ))?;
    push_unique(make_ax(
        "choice",
        "all-three",
        "optional-swap",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "no-reshuffle-sd",
        0,
    ))?;
    push_unique(make_ax(
        "play-then-move",
        "physical-only",
        "optional-swap",
        "stop",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "no-reshuffle-sd",
        0,
    ))?;
    push_unique(make_ax(
        "move-first",
        "canonical",
        "auto-replace",
        "stop",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "no-reshuffle-sd",
        0,
    ))?;

    // 1F. High-value cross-interactions
    for (to, hz, vr, _, lk, ss, sm, _) in [kit2, kit1] {
        for cmd in ["canon3", "pos5", "hijack3"] {
            push_unique(make_ax(
                to,
                hz,
                vr,
                "ricochet-walls-stop-void",
                lk,
                ss,
                sm,
                cmd,
                "",
                "",
                0,
            ))?;
        }
    }
    for (to, hz, vr, hm, lk, ss, sm, cmd) in arch3 {
        push_unique(make_ax(
            to,
            hz,
            vr,
            hm,
            lk,
            ss,
            sm,
            cmd,
            "",
            "no-reshuffle-sd",
            -2,
        ))?;
    }
    Ok(())
}
