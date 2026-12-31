use super::episodes::{compute_margin_targets, compute_rank_targets};
use super::replay::{REPLAY_HEADER_BYTES, REPLAY_SAMPLE_FIXED_BYTES};
use super::*;
use lablife_ai::encoder::{
    ACTION_DIM, MAX_CANDIDATE_ACTIONS, MP_ENCODER_HASH, STATE_DIM, encode_state,
};
use lablife_ai::fast_net::{ModelFamily, ReplayShardHeader};
use lablife_rules::engine::create_game;
use lablife_rules::types::{
    BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode, GoalSwapMode,
    HazardMoveMode, LuckMode, PhilosophyMode, RulesetSpec, SanctuaryScope, SideHustleMode,
    StealthMode,
};
use std::collections::VecDeque;
use std::sync::Arc;

fn make_sample(tag: f32, player_count: usize, k: usize) -> TrainingSample {
    let mut state_feat = [0.0f32; STATE_DIM];
    state_feat[0] = tag;
    state_feat[STATE_DIM - 1] = -tag * 0.5;
    let action_feats = (0..k)
        .map(|a| {
            let mut row = [0.0f32; ACTION_DIM];
            row[0] = tag + (a as f32) * 0.25;
            row[ACTION_DIM - 1] = (a as f32) * 0.125;
            row
        })
        .collect();
    let visit_policy = (0..k)
        .map(|a| {
            if a == 0 {
                0.5
            } else {
                0.5 / ((k - 1).max(1) as f32)
            }
        })
        .collect();
    TrainingSample {
        state_feat,
        action_feats,
        visit_policy,
        policy_weight: if tag > 2.0 { 1.0 } else { 0.0 },
        ego_value_target: [0.625, 0.25, 0.125, 0.0, 0.0, 0.0],
        ego_rank_target: [1.0, 0.5, 0.0, 0.0, 0.0, 0.0],
        ego_margin_target: [0.0, -0.25, -0.75, 0.0, 0.0, 0.0],
        rem_turns_target: (tag * 0.125).clamp(0.0, 2.0),
        player_count,
    }
}

