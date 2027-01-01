#![allow(clippy::expect_used, clippy::panic)]

use super::eval_cell::{
    EvalStageParams, SeSample, estimate_obs_se, evaluate_cell_high, evaluate_cell_screen,
    extra_rules_count_for_config,
};
use super::snapshot::{archive_screen_rows, reconstruct_from_snapshot};
use super::space::{
    MODE_PATRON_TOUR, MODE_SHADOW_HUNT, MODE_THE_OTHER_YOU, MODE_USURPERS_WAKE,
    build_solo_multi_mode_space, cell_to_solo_config,
};
use super::space_map::{
    crowned_v7_anchor_configs, signature_ablations_for, solo_config_to_cell,
    wave6_champion_seed_configs,
};
use super::status::{BayesStatusSnapshot, status_path_for_db};
use super::{BayesExploreArgs, run_bayes_explore};
use crate::deck_mode::{SoloDeckMode, build_canonical_cards};
use lablife_core::DeckGenerationConfig;
use lablife_lab::surrogate::EvalFidelity;
use lablife_rules::types::default_canonical_deck;
use lablife_solo::config::{
    CharmCommandTreatment, ClockCoupling, DefenseSlot, ErosionRule, PatronScoring, RivalBoardMode,
    SoloArchetypeConfig, SoloConfig, UsurperCoupRule, UsurperObsession,
};
use lablife_solo_ai::{
    SOLO_ENCODER_HASH, SoloAgentConfig, SoloAgentTier, encode_solo_rule_features, play_solo_game,
};
use lablife_store::io::RunMetadata;
use lablife_store::solo::{SoloSqliteReader, SoloSqliteWriter};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;

const EXPECTED_CROWNED_ARCH_INDICES: [usize; 4] = [0, 1, 4, 7];

#[test]
fn space_counts_validation_no_rule_collisions_and_encoder_hash() {
    assert_eq!(SOLO_ENCODER_HASH, 0xe2b9_57c3_8b25_e161);
    let space = build_solo_multi_mode_space().expect("build 4-mode space");
    assert_eq!(space.mode_count(), 4);

    let mode_ids: Vec<&str> = (0..space.mode_count())
        .map(|i| space.mode_id(i).expect("mode_id"))
        .collect();
    assert_eq!(
        mode_ids,
        vec![
            MODE_SHADOW_HUNT,
            MODE_USURPERS_WAKE,
            MODE_THE_OTHER_YOU,
            MODE_PATRON_TOUR,
        ]
    );

    let cells = space.enumerate_coherent_cells();
    assert_eq!(cells.len(), 42_480);
    let per_mode: Vec<usize> = (0..4)
        .map(|i| space.enumerate_mode_cells(i).len())
        .collect();
    assert_eq!(per_mode, vec![3_600, 28_512, 2_688, 7_680]);

    let mut seen_config_ids = HashSet::with_capacity(cells.len());
    let mut seen_rule_vecs: HashSet<Vec<u32>> = HashSet::with_capacity(cells.len());
    let mut seen_arch_indices = HashSet::new();

    for cell in cells {
        let cfg = cell_to_solo_config(&space, cell).expect("decode cell");
        cfg.validate().expect("validate decoded SoloConfig");

        let raw_feats = encode_solo_rule_features(&cfg);
        let one_hot_idx: Vec<usize> = raw_feats[..8]
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| (v > 0.5).then_some(i))
            .collect();
        assert_eq!(one_hot_idx.len(), 1);
        seen_arch_indices.insert(one_hot_idx[0]);

        let rt = solo_config_to_cell(&space, &cfg).expect("round-trip cell");
        assert_eq!(rt, cell, "round-trip mismatch for {}", cfg.label);
        assert!(seen_config_ids.insert(cfg.config_id()));
        let feats: Vec<u32> = raw_feats.into_iter().map(f32::to_bits).collect();
        assert!(
            seen_rule_vecs.insert(feats),
            "rule encoder collision on {}",
            cfg.label
        );
    }

    let mut arch_sorted: Vec<usize> = seen_arch_indices.into_iter().collect();
    arch_sorted.sort_unstable();
    assert_eq!(arch_sorted, EXPECTED_CROWNED_ARCH_INDICES);
}

