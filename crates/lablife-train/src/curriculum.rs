use crate::selfplay::GameSpec;
use lablife_core::{hash_seed, next_rng};
use lablife_rules::types::{
    BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode, GoalSwapMode,
    HazardMoveMode, LuckMode, PhilosophyMode, RulesetSpec, SanctuaryScope, SideHustleMode,
    StealthMode,
};

fn pick<T: Copy>(options: &[T], r: f64) -> T {
    let idx = ((r * (options.len() as f64)).floor() as usize).min(options.len() - 1);
    options[idx]
}

/// `v13` Balanced Generalist Curriculum covering all **14 active algebraic axes** uniformly:
/// - `BoardTopology`: `Open` (70%), `Playmat18` (30%)
/// - `DefenseSlot`: `None` (16%), `KnowHow` (28%), `Luck` (28%), `Philosophy` (28%)
/// - `SanctuaryScope` (when active): uniform across all 5 scopes (`self-or-perim`, `self-and-perim`,
///   `card-only`, `self-or-card`, `self-and-card` — 60% single-card sanctuary!)
/// - `LuckMode`: uniform across `Draw3Keep3`, `Draw2Keep3`, `ReplaceHand`
/// - `PhilosophyMode`: uniform across all 4 variants (`DiscardBlindTop`, `DiscardDraw2Pick1`,
///   `DiscardDraw1Hand`, `KeepGoalHand`)
/// - `GoalSwapMode`: uniform across `BlindTop`, `Draw2Pick1`, `Draw1PickHand`
/// - `StealthMode`: uniform across all 4 variants (`WhiteOnly`, `WhiteOrSameCard`, `SameCardOnly`,
///   `LocalTeleport`)
/// - `CharmMode`: uniform across all 3 variants (`FlipOnly`, `PeekAndSwap`, `FlipAndPeek`)
/// - `CommandMode`: uniform across `Canon5`, `Canon3`, `Hijack3`
/// - `ChaptersMode`, `SideHustleMode`, `HazardMoveMode`, `FreshHexMode`, `greed_reinvention`:
///   uniform across every active option!
/// - Player counts: 88% primary `2P..=5P` (22% each) + 12% `6P` diagnostic.
/// - Targets: `2P` spans up to `34` pts (`14..=34`), scaling smoothly across `3P..=6P`.
#[must_use]
pub fn sample_v13_game_spec(round: usize, game_idx: usize) -> GameSpec {
    let seed = format!("az13-r{round}-g{game_idx}");
    let mut rng = hash_seed(&format!("spec:{seed}"));
    let mut draw = || -> f64 {
        let (ns, r) = next_rng(rng);
        rng = ns;
        r
    };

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

    let board = if draw() < 0.70 {
        BoardTopology::Open
    } else {
        BoardTopology::Playmat18
    };
    let hazard_move = pick(&[HazardMoveMode::Stop, HazardMoveMode::Ricochet], draw());
    let fresh_hex = pick(&[FreshHexMode::Off, FreshHexMode::OncePerTurn], draw());
    let goal_swap = pick(
        &[
            GoalSwapMode::BlindTop,
            GoalSwapMode::Draw2Pick1,
            GoalSwapMode::Draw1PickHand,
        ],
        draw(),
    );
    let scope = pick(
        &[
            SanctuaryScope::SelfOrPerimeter,
            SanctuaryScope::SelfAndPerimeter,
            SanctuaryScope::CardOnly,
            SanctuaryScope::SelfOrCard,
            SanctuaryScope::SelfAndCard,
        ],
        draw(),
    );
    let luck = pick(
        &[
            LuckMode::Draw3Keep3,
            LuckMode::Draw2Keep3,
            LuckMode::ReplaceHand,
        ],
        draw(),
    );
    let philosophy = pick(
        &[
            PhilosophyMode::DiscardBlindTop,
            PhilosophyMode::DiscardDraw2Pick1,
            PhilosophyMode::DiscardDraw1Hand,
            PhilosophyMode::KeepGoalHand,
        ],
        draw(),
    );
    let slot_roll = draw();
    let defense = if slot_roll < 0.16 {
        DefenseSlot::None { luck, philosophy }
    } else if slot_roll < 0.44 {
        DefenseSlot::KnowHow {
            sanctuary: scope,
            luck,
            philosophy,
        }
    } else if slot_roll < 0.72 {
        DefenseSlot::Luck {
            sanctuary: scope,
            philosophy,
        }
    } else {
        DefenseSlot::Philosophy {
            sanctuary: scope,
            luck,
        }
    };

    let command = pick(
        &[
            CommandMode::Canon5,
            CommandMode::Canon3,
            CommandMode::Hijack3,
        ],
        draw(),
    );
    let stealth = pick(
        &[
            StealthMode::WhiteOnly,
            StealthMode::WhiteOrSameCard,
            StealthMode::SameCardOnly,
            StealthMode::LocalTeleport,
        ],
        draw(),
    );
    let charm = pick(
        &[
            CharmMode::FlipOnly,
            CharmMode::PeekAndSwap,
            CharmMode::FlipAndPeek,
        ],
        draw(),
    );
    let chapters = pick(
        &[
            ChaptersMode::Off,
            ChaptersMode::Midlife50,
            ChaptersMode::LateTwist66,
            ChaptersMode::ThreeAct3366,
        ],
        draw(),
    );
    let side_hustle = pick(
        &[
            SideHustleMode::Off,
            SideHustleMode::LuckOnly,
            SideHustleMode::KnowHowOnly,
            SideHustleMode::GreedOnly,
        ],
        draw(),
    );
    let greed_reinvention = draw() < 0.50;

    let ruleset = RulesetSpec {
        board,
        hazard_move,
        fresh_hex,
        goal_swap,
        defense,
        command,
        stealth,
        charm,
        chapters,
        side_hustle,
        greed_reinvention,
    };

    let (lo, hi): (i16, i16) = match player_count {
        2 => (14, 34),
        3 => (12, 28),
        4 => (11, 24),
        5 => (10, 22),
        _ => (10, 20),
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