#[test]
fn v13_selfplay_manifold_is_balanced_across_all_14_axes_and_boards() {
    let mut board_open = 0usize;
    let mut board_pm18 = 0usize;
    let mut slot_none = 0usize;
    let mut slot_kh = 0usize;
    let mut slot_luck = 0usize;
    let mut slot_phil = 0usize;
    let mut card_sanc = 0usize;
    let mut charm_ps = 0usize;
    let mut void_hand = 0usize;
    let mut stealth_tp = 0usize;
    let mut phil_keep = 0usize;
    let mut chapters_on = 0usize;
    let mut side_hustle_on = 0usize;
    let mut greed_on = 0usize;
    let mut fresh_on = 0usize;
    let mut ricochet = 0usize;
    let mut hijack3 = 0usize;
    let mut max_2p_target = i16::MIN;

    let mut dummy_deck = None;
    for g in 0..4000usize {
        let sp = sample_generalist_game_spec(0, g, 0.0, 1.0);
        let rs = &sp.ruleset;
        match rs.board {
            BoardTopology::Open => board_open += 1,
            BoardTopology::Playmat18 => board_pm18 += 1,
        }
        match rs.defense {
            DefenseSlot::None { .. } => slot_none += 1,
            DefenseSlot::KnowHow { sanctuary, .. } => {
                slot_kh += 1;
                if matches!(
                    sanctuary,
                    SanctuaryScope::CardOnly
                        | SanctuaryScope::SelfOrCard
                        | SanctuaryScope::SelfAndCard
                ) {
                    card_sanc += 1;
                }
            }
            DefenseSlot::Luck { sanctuary, .. } => {
                slot_luck += 1;
                if matches!(
                    sanctuary,
                    SanctuaryScope::CardOnly
                        | SanctuaryScope::SelfOrCard
                        | SanctuaryScope::SelfAndCard
                ) {
                    card_sanc += 1;
                }
            }
            DefenseSlot::Philosophy { sanctuary, .. } => {
                slot_phil += 1;
                if matches!(
                    sanctuary,
                    SanctuaryScope::CardOnly
                        | SanctuaryScope::SelfOrCard
                        | SanctuaryScope::SelfAndCard
                ) {
                    card_sanc += 1;
                }
            }
        }
        if rs.charm == CharmMode::PeekAndSwap {
            charm_ps += 1;
        }
        if rs.goal_swap == GoalSwapMode::Draw1PickHand {
            void_hand += 1;
        }
        if rs.stealth == StealthMode::LocalTeleport {
            stealth_tp += 1;
        }
        if rs.philosophy_mode() == Some(PhilosophyMode::KeepGoalHand) {
            phil_keep += 1;
        }
        if rs.chapters != ChaptersMode::Off {
            chapters_on += 1;
        }
        if rs.side_hustle != SideHustleMode::Off {
            side_hustle_on += 1;
        }
        if rs.greed_reinvention {
            greed_on += 1;
        }
        if rs.fresh_hex == FreshHexMode::OncePerTurn {
            fresh_on += 1;
        }
        if rs.hazard_move == HazardMoveMode::Ricochet {
            ricochet += 1;
        }
        if rs.command == CommandMode::Hijack3 {
            hijack3 += 1;
        }
        if sp.player_count == 2 {
            max_2p_target = max_2p_target.max(sp.target_points);
        }
        let _ = LuckMode::Draw3Keep3;
        if g < 300 {
            let st = create_game(
                &sp.seed,
                sp.player_count,
                sp.target_points,
                *rs,
                dummy_deck.clone(),
            )
            .expect("valid v13 manifold game");
            if dummy_deck.is_none() {
                dummy_deck = Some(Arc::clone(&st.cards));
            }
            let _feat = encode_state(&st);
        }
    }

    assert!(
        (2500..=3100).contains(&board_open),
        "Open board skew: {board_open}"
    );
    assert!(
        (900..=1500).contains(&board_pm18),
        "PM18 board skew: {board_pm18}"
    );
    assert!(slot_none >= 450 && slot_kh >= 850 && slot_luck >= 850 && slot_phil >= 850);
    assert!(card_sanc >= 1500, "card sanctuary skew: {card_sanc}");
    assert!(charm_ps >= 1000, "charm peek-swap skew: {charm_ps}");
    assert!(void_hand >= 1000, "void draw1-pick-hand skew: {void_hand}");
    assert!(
        stealth_tp >= 700,
        "stealth local-teleport skew: {stealth_tp}"
    );
    assert!(phil_keep >= 500, "phil keep-goal-hand skew: {phil_keep}");
    assert!(chapters_on >= 2500 && side_hustle_on >= 2500);
    assert!(greed_on >= 1700 && fresh_on >= 1700 && ricochet >= 1700);
    assert!(hijack3 >= 1000);
    assert!(max_2p_target >= 32, "2P max target={max_2p_target} < 32");
}

fn test_temp_dir(prefix: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("{prefix}-"))
        .tempdir()
        .expect("create temp dir")
}

