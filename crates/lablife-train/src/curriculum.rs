use crate::selfplay::GameSpec;
use lablife_core::{hash_seed, next_rng};
use lablife_rules::types::{
    BoardModifyScope, ChaptersMode, CommandMode, CreativityMode, DeckExhaustionMode, DevianceMode,
    FaithMode, FreshHexMode, GoalSwapMode, HazardMoveMode, KnowHowMode, LuckMode, MarketMode,
    PlaymatRimMode, RulesetConfig, SanctuaryMode, SideHustleMode, TurnOrderMode, TwoPlayerMode,
    VoidBehavior,
};

/// `v12` Focused Generalist Curriculum:
/// - **85% Active `V12Axes` Competition Manifold** (`Open`/`PM9`/`PM18`, `MarketMode::{BlindDeck, Open2, Open3}`,
///   proportional `ChaptersMode`, `Luck=Sanctuary` vs `KnowHow=Sanctuary`, single-power `SideHustle`,
///   `GreedReinvention`, `LastLapFinale`, `MidStridePlay` incl. `Ricochet` Void-reversal, `Creativity`
///   market-swap, `Faith` table-goal fallback, and 2P `TwinExplorers`).
/// - **15% Legacy OOD Regularization** (`Deviance=Sanctuary`, `Crossroads3`, `ExcludeTurnStart`,
///   `DiscardAndDraw`, `Canon5`/`Pos5`, `SelfOnly`/`SelfAndPerimeter`) so `apps/playtest` presets stay sharp.
pub fn sample_v12_game_spec(round: usize, game_idx: usize) -> GameSpec {
    let seed = format!("az12-r{round}-g{game_idx}");
    let mut rng = hash_seed(&format!("spec:{seed}"));
    let mut draw = || -> f64 {
        let (ns, r) = next_rng(rng);
        rng = ns;
        r
    };

    let is_ood = draw() >= 0.85;

    // 88% primary 2P..5P (22% each) + 12% 6P diagnostic
    let p_roll = draw();
    let player_count = if p_roll < 0.22 {
        2
    } else if p_roll < 0.44 {
        3
    } else if p_roll < 0.66 {
        4
    } else if p_roll < 0.88 {
        5
    } else {
        6
    };

    let mut ruleset = RulesetConfig::canonical();
    ruleset.match_points = 3;
    ruleset.board_modify_scope = BoardModifyScope::AnyBoard;

    if is_ood {
        // 15% Legacy OOD Regularization
        ruleset.turn_order_mode = match (draw() * 3.0).floor() as usize {
            0 => TurnOrderMode::MoveThenPlay,
            1 => TurnOrderMode::PlayThenMove,
            _ => TurnOrderMode::ChoicePerTurn,
        };
        ruleset.optional_power = draw() < 0.50;
        match (draw() * 3.0).floor() as usize {
            0 => {
                ruleset.mismatch_points = 0;
                ruleset.dead_end_penalty = -1;
                ruleset.void_points = -1;
            }
            1 => {
                ruleset.mismatch_points = -1;
                ruleset.dead_end_penalty = -1;
                ruleset.void_points = 0;
            }
            _ => {
                ruleset.mismatch_points = -1;
                ruleset.dead_end_penalty = -1;
                ruleset.void_points = -1;
            }
        }
        ruleset.void_behavior = if ruleset.void_points < 0 && draw() < 0.60 {
            VoidBehavior::OptionalSwap
        } else {
            VoidBehavior::ReplaceGoal
        };
        ruleset.goal_swap_mode = match (draw() * 3.0).floor() as usize {
            0 => GoalSwapMode::BlindTop,
            1 => GoalSwapMode::Draw2Pick1,
            _ => GoalSwapMode::Crossroads3,
        };
        ruleset.hazard_move_mode = match (draw() * 3.0).floor() as usize {
            0 => HazardMoveMode::StopOnHazard,
            1 => HazardMoveMode::RicochetWallsStopVoid,
            _ => HazardMoveMode::Ricochet,
        };
        ruleset.luck_mode = match (draw() * 4.0).floor() as usize {
            0 => LuckMode::DiscardAndDraw,
            1 => LuckMode::Draw2Keep3,
            2 => LuckMode::Draw3Keep3,
            _ => LuckMode::TopDeckPower,
        };
        ruleset.deviance_mode = if draw() < 0.50 {
            DevianceMode::Sanctuary
        } else {
            DevianceMode::SwapCards
        };
        ruleset.know_how_mode = if draw() < 0.50 {
            KnowHowMode::RemoveOnly
        } else {
            KnowHowMode::RemoveAndDraw
        };
        ruleset.sanctuary_mode = match (draw() * 5.0).floor() as usize {
            0 => SanctuaryMode::PerimeterOnly,
            1 => SanctuaryMode::PerimeterAndInhabitants,
            2 => SanctuaryMode::SelfAndPerimeter,
            3 => SanctuaryMode::SelfOrPerimeter,
            _ => SanctuaryMode::SelfOnly,
        };
        ruleset.command_mode = match (draw() * 3.0).floor() as usize {
            0 => CommandMode::Canonical,
            1 => CommandMode::PositionalOnly,
            _ => CommandMode::HijackScore,
        };
        ruleset.command_steps = if ruleset.command_mode == CommandMode::HijackScore || draw() < 0.5
        {
            3
        } else {
            5
        };
        ruleset.fresh_hex_mode = match (draw() * 3.0).floor() as usize {
            0 => FreshHexMode::Off,
            1 => FreshHexMode::OncePerTurn,
            _ => FreshHexMode::ExcludeTurnStart,
        };
        if draw() < 0.50 {
            ruleset.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
        }
    } else {
        // 85% Focused Active V12Axes Competition Manifold
        // Hazards: 85% phys0 (+3/0/-1/-1), 15% canon/all-three
        if draw() < 0.85 {
            ruleset.mismatch_points = 0;
            ruleset.dead_end_penalty = -1;
            ruleset.void_points = -1;
        } else {
            ruleset.mismatch_points = -1;
            ruleset.dead_end_penalty = -1;
            ruleset.void_points = if draw() < 0.50 { 0 } else { -1 };
        }

        // Turn flow: 55% Choice, 35% MidStridePlay, 10% MoveFirst
        let tf_roll = draw();
        if tf_roll < 0.55 {
            ruleset.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            ruleset.mid_stride_play = false;
        } else if tf_roll < 0.90 {
            ruleset.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            ruleset.mid_stride_play = true;
        } else {
            ruleset.turn_order_mode = TurnOrderMode::MoveThenPlay;
            ruleset.mid_stride_play = false;
        }

        // 2P Twin Explorers (35% of 2P focused games: 20% Min, 15% Sum)
        if player_count == 2 {
            let tp_roll = draw();
            if tp_roll < 0.20 {
                ruleset.two_player_mode = TwoPlayerMode::TwinExplorersMin;
            } else if tp_roll < 0.35 {
                ruleset.two_player_mode = TwoPlayerMode::TwinExplorersSum;
            }
        }

        // OpenMarket: 40% BlindDeck, 30% Open2, 30% Open3
        let mk_roll = draw();
        ruleset.market_mode = if mk_roll < 0.40 {
            MarketMode::BlindDeck
        } else if mk_roll < 0.70 {
            MarketMode::Open2
        } else {
            MarketMode::Open3
        };

        // Proportional ChaptersMode: 30% Off, 25% Midlife50, 20% LateTwist66, 25% ThreeAct33_66
        let ch_roll = draw();
        ruleset.chapters_mode = if ch_roll < 0.30 {
            ChaptersMode::Off
        } else if ch_roll < 0.55 {
            ChaptersMode::Midlife50
        } else if ch_roll < 0.75 {
            ChaptersMode::LateTwist66
        } else {
            ChaptersMode::ThreeAct33_66
        };

        // LastLapFinale & GreedReinvention & OptionalPower: 50/50 each
        ruleset.last_lap_finale = draw() < 0.50;
        ruleset.greed_reinvention = draw() < 0.50;
        ruleset.optional_power = draw() < 0.50;

        // Creativity BoardOrMarket (50% when OpenMarket active) & Faith TableGoalFallback (50%)
        if ruleset.market_mode != MarketMode::BlindDeck && draw() < 0.50 {
            ruleset.creativity_mode = CreativityMode::BoardOrMarket;
        }
        if draw() < 0.50 {
            ruleset.faith_mode = FaithMode::TableGoalFallback;
        }

        // Coherent PowerPackageCombo (0 illegal dual-Sanctuary states!)
        let pick_sanc_mode = |d: &mut dyn FnMut() -> f64| -> SanctuaryMode {
            match (d() * 3.0).floor() as usize {
                0 => SanctuaryMode::PerimeterOnly,
                1 => SanctuaryMode::SelfOrPerimeter,
                _ => SanctuaryMode::PerimeterAndInhabitants,
            }
        };
        let pick_non_sanc_luck = |d: &mut dyn FnMut() -> f64| -> LuckMode {
            match (d() * 3.0).floor() as usize {
                0 => LuckMode::Draw2Keep3,
                1 => LuckMode::Draw3Keep3,
                _ => LuckMode::TopDeckPower,
            }
        };
        let pkg_roll = draw();
        if pkg_roll < 0.45 {
            // Luck = Sanctuary + KnowHow removal
            ruleset.luck_mode = LuckMode::Sanctuary;
            ruleset.know_how_mode = if draw() < 0.55 {
                KnowHowMode::RemoveOnly
            } else {
                KnowHowMode::RemoveAndDraw
            };
            ruleset.sanctuary_mode = pick_sanc_mode(&mut draw);
            let sh = draw();
            ruleset.side_hustle_mode = if sh < 0.45 {
                SideHustleMode::LuckOnly
            } else if sh < 0.65 {
                SideHustleMode::GreedOnly
            } else {
                SideHustleMode::Off
            };
        } else if pkg_roll < 0.85 {
            // KnowHow = Sanctuary + non-Sanctuary Luck
            ruleset.know_how_mode = KnowHowMode::Sanctuary;
            ruleset.luck_mode = pick_non_sanc_luck(&mut draw);
            ruleset.sanctuary_mode = pick_sanc_mode(&mut draw);
            let sh = draw();
            ruleset.side_hustle_mode = if sh < 0.45 {
                SideHustleMode::KnowHowOnly
            } else if sh < 0.65 {
                SideHustleMode::GreedOnly
            } else {
                SideHustleMode::Off
            };
        } else {
            // No Sanctuary
            ruleset.know_how_mode = if draw() < 0.50 {
                KnowHowMode::RemoveOnly
            } else {
                KnowHowMode::RemoveAndDraw
            };
            ruleset.luck_mode = pick_non_sanc_luck(&mut draw);
            ruleset.side_hustle_mode = if draw() < 0.35 {
                SideHustleMode::GreedOnly
            } else {
                SideHustleMode::Off
            };
        }

        // Void & GoalSwap (coherent with OpenMarket — never duplicate Crossroads3 river!)
        ruleset.void_behavior = if ruleset.void_points < 0 && draw() < 0.70 {
            VoidBehavior::OptionalSwap
        } else {
            VoidBehavior::ReplaceGoal
        };
        ruleset.goal_swap_mode = if draw() < 0.60 {
            GoalSwapMode::Draw2Pick1
        } else {
            GoalSwapMode::BlindTop
        };

        // HazardMove: 55% Stop, 35% Ricochet (trains MidStride × Void-reversal!), 10% RicochetWallsStopVoid
        let hm_roll = draw();
        ruleset.hazard_move_mode = if hm_roll < 0.55 {
            HazardMoveMode::StopOnHazard
        } else if hm_roll < 0.90 {
            HazardMoveMode::Ricochet
        } else {
            HazardMoveMode::RicochetWallsStopVoid
        };

        // Command: 50% Hijack3, 35% Canon3, 15% Pos3
        let cm_roll = draw();
        if cm_roll < 0.50 {
            ruleset.command_mode = CommandMode::HijackScore;
            ruleset.command_steps = 3;
        } else if cm_roll < 0.85 {
            ruleset.command_mode = CommandMode::Canonical;
            ruleset.command_steps = 3;
        } else {
            ruleset.command_mode = CommandMode::PositionalOnly;
            ruleset.command_steps = 3;
        }

        ruleset.fresh_hex_mode = if draw() < 0.50 {
            FreshHexMode::Off
        } else {
            FreshHexMode::OncePerTurn
        };
        if draw() < 0.50 {
            ruleset.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
        }
    }

    // Boards: 75% Open Table, 12.5% PM18, 12.5% PM9
    let bd_roll = draw();
    if bd_roll >= 0.75 {
        ruleset.infinite_playmat = true;
        ruleset.board_radius_limit = Some(lablife_rules::hex::INFINITE_PLAYMAT_RADIUS);
        ruleset.playmat_rim_mode = if bd_roll < 0.875 {
            PlaymatRimMode::Full18Loops
        } else {
            PlaymatRimMode::Half9Loops
        };
    }

    // Rule-aware target points (handles 2P TwinExplorers cleanly!)
    let is_fast = ruleset.mismatch_points == 0
        && (ruleset.mid_stride_play || ruleset.turn_order_mode != TurnOrderMode::MoveThenPlay);
    let is_sd_only = ruleset.deck_exhaustion_mode == DeckExhaustionMode::SuddenDeathOnly;
    let (lo, hi): (i16, i16) =
        if player_count == 2 && ruleset.two_player_mode == TwoPlayerMode::TwinExplorersMin {
            if is_sd_only { (10, 16) } else { (12, 20) }
        } else if player_count == 2 && ruleset.two_player_mode == TwoPlayerMode::TwinExplorersSum {
            if is_sd_only { (20, 32) } else { (24, 38) }
        } else if is_sd_only {
            match (is_fast, player_count) {
                (true, 2) => (14, 26),
                (true, 3) => (12, 22),
                (true, 4) => (11, 19),
                (true, 5) => (10, 17),
                (true, _) | (false, 4) => (10, 16),
                (false, 2) => (12, 20),
                (false, 3) => (10, 18),
                (false, 5) => (10, 14),
                (false, _) => (10, 13),
            }
        } else if is_fast {
            match player_count {
                2 => (20, 34),
                3 => (16, 28),
                4 => (14, 24),
                5 => (12, 22),
                _ => (12, 20),
            }
        } else {
            match player_count {
                2 => (16, 28),
                3 => (13, 24),
                4 => (11, 20),
                5 => (10, 18),
                _ => (10, 16),
            }
        };
    let target_points = lo + ((draw() * ((hi - lo + 1) as f64)).floor() as i16).min(hi - lo);

    GameSpec {
        seed,
        player_count,
        target_points,
        ruleset,
        power_subset: None,
    }
}