#[test]
fn all_crowned_v7_anchors_round_trip_in_space() {
    let space = build_solo_multi_mode_space().expect("build 4-mode space");
    let anchors = crowned_v7_anchor_configs();
    assert_eq!(
        anchors.len(),
        7,
        "expected 7 Batch-0 anchor/control configs"
    );

    for anchor in anchors {
        let cell = solo_config_to_cell(&space, &anchor)
            .unwrap_or_else(|| panic!("anchor `{}` missing from factor space", anchor.label));
        let mut decoded = cell_to_solo_config(&space, cell).expect("decode anchor cell");
        decoded.label.clone_from(&anchor.label);
        assert_eq!(decoded.config_id(), anchor.config_id());
    }
}

#[test]
fn solo_config_to_cell_rejects_unmapped_structural_differences() {
    let space = build_solo_multi_mode_space().expect("space");
    let anchors = crowned_v7_anchor_configs();

    let mut sh = anchors
        .iter()
        .find(|c| c.archetype.key() == MODE_SHADOW_HUNT)
        .expect("shadow anchor")
        .clone();
    if let SoloArchetypeConfig::ShadowHunt { dare_bonus, .. } = &mut sh.archetype {
        *dare_bonus = true;
    }
    assert!(
        solo_config_to_cell(&space, &sh).is_none(),
        "unmapped dare_bonus must reject"
    );

    let mut rw = anchors
        .iter()
        .find(|c| c.archetype.key() == MODE_USURPERS_WAKE)
        .expect("rival anchor")
        .clone();
    if let SoloArchetypeConfig::UsurpersWake { market_width, .. } = &mut rw.archetype {
        *market_width = 2;
    }
    assert!(
        solo_config_to_cell(&space, &rw).is_none(),
        "unmapped market_width=2 must reject"
    );

    let mut pt = anchors
        .iter()
        .find(|c| c.archetype.key() == MODE_PATRON_TOUR)
        .expect("patron anchor")
        .clone();
    if let SoloArchetypeConfig::PatronTour {
        taste_bonus_pts, ..
    } = &mut pt.archetype
    {
        *taste_bonus_pts = 2;
    }
    assert!(
        solo_config_to_cell(&space, &pt).is_none(),
        "unmapped taste_bonus_pts must reject"
    );
}

#[test]
fn extra_rules_count_dual_lens_ablation_and_multi_tier_se() {
    let mut sh = SoloConfig::shadow_hunt_baseline();
    sh.common.erosion = ErosionRule::None;
    sh.common.restless_labyrinth = false;
    sh.common.defense_slot = DefenseSlot::KnowHow;
    if let SoloArchetypeConfig::ShadowHunt {
        stalker_stun_on_match,
        gaze_dare,
        dare_bonus,
        ..
    } = &mut sh.archetype
    {
        *stalker_stun_on_match = false;
        *gaze_dare = false;
        *dare_bonus = false;
    }
    assert_eq!(extra_rules_count_for_config(&sh), 0);
    sh.common.erosion = ErosionRule::WakeCollapse;
    sh.common.restless_labyrinth = true;
    sh.common.defense_slot = DefenseSlot::Sanctuary;
    if let SoloArchetypeConfig::ShadowHunt {
        stalker_stun_on_match,
        gaze_dare,
        dare_bonus,
        ..
    } = &mut sh.archetype
    {
        *stalker_stun_on_match = true;
        *gaze_dare = true;
        *dare_bonus = true;
    }
    assert_eq!(extra_rules_count_for_config(&sh), 6);

    let mut rw = SoloConfig::usurpers_wake_baseline();
    rw.common.erosion = ErosionRule::None;
    rw.common.restless_labyrinth = false;
    rw.common.defense_slot = DefenseSlot::KnowHow;
    if let SoloArchetypeConfig::UsurpersWake {
        obsession,
        auditor_spotlight,
        coup,
        ..
    } = &mut rw.archetype
    {
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *auditor_spotlight = true;
        *coup = UsurperCoupRule::None;
    }
    assert_eq!(extra_rules_count_for_config(&rw), 2);

    let mut pt = SoloConfig::patron_tour_baseline();
    pt.common.erosion = ErosionRule::None;
    pt.common.restless_labyrinth = true;
    pt.common.defense_slot = DefenseSlot::KnowHow;
    if let SoloArchetypeConfig::PatronTour {
        taste_persona,
        diva_selfie,
        scoring,
        ..
    } = &mut pt.archetype
    {
        *taste_persona = true;
        *diva_selfie = true;
        *scoring = PatronScoring::DualLens;
    }
    assert_eq!(extra_rules_count_for_config(&pt), 4);
    let abl_kinds: HashSet<&str> = signature_ablations_for(&pt)
        .into_iter()
        .map(|a| a.kind)
        .collect();
    assert!(abl_kinds.contains("no-diva-selfie"));
    assert!(abl_kinds.contains("no-dual-lens"));
    assert!(abl_kinds.contains("no-taste-persona"));

    let (scr_s, scr_a) = estimate_obs_se(SeSample {
        fidelity: EvalFidelity::Screen,
        clb_win_rate: 0.45,
        clb_games: 32,
        primary_win_rate: 0.45,
        primary_games: 32,
        oracle_win_rate: None,
        oracle_games: 0,
    });
    let (hi_s, hi_a) = estimate_obs_se(SeSample {
        fidelity: EvalFidelity::High,
        clb_win_rate: 0.45,
        clb_games: 96,
        primary_win_rate: 0.65,
        primary_games: 96,
        oracle_win_rate: Some(0.85),
        oracle_games: 64,
    });
    assert!(
        (4.5..=6.5).contains(&scr_s),
        "screen SE out of range: {scr_s}"
    );
    assert!((2.3..=3.5).contains(&hi_s), "high SE out of range: {hi_s}");
    assert!(scr_a > hi_a && hi_a > 0.0);
}