#[test]
fn replay_buffer_validates_corrupt_headers_before_allocating_and_uses_unique_temp_files() {
    let tmp = test_temp_dir("lablife-replay-io");

    // 1. Valid round-trip with save_replay_slice + load_replay_buffer leaves zero temp files
    let sample = TrainingSample {
        state_feat: [0.25; STATE_DIM],
        action_feats: vec![[0.5; ACTION_DIM]; 3],
        visit_policy: vec![0.5, 0.3, 0.2],
        policy_weight: 1.0,
        ego_value_target: [0.6, 0.4, 0.0, 0.0, 0.0, 0.0],
        ego_rank_target: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ego_margin_target: [0.2, -0.2, 0.0, 0.0, 0.0, 0.0],
        rem_turns_target: 0.4,
        player_count: 2,
    };
    let valid_path = tmp.path().join("replay-r00.lrb");
    save_replay_slice(&[sample], &valid_path).expect("save valid slice");
    let loaded = load_replay_buffer(&valid_path, 16).expect("load valid slice");
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].action_feats.len(), 3);
    assert_eq!(loaded[0].player_count, 2);

    // Verify no leftover temp files exist
    let leftover_tmps: Vec<_> = std::fs::read_dir(tmp.path())
        .expect("readdir")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(
        leftover_tmps.is_empty(),
        "expected zero leftover temp files"
    );

    // 2. Corrupt header claiming u32::MAX samples on tiny file -> Err(InvalidData), no OOM
    let oom_count_path = tmp.path().join("corrupt-count.lrb");
    let mut hdr = Vec::new();
    ReplayShardHeader::new(
        ModelFamily::MpAz,
        STATE_DIM,
        ACTION_DIM,
        MP_ENCODER_HASH,
        u32::MAX,
    )
    .write(&mut hdr);
    std::fs::write(&oom_count_path, &hdr).expect("write corrupt count");
    let err_count = load_replay_buffer(&oom_count_path, 1024)
        .err()
        .expect("must reject huge count");
    assert_eq!(err_count.kind(), std::io::ErrorKind::InvalidData);

    // 3. Corrupt sample claiming k = MAX_CANDIDATE_ACTIONS + 1 -> Err(InvalidData) before alloc
    let bad_k_path = tmp.path().join("corrupt-k.lrb");
    let mut bad_k = std::fs::read(&valid_path).expect("read valid");
    let k_offset = (REPLAY_HEADER_BYTES + REPLAY_SAMPLE_FIXED_BYTES - 2) as usize;
    let bogus_k = (MAX_CANDIDATE_ACTIONS + 1) as u16;
    bad_k[k_offset..k_offset + 2].copy_from_slice(&bogus_k.to_le_bytes());
    std::fs::write(&bad_k_path, &bad_k).expect("write corrupt k");
    let err_k = load_replay_buffer(&bad_k_path, 16)
        .err()
        .expect("must reject k > MAX_CANDIDATE_ACTIONS");
    assert_eq!(err_k.kind(), std::io::ErrorKind::InvalidData);

    // 4. Truncated sample where valid k exceeds remaining file bytes -> Err(InvalidData)
    let trunc_path = tmp.path().join("trunc-k.lrb");
    let valid_bytes = std::fs::read(&valid_path).expect("read valid");
    std::fs::write(&trunc_path, &valid_bytes[..valid_bytes.len() - 4]).expect("write trunc");
    let err_trunc = load_replay_buffer(&trunc_path, 16)
        .err()
        .expect("must reject truncated action payload");
    assert_eq!(err_trunc.kind(), std::io::ErrorKind::InvalidData);

    // 5. Wrong family, wrong encoder hash, and zeroed encoder hash -> Err(InvalidData)
    let bad_family_path = tmp.path().join("wrong-family.lrb");
    let mut bad_family = valid_bytes.clone();
    bad_family[8..12].copy_from_slice(&(ModelFamily::SoloAz as u32).to_le_bytes());
    std::fs::write(&bad_family_path, &bad_family).expect("write wrong family");
    assert_eq!(
        load_replay_buffer(&bad_family_path, 16)
            .err()
            .expect("reject SoloAz family")
            .kind(),
        std::io::ErrorKind::InvalidData
    );

    let bad_hash_path = tmp.path().join("wrong-hash.lrb");
    let mut bad_hash = valid_bytes.clone();
    bad_hash[20..28].copy_from_slice(&(MP_ENCODER_HASH ^ 0x1).to_le_bytes());
    std::fs::write(&bad_hash_path, &bad_hash).expect("write wrong hash");
    assert_eq!(
        load_replay_buffer(&bad_hash_path, 16)
            .err()
            .expect("reject wrong encoder_hash")
            .kind(),
        std::io::ErrorKind::InvalidData
    );

    let zero_hash_path = tmp.path().join("zero-hash.lrb");
    let mut zero_hash = valid_bytes.clone();
    zero_hash[20..28].copy_from_slice(&0u64.to_le_bytes());
    std::fs::write(&zero_hash_path, &zero_hash).expect("write zero hash");
    assert_eq!(
        load_replay_buffer(&zero_hash_path, 16)
            .err()
            .expect("reject zero encoder_hash")
            .kind(),
        std::io::ErrorKind::InvalidData
    );

    // 6. Corrupted f16 NaN in state_feat and invalid visit_policy (negative / zero sum) -> Err(InvalidData)
    let nan_f16: u16 = 0x7e00;
    let nan_path = tmp.path().join("nan-state.lrb");
    let mut nan_bytes = valid_bytes.clone();
    // Offset of policy_weight (first f16 right after 32B header + 1B player_count)
    let pw_off = (REPLAY_HEADER_BYTES + 1) as usize;
    nan_bytes[pw_off..pw_off + 2].copy_from_slice(&nan_f16.to_le_bytes());
    std::fs::write(&nan_path, &nan_bytes).expect("write nan f16");
    assert_eq!(
        load_replay_buffer(&nan_path, 16)
            .err()
            .expect("reject f16 NaN")
            .kind(),
        std::io::ErrorKind::InvalidData
    );

    let neg_pol_path = tmp.path().join("neg-policy.lrb");
    let mut neg_pol_sample = make_sample(1.0, 2, 2);
    neg_pol_sample.visit_policy = vec![-0.25, 1.25];
    save_replay_slice(&[neg_pol_sample], &neg_pol_path).expect("save neg policy");
    assert_eq!(
        load_replay_buffer(&neg_pol_path, 16)
            .err()
            .expect("reject negative visit_policy")
            .kind(),
        std::io::ErrorKind::InvalidData
    );

    let zero_pol_path = tmp.path().join("zero-policy.lrb");
    let mut zero_pol_sample = make_sample(1.0, 2, 2);
    zero_pol_sample.visit_policy = vec![0.0, 0.0];
    save_replay_slice(&[zero_pol_sample], &zero_pol_path).expect("save zero policy");
    assert_eq!(
        load_replay_buffer(&zero_pol_path, 16)
            .err()
            .expect("reject zero-sum visit_policy")
            .kind(),
        std::io::ErrorKind::InvalidData
    );

    // 7. Rename failure (target path is a directory) cleans up its unique temp sibling;
    //    atomic_write_json round-trips cleanly with zero leftover temps
    let dir_target = tmp.path().join("dir-target.lrb");
    std::fs::create_dir_all(&dir_target).expect("mkdir target");
    assert!(save_replay_slice(&[], &dir_target).is_err());

    let json_target = tmp.path().join("nested").join("atomic.json");
    lablife_store::io::atomic_write_json(&json_target, &serde_json::json!({"ok": true}), true)
        .expect("atomic json write");
    let parsed_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_target).expect("read json"))
            .expect("parse json");
    assert_eq!(parsed_json["ok"], true);

    let leftover_after_err: Vec<_> = std::fs::read_dir(tmp.path())
        .expect("readdir")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(
        leftover_after_err.is_empty(),
        "failed save_replay_slice must clean up temp file"
    );
}