#[tokio::test]
async fn sibling_diva_promotion_has_no_collision_in_both_orders() {
    let space = build_solo_multi_mode_space().expect("space");
    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .expect("canonical deck");
    let anchors = crowned_v7_anchor_configs();
    let cfg_diva = anchors
        .iter()
        .find(|c| c.label == "v7-patron/alt-panorama-diva-notaste-t13-d30")
        .expect("diva anchor");
    let cfg_nodiva = anchors
        .iter()
        .find(|c| c.label == "v7-patron/alt-panorama-nodiva-notaste-t13-d30")
        .expect("nodiva anchor");
    let cell_diva = solo_config_to_cell(&space, cfg_diva).expect("cell diva");
    let cell_nodiva = solo_config_to_cell(&space, cfg_nodiva).expect("cell nodiva");

    for (order_name, promote_diva_first) in
        [("diva-then-nodiva", true), ("nodiva-then-diva", false)]
    {
        let dir = tempfile::Builder::new()
            .prefix("lablife-solo-sibling-")
            .tempdir()
            .expect("tempdir");
        let db_path = dir.path().join("sib.sqlite");
        let writer = SoloSqliteWriter::open(&db_path).await.expect("open db");
        let run_meta = RunMetadata::capture("test", order_name, None, None);
        let run_id = "bayes-explore-sib";
        writer
            .insert_run(run_id, &run_meta, 2, "sibling regression")
            .await
            .expect("insert run");
        let params = EvalStageParams {
            run_id,
            games: 2,
            az_sims: 4,
            oracle_games: 2,
            base_mp_bgg: 7.40,
            solo_voter_share: 0.22,
        };

        // Screen BOTH siblings, then promote only one (`nodiva` stays Screen-only when diva promoted!).
        let scr_diva =
            evaluate_cell_screen(&space, cell_diva, Some(&cards), &params).expect("scr diva");
        let scr_nodiva =
            evaluate_cell_screen(&space, cell_nodiva, Some(&cards), &params).expect("scr nodiva");
        writer
            .upsert_cell_atomic(
                &scr_diva.config_row,
                &scr_diva.eval_rows,
                &scr_diva.score_row,
                &[],
            )
            .await
            .expect("write scr diva");
        writer
            .upsert_cell_atomic(
                &scr_nodiva.config_row,
                &scr_nodiva.eval_rows,
                &scr_nodiva.score_row,
                &[],
            )
            .await
            .expect("write scr nodiva");

        let (promo_cell, promo_arch, stay_cell) = if promote_diva_first {
            (
                cell_diva,
                archive_screen_rows(&scr_diva.eval_rows),
                cell_nodiva,
            )
        } else {
            (
                cell_nodiva,
                archive_screen_rows(&scr_nodiva.eval_rows),
                cell_diva,
            )
        };
        let hi = evaluate_cell_high(&space, promo_cell, Some(&cards), None, &promo_arch, &params)
            .expect("hi");
        writer
            .upsert_cell_atomic(
                &hi.config_row,
                &hi.eval_rows,
                &hi.score_row,
                &hi.ablation_rows,
            )
            .await
            .expect("write hi");

        let snap = {
            let mut conn = writer.pool().acquire().await.expect("conn");
            SoloSqliteReader::read_dataset_snapshot(&mut conn)
                .await
                .expect("snap")
        };
        writer.close(false).await;

        assert_eq!(snap.configs.len(), 2, "{order_name}: exact 2 configs");
        assert!(
            snap.configs.iter().all(|c| !c.is_control),
            "{order_name}: no control config overwrite"
        );
        for abl in &snap.ablations {
            assert!(
                abl.ablation_config_id.contains("#abl:"),
                "ablation id must be namespaced: {}",
                abl.ablation_config_id
            );
        }
        let (obs, records) =
            reconstruct_from_snapshot(&space, &snap.configs, &snap.evals, 7.40, 0.22)
                .expect("reconstruct");
        assert_eq!(
            records
                .get(&stay_cell)
                .expect("unpromoted sibling")
                .fidelity,
            EvalFidelity::Screen,
            "{order_name}: unpromoted sibling must NOT get phantom High score"
        );
        assert_eq!(
            records.get(&promo_cell).expect("promoted sibling").fidelity,
            EvalFidelity::High
        );
        assert_eq!(
            obs.iter()
                .filter(|o| o.fidelity == EvalFidelity::High)
                .count(),
            1
        );
    }
}