#[test]
fn replay_shard_roundtrip_skips_corrupt_sibling_respects_max_round_capacity_and_legacy_fallback() {
    let tmp = test_temp_dir("lablife-replay-shards");

    let s0 = make_sample(1.0, 2, 2);
    let s1a = make_sample(2.0, 3, 3);
    let s1b = make_sample(3.0, 4, 2);
    let s3 = make_sample(4.0, 6, 4);
    let s5 = make_sample(5.0, 2, 2);

    let r00 = tmp.path().join("replay-r00.lrb");
    let r01 = tmp.path().join("replay-r01.lrb");
    let r02_corrupt = tmp.path().join("replay-r02.lrb");
    let r03 = tmp.path().join("replay-r03.lrb");
    let r05_future = tmp.path().join("replay-r05.lrb");
    let legacy = tmp.path().join("replay.bin");

    save_replay_slice(&[s0], &r00).expect("save r00");
    save_replay_slice(&[s1a, s1b], &r01).expect("save r01");
    std::fs::write(&r02_corrupt, b"BAD!corrupt-sibling").expect("write corrupt r02");
    save_replay_slice(&[s3], &r03).expect("save r03");
    save_replay_slice(&[s5], &r05_future).expect("save r05");

    // 1. Direct single-shard load preserves all fields accurately and enforces FIFO capacity.
    let single = load_replay_buffer(&r01, 1).expect("load r01 cap=1");
    assert_eq!(single.len(), 1);
    assert_eq!(single[0].player_count, 4);
    assert!((single[0].state_feat[0] - 3.0).abs() < 1e-3);
    assert!((single[0].policy_weight - 1.0).abs() < 1e-3);
    assert!((single[0].action_feats[1][0] - 3.25).abs() < 1e-3);

    // 2. Multi-shard load skips corrupt r02 and out-of-range r05 while preserving r00, r01, r03 in order!
    let loaded = load_replay_shards(tmp.path(), &legacy, 3, 16).expect("load shards");
    let tags: Vec<f32> = loaded.iter().map(|s| s.state_feat[0]).collect();
    assert_eq!(tags.len(), 4);
    for (got, expected) in tags.iter().zip([1.0f32, 2.0, 3.0, 4.0]) {
        assert!(
            (got - expected).abs() < 1e-3,
            "got {got}, expected {expected}"
        );
    }
    assert_eq!(loaded[0].player_count, 2);
    assert_eq!(loaded[1].player_count, 3);
    assert_eq!(loaded[2].player_count, 4);
    assert_eq!(loaded[3].player_count, 6);
    assert_eq!(loaded[3].action_feats.len(), 4);
    assert!((loaded[3].rem_turns_target - 0.5).abs() < 1e-3);

    // 3. Capacity smaller than valid sample count keeps the newest rounds FIFO.
    let capped = load_replay_shards(tmp.path(), &legacy, 3, 2).expect("load shards cap=2");
    let capped_tags: Vec<f32> = capped.iter().map(|s| s.state_feat[0]).collect();
    assert_eq!(capped_tags.len(), 2);
    for (got, expected) in capped_tags.iter().zip([3.0f32, 4.0]) {
        assert!(
            (got - expected).abs() < 1e-3,
            "got {got}, expected {expected}"
        );
    }

    // 4. Empty shard directory falls back to legacy monolithic `replay.bin` when present, or empty otherwise.
    let empty_dir = tmp.path().join("no-shards");
    std::fs::create_dir_all(&empty_dir).expect("mkdir no-shards");
    let none_loaded = load_replay_shards(&empty_dir, &legacy, 10, 8).expect("load empty");
    assert!(none_loaded.is_empty());

    let mut legacy_buf = VecDeque::new();
    legacy_buf.push_back(make_sample(7.0, 3, 2));
    save_replay_buffer(&legacy_buf, &legacy).expect("save legacy");
    let from_legacy = load_replay_shards(&empty_dir, &legacy, 10, 8).expect("load legacy");
    assert_eq!(from_legacy.len(), 1);
    assert!((from_legacy[0].state_feat[0] - 7.0).abs() < 1e-3);
}