#[tokio::test]
async fn bayes_explore_two_mini_batches_resume_and_exact_score_parity() {
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-bayes-smoke-")
        .tempdir()
        .expect("tempdir");
    let db_path = dir.path().join("solo-bayes.sqlite");
    let stop = AtomicBool::new(false);

    let mut args = BayesExploreArgs::with_defaults(db_path.clone(), None);
    args.threads = 4;
    args.batches = 1;
    args.screen_budget = 4;
    args.promote_budget = 2;
    args.min_per_mode_screen = 1;
    args.min_pairs_per_mode = 1;
    args.screen_games = 2;
    args.promote_games = 2;
    args.oracle_games = 2;
    args.seed = 42;
    args.deck_mode = SoloDeckMode::PerSeed;
    args.seed_anchors = false;

    let st1 = run_bayes_explore(args.clone(), &stop)
        .await
        .expect("batch 1")
        .expect("batch 1 status");
    assert_eq!(st1.iteration, 1);
    assert_eq!(st1.state, "completed");
    assert_eq!(st1.engine_mode, "heuristic");
    assert_eq!(st1.deck_mode, "per-seed");
    assert_ne!(st1.host, "");
    assert_ne!(st1.updated_at, "");
    assert_eq!(st1.total_coherent_cells, 42_480);
    let screened_1: usize = st1.modes.iter().map(|m| m.screened).sum();
    let promoted_1: usize = st1.modes.iter().map(|m| m.promoted).sum();
    assert_eq!(screened_1, 4);
    assert_eq!(promoted_1, 2);

    let st2 = run_bayes_explore(args.clone(), &stop)
        .await
        .expect("batch 2 resume")
        .expect("batch 2 status");
    assert_eq!(st2.run_id, st1.run_id);
    assert_eq!(st2.iteration, 2, "iteration must advance monotonically");
    let screened_2: usize = st2.modes.iter().map(|m| m.screened).sum();
    let promoted_2: usize = st2.modes.iter().map(|m| m.promoted).sum();
    assert_eq!(screened_2, 8);
    assert_eq!(promoted_2, 4);

    let parsed: BayesStatusSnapshot = serde_json::from_str(
        &std::fs::read_to_string(status_path_for_db(&db_path)).expect("read status"),
    )
    .expect("parse status json");
    assert_eq!(parsed.iteration, 2);
    assert_eq!(parsed.state, "completed");

    let writer = SoloSqliteWriter::open(&db_path).await.expect("reopen db");
    let snap = {
        let mut conn = writer.pool().acquire().await.expect("acquire conn");
        SoloSqliteReader::read_dataset_snapshot(&mut conn)
            .await
            .expect("read snapshot")
    };
    writer.close(false).await;

    let tiers: HashSet<&str> = snap.evals.iter().map(|e| e.agent_tier.as_str()).collect();
    for expected in [
        "rnd",
        "grd",
        "clb32",
        "exp128",
        "orc128",
        "screen_rnd",
        "screen_grd",
        "screen_clb32",
    ] {
        assert!(tiers.contains(expected), "missing tier `{expected}`");
    }
    assert!(!tiers.contains("pol"), "Stage A must NOT run weak pol");
    assert!(!snap.ablations.is_empty());

    let space = build_solo_multi_mode_space().expect("space");
    let (obs, records) = reconstruct_from_snapshot(&space, &snap.configs, &snap.evals, 7.40, 0.22)
        .expect("reconstruct");
    assert_eq!(
        obs.iter()
            .filter(|o| o.fidelity == EvalFidelity::Screen)
            .count(),
        screened_2
    );
    assert_eq!(
        obs.iter()
            .filter(|o| o.fidelity == EvalFidelity::High)
            .count(),
        promoted_2
    );
    let mut hi_by_label: HashMap<&str, f64> = HashMap::new();
    for p in &st2.pareto_frontier {
        if p.fidelity == EvalFidelity::High {
            hi_by_label.insert(p.label.as_str(), p.score);
        }
    }
    for rec in records.values() {
        if rec.fidelity == EvalFidelity::High
            && let Some(&expected) = hi_by_label.get(rec.label.as_str())
        {
            assert!(
                (rec.score - expected).abs() < 1e-5,
                "High score resume drift on {}: {} vs {}",
                rec.label,
                rec.score,
                expected
            );
        }
    }
}

#[tokio::test]
async fn batch0_anchor_wave_seeds_all_seven_configs() {
    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-batch0-")
        .tempdir()
        .expect("tempdir");
    let db_path = dir.path().join("anchors.sqlite");
    let stop = AtomicBool::new(false);

    let mut args = BayesExploreArgs::with_defaults(db_path, None);
    args.threads = 4;
    args.batches = 1;
    args.screen_budget = 0;
    args.promote_budget = 0;
    args.screen_games = 2;
    args.promote_games = 2;
    args.oracle_games = 2;
    args.seed_anchors = true;

    let st = run_bayes_explore(args, &stop)
        .await
        .expect("batch0")
        .expect("status");
    assert_eq!(st.iteration, 1);
    assert_eq!(st.state, "completed");
    assert_eq!(st.modes.iter().map(|m| m.screened).sum::<usize>(), 7);
    assert_eq!(st.modes.iter().map(|m| m.promoted).sum::<usize>(), 7);
}

#[test]
fn wave6_champions_round_trip_and_auditor_threat_produces_rival_defeats() {
    let space = build_solo_multi_mode_space().expect("space");
    let champs = wave6_champion_seed_configs();
    assert_eq!(champs.len(), 4);
    for cfg in &champs {
        let cell = solo_config_to_cell(&space, cfg)
            .unwrap_or_else(|| panic!("champion `{}` missing from Wave-6 space", cfg.label));
        let mut rt = cell_to_solo_config(&space, cell).expect("decode champion");
        rt.label.clone_from(&cfg.label);
        assert_eq!(rt.config_id(), cfg.config_id());
    }

    // Positive/negative control: confirm Wave-6 Auditor rival-threat knobs generate genuine
    // RivalBeatTarget defeats and strictly more than baseline `auditor-4` on the same 24 deals.
    let base_auditor = champs
        .into_iter()
        .find(|c| c.archetype.key() == MODE_USURPERS_WAKE)
        .expect("auditor champ");
    let mut threat = base_auditor.clone();
    threat.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    threat.common.erosion = ErosionRule::None;
    threat.common.clock = ClockCoupling::DeckAsClock { deck_size: 34 };
    if let SoloArchetypeConfig::UsurpersWake {
        market_width,
        rival_starting_claims,
        rival_race_target,
        rival_board_mode,
        ..
    } = &mut threat.archetype
    {
        *market_width = 4;
        *rival_starting_claims = 1;
        *rival_race_target = Some(3);
        *rival_board_mode = RivalBoardMode::HexArrowSeekFast;
    }
    assert!(solo_config_to_cell(&space, &threat).is_some());
    let canonical = build_canonical_cards(SoloDeckMode::Canonical).expect("cards");
    let cards = canonical.expect("canonical cards");
    let mut base_rival_defeats = 0usize;
    let mut threat_rival_defeats = 0usize;
    for i in 0..24u64 {
        let seed = format!("w6-auditor-threat:{i}");
        let agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32);
        let base_res = play_solo_game(
            &seed,
            base_auditor.clone(),
            cards.clone(),
            agent,
            0x5EED_0000 + i,
        )
        .expect("play baseline auditor-4");
        if base_res.defeat_reason.as_deref() == Some("RivalBeatTarget") {
            base_rival_defeats += 1;
        }
        let res = play_solo_game(&seed, threat.clone(), cards.clone(), agent, 0x5EED_0000 + i)
            .expect("play threat");
        if res.defeat_reason.as_deref() == Some("RivalBeatTarget") {
            threat_rival_defeats += 1;
        }
    }
    assert!(
        threat_rival_defeats >= 3,
        "expected >=3/24 RivalBeatTarget defeats with Wave-6 threat knobs, got {threat_rival_defeats}"
    );
    assert!(
        base_rival_defeats < threat_rival_defeats,
        "expected baseline auditor-4 ({base_rival_defeats}/24) < high-pressure Wave-6 threat ({threat_rival_defeats}/24)"
    );
}