#[test]
fn compute_margin_targets_handles_standard_and_clamping() {
    // 1. Standard 3P scores relative to leader, divided by target_points = 10.
    let mut state =
        create_game("margin-3p", 3, 10, RulesetSpec::canonical(), None).expect("valid 3p game");
    state.players[0].score = 10;
    state.players[1].score = 5;
    state.players[2].score = -2;
    let m3 = compute_margin_targets(&state);
    assert!((m3[0] - 0.0).abs() < 1e-6);
    assert!((m3[1] - (-0.5)).abs() < 1e-6);
    assert!((m3[2] - (-1.2)).abs() < 1e-6);
    assert!(m3[3].abs() < 1e-6);

    // 2. Steep negative deficit clamps cleanly to -1.5.
    state.target_points = 4;
    state.players[0].score = 10;
    state.players[1].score = -2;
    state.players[2].score = 10;
    let m_clamped = compute_margin_targets(&state);
    assert!((m_clamped[0] - 0.0).abs() < 1e-6);
    assert!((m_clamped[1] - (-1.5)).abs() < 1e-6);
}

#[test]
fn compute_rank_targets_orders_by_outcome_then_score_and_averages_ties() {
    // 1. 4P with clear winner + 2-way tie for 2nd/3rd + sole last.
    let mut s4 =
        create_game("rank-4p", 4, 12, RulesetSpec::canonical(), None).expect("valid 4p game");
    s4.players[0].score = 12;
    s4.players[1].score = 6;
    s4.players[2].score = 6;
    s4.players[3].score = 2;
    let outcome4 = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let r4 = compute_rank_targets(&s4, &outcome4);
    assert!((r4[0] - 1.0).abs() < 1e-6);
    assert!((r4[1] - 0.5).abs() < 1e-6);
    assert!((r4[2] - 0.5).abs() < 1e-6);
    assert!((r4[3] - 0.0).abs() < 1e-6);

    // 2. 3P shared victory: outcome precedence beats raw score, shared winners average top slots.
    let mut s3 =
        create_game("rank-3p", 3, 10, RulesetSpec::canonical(), None).expect("valid 3p game");
    s3.players[0].score = 10;
    s3.players[1].score = 11; // higher score, but lost outcome (0.0 vs 0.5)
    s3.players[2].score = 10;
    let outcome3 = [0.5, 0.0, 0.5, 0.0, 0.0, 0.0];
    let r3 = compute_rank_targets(&s3, &outcome3);
    assert!((r3[0] - 0.75).abs() < 1e-6);
    assert!((r3[2] - 0.75).abs() < 1e-6);
    assert!((r3[1] - 0.0).abs() < 1e-6);
}