#[test]
fn twin_and_patron_symmetric_ablations_and_wave65_extremes_play_cleanly() {
    let space = build_solo_multi_mode_space().expect("space");
    let champs = wave6_champion_seed_configs();
    let twin = champs
        .iter()
        .find(|c| c.archetype.key() == MODE_THE_OTHER_YOU)
        .expect("twin champ");
    let twin_abls: HashSet<&str> = signature_ablations_for(twin)
        .into_iter()
        .map(|a| a.kind)
        .collect();
    assert!(twin_abls.contains("dead-charm-command-120"));
    assert!(twin_abls.contains("no-synergy"));
    assert!(twin_abls.contains("no-collision"));
    assert!(twin_abls.contains("no-muse"));
    // LoseLife Twin must also receive a `no-collision` ablation.
    let mut twin_ll = twin.clone();
    if let SoloArchetypeConfig::TheOtherYou { collision_rule, .. } = &mut twin_ll.archetype {
        *collision_rule = lablife_solo::config::TwinCollisionRule::LoseLife;
    }
    assert!(
        signature_ablations_for(&twin_ll)
            .iter()
            .any(|a| a.kind == "no-collision")
    );
    // Panorama Patron Tour emits `no-panorama` only when cap >= 3 (cap=2 == StrictSightline).
    let patron = champs
        .iter()
        .find(|c| c.archetype.key() == MODE_PATRON_TOUR)
        .expect("patron champ");
    assert!(
        signature_ablations_for(patron)
            .iter()
            .any(|a| a.kind == "no-panorama")
    );
    let mut patron_p2 = patron.clone();
    if let SoloArchetypeConfig::PatronTour { scoring, .. } = &mut patron_p2.archetype {
        *scoring = PatronScoring::DistanceScaled { cap: 2 };
    }
    assert!(
        !signature_ablations_for(&patron_p2)
            .iter()
            .any(|a| a.kind == "no-panorama"),
        "panorama-2 equals StrictSightline and must not emit no-panorama"
    );
    let mut patron_p4 = patron.clone();
    if let SoloArchetypeConfig::PatronTour { scoring, .. } = &mut patron_p4.archetype {
        *scoring = PatronScoring::DistanceScaled { cap: 4 };
    }
    assert!(
        signature_ablations_for(&patron_p4)
            .iter()
            .any(|a| a.kind == "no-panorama")
    );

    // Smoke-play one extreme Wave-6.5 config per mode on real deals.
    let cards = build_canonical_cards(SoloDeckMode::Canonical)
        .expect("cards")
        .expect("canonical");
    let agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32);
    let extreme_keys = [
        "shadow-hunt:deck_size=24|goal_entries_to_bank=1|hunter_motion=always-1|open_goal_count=2|stalker_stun_on_match=false|strike_severity=torch-only|target_points=6|torches=3",
        "usurpers-wake:deck_size=38|erosion=none|market_width=5|obsession=none|restless_burn_cards=1|rival_board_mode=advance|rival_race_target=5|rival_starting_claims=1|win_race_target=14",
        "the-other-you:collision_rule=swap-goals|deck_size=20|follow_steps=4|goal_quota_each=3|muse_on_bank=true|synergy=twin-sightline|zero_death_burn_cards=0",
        "patron-tour:deck_size=18|diva_selfie=false|motion=wandering|open_commissions=5|restless_burn_cards=1|scoring=panorama-3|target_points=10|taste_persona=false",
    ];
    for key in extreme_keys {
        let cell = space
            .cell_from_key(key)
            .unwrap_or_else(|| panic!("missing extreme cell `{key}`"));
        let cfg = cell_to_solo_config(&space, cell).expect("decode extreme");
        let res = play_solo_game("w65-ext:0", cfg, cards.clone(), agent, 0x6500_0001)
            .expect("play extreme cell");
        assert!(res.turns >= 1, "expected valid game on {key}");
    }
}

#[test]
fn reconstruct_from_snapshot_rejects_mismatched_score_version_notes() {
    let space = build_solo_multi_mode_space().expect("space");
    let make_row = |notes: &str| lablife_store::solo::SoloDatasetConfigRow {
        config_id: "cfg-1".into(),
        archetype: MODE_SHADOW_HUNT.into(),
        label: "bx/shadow-test".into(),
        is_control: false,
        config_json: "{}".into(),
        total: 80.0,
        sk: 80.0,
        dr: 80.0,
        tn: 80.0,
        ae: 80.0,
        sf: 80.0,
        mn: 80.0,
        pass_phase0: true,
        notes: notes.into(),
    };
    for bad in [
        "v3-stabilized: SK(gated)+DR(Q_cons+entropy)+TN+AE+SF+MN",
        "v2-screen: 4-pillar(SK+DR+TN[clb32-only]+AE)/0.80",
        "v3.5-rebalanced-extra: missing colon delimiter",
        "",
    ] {
        let err = reconstruct_from_snapshot(&space, &[make_row(bad)], &[], 7.40, 0.22)
            .expect_err("mismatched version must fail closed")
            .to_string();
        assert!(
            err.contains("incompatible score version") && err.contains("solo-bayes-wave65.sqlite"),
            "unexpected error for `{bad}`: {err}"
        );
    }
    for ok in [
        "v3.5-screen: 4-pillar(SK+DR[tight-knees+w3]+TN[clb32-only]+AE[u90])/0.80",
        "v3.5-rebalanced: SK(gated)+DR(tight-knees+w3)+TN(dual-band)+AE(u90)+SF(soft)+MN(EB-JSD)",
    ] {
        assert!(
            reconstruct_from_snapshot(&space, &[make_row(ok)], &[], 7.40, 0.22).is_ok(),
            "expected `{ok}` to be accepted"
        );
    }
}

#[test]
#[ignore = "slow diagnostic probe; run with -- --ignored"]
fn twin_mn_probe_measures_before_and_after_synergy_and_collision_ablations() {
    let space = build_solo_multi_mode_space().expect("space");
    let cards = build_canonical_cards(SoloDeckMode::Canonical)
        .expect("cards")
        .expect("canonical");
    let sample_keys = [
        "the-other-you:collision_rule=lose-life|deck_size=24|follow_steps=4|goal_quota_each=4|muse_on_bank=false|synergy=cross-twin|zero_death_burn_cards=0",
        "the-other-you:collision_rule=swap-goals|deck_size=29|follow_steps=3|goal_quota_each=5|muse_on_bank=true|synergy=cross-twin|zero_death_burn_cards=0",
    ];
    let games = 16u32;
    let jsd_seeds = 8u32;
    for key in sample_keys {
        let cell = space.cell_from_key(key).expect("twin cell");
        let cfg = cell_to_solo_config(&space, cell).expect("decode twin");
        let prefix = "w65-twin-mn-probe";
        let (rnd, _) = crate::deck_mode::eval_tier_raw_for_deck_mode(
            &cfg,
            Some(&cards),
            SoloAgentTier::Random,
            games,
            prefix,
        )
        .expect("rnd");
        let (grd, _) = crate::deck_mode::eval_tier_raw_for_deck_mode(
            &cfg,
            Some(&cards),
            SoloAgentTier::Greedy,
            games,
            prefix,
        )
        .expect("grd");
        let (clb, _) = crate::deck_mode::eval_tier_raw_for_deck_mode(
            &cfg,
            Some(&cards),
            SoloAgentTier::Ismcts32,
            games,
            prefix,
        )
        .expect("clb");
        let (exp, exp_res) = crate::deck_mode::eval_tier_raw_for_deck_mode(
            &cfg,
            Some(&cards),
            SoloAgentTier::Ismcts128,
            games,
            prefix,
        )
        .expect("exp");
        let (orc, _) = crate::deck_mode::eval_tier_raw_for_deck_mode(
            &cfg,
            Some(&cards),
            SoloAgentTier::Oracle128,
            games,
            prefix,
        )
        .expect("orc");

        let mut all_sigs = Vec::new();
        let mut legacy_sigs = Vec::new();
        println!("=== TWIN MN PROBE: {key} (exp_wr={:.3}) ===", exp.win_rate);
        for abl in signature_ablations_for(&cfg) {
            let (a_eval, a_res) = crate::deck_mode::eval_tier_raw_for_deck_mode(
                &abl.ablated,
                Some(&cards),
                SoloAgentTier::Ismcts128,
                games,
                prefix,
            )
            .expect("abl eval");
            let jsd = crate::deck_mode::measure_paired_crn_jsd_for_deck_mode(
                &cfg,
                &abl.ablated,
                Some(&cards),
                jsd_seeds,
                prefix,
            )
            .expect("jsd");
            let wd = exp.win_rate - a_eval.win_rate;
            let se = lablife_solo_ai::paired_win_delta_se(&exp_res, &a_res);
            let pd = exp.avg_progress_norm - a_eval.avg_progress_norm;
            println!(
                "  abl={:<24} dW={:+.3} (se={:.3}) dP={:+.3} JSD={:.4}",
                abl.kind, wd, se, pd, jsd
            );
            let sig = lablife_solo_ai::SoloAblationSignal {
                kind: abl.kind.to_owned(),
                win_delta: wd,
                win_delta_se: se,
                prog_delta: pd,
                play_card_jsd: jsd,
            };
            if matches!(abl.kind, "dead-charm-command-120" | "no-muse") {
                legacy_sigs.push(sig.clone());
            }
            all_sigs.push(sig);
        }
        let flat_mean = |sigs: &[lablife_solo_ai::SoloAblationSignal]| -> f32 {
            let sum: f32 = sigs
                .iter()
                .map(|a| {
                    let wd_abs = a.win_delta.abs();
                    let shrink = if wd_abs == 0.0 {
                        0.0
                    } else if !a.win_delta_se.is_finite() || a.win_delta_se <= 0.0 {
                        1.0
                    } else {
                        (a.win_delta * a.win_delta)
                            / (a.win_delta * a.win_delta + 2.0 * a.win_delta_se * a.win_delta_se)
                    };
                    let out_w = ((wd_abs * shrink) / 0.12).tanh();
                    let out_p = (a.prog_delta.abs() / 0.06).tanh();
                    let causal_jsd = 1.0 - (-a.play_card_jsd.max(0.0) / 0.10).exp();
                    (0.70 * causal_jsd + 0.30 * (0.50 * out_w + 0.50 * out_p)) * 100.0
                })
                .sum();
            sum / sigs.len().max(1) as f32
        };
        let legacy_flat = flat_mean(&legacy_sigs);
        let new_flat = flat_mean(&all_sigs);
        let sc_after = lablife_solo_ai::compute_solo_score(
            &rnd,
            &grd,
            &clb,
            Some(&exp),
            Some(&orc),
            &all_sigs,
        );
        println!(
            "  MN legacy_flat={legacy_flat:.2} | new_flat={new_flat:.2} | new_mean_max={:.2} (delta={:+.2}) | DR={:.2} AE={:.2} SF={:.2} Total={:.2}",
            sc_after.mn,
            sc_after.mn - legacy_flat,
            sc_after.dr,
            sc_after.ae,
            sc_after.sf,
            sc_after.total
        );
        assert!(
            sc_after.mn > legacy_flat + 5.0,
            "expected Twin MN ({:.2}) > legacy_flat ({legacy_flat:.2}) + 5 on {key}",
            sc_after.mn
        );
    }
}
