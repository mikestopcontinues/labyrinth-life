#![allow(clippy::expect_used, clippy::panic)]

use super::manifest::{
    CONFIRM_MANIFEST_SCHEMA_VERSION, ConfirmManifest, ContrastPairing, ContrastSpec,
    load_confirm_manifest, validate_confirm_manifest,
};
use super::report::{ConfirmSummaryReport, build_contrasts};
use super::runner::{ConfirmArgs, mode_confirm_namespace, run_confirm};
use super::stats::{
    PerSeedRecord, ablation_expected_sign, bootstrap_quantile_indices,
    compute_mn_neutralized_total, holm_bonferroni, mcnemar_exact_two_sided_p,
    paired_bootstrap_diff_ci, unpaired_two_proportion_p, wilson_interval_95,
};
use crate::bayes::signature_ablations_for;
use crate::deck_mode::SoloDeckMode;
use crate::rng_seed::{SoloRngPurpose, derive_solo_action_seed};
use lablife_solo::config::{
    ErosionRule, RivalBoardMode, SoloArchetypeConfig, SoloConfig, UsurperObsession,
};
use lablife_solo::types::SplitMix64;
use lablife_solo_ai::SoloScoreBreakdown;
use lablife_store::solo::{SoloSqliteReader, SoloSqliteWriter};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn frozen_manifest_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("manifests/solo-confirm-v1-26.json")
}

#[test]
fn rng_seed_independence_and_paired_crn_sharing() {
    const N_GAMES: u32 = 192;
    const DRAWS_PER_GAME: usize = 128;
    let ns = "solo-confirm-v1-shadow-hunt";

    let mut all_draws: HashSet<u64> = HashSet::with_capacity(N_GAMES as usize * DRAWS_PER_GAME);
    let mut prev_stream: Option<HashSet<u64>> = None;
    let mut adjacent_overlaps = 0usize;

    for i in 0..N_GAMES {
        let s = derive_solo_action_seed(ns, i, SoloRngPurpose::GameAction, "exp128");
        let mut rng = SplitMix64::new(s);
        let mut cur_stream = HashSet::with_capacity(DRAWS_PER_GAME);
        for _ in 0..DRAWS_PER_GAME {
            let v = rng.next_u64();
            all_draws.insert(v);
            cur_stream.insert(v);
        }
        if let Some(prev) = &prev_stream
            && prev.intersection(&cur_stream).next().is_some()
        {
            adjacent_overlaps += 1;
        }
        prev_stream = Some(cur_stream);
    }

    assert_eq!(
        all_draws.len(),
        N_GAMES as usize * DRAWS_PER_GAME,
        "expected 24,576 distinct draws across 192 games"
    );
    assert_eq!(adjacent_overlaps, 0, "expected 0/191 adjacent overlaps");

    // Deliberate CRN pairing: same (namespace, replicate, purpose, tier) is identical regardless of arm.
    let arm_a = derive_solo_action_seed(ns, 42, SoloRngPurpose::GameAction, "exp128");
    let arm_b = derive_solo_action_seed(ns, 42, SoloRngPurpose::GameAction, "exp128");
    assert_eq!(arm_a, arm_b);

    // Distinct tier, purpose, or namespace yields independent seeds.
    assert_ne!(
        arm_a,
        derive_solo_action_seed(ns, 42, SoloRngPurpose::GameAction, "clb32")
    );
    assert_ne!(
        arm_a,
        derive_solo_action_seed(ns, 42, SoloRngPurpose::NeuralEval, "exp128")
    );
    assert_ne!(
        arm_a,
        derive_solo_action_seed(
            "solo-confirm-v2-shadow-hunt",
            42,
            SoloRngPurpose::GameAction,
            "exp128"
        )
    );
}

#[test]
fn confirm_seed_namespace_has_zero_overlap_with_discovery() {
    let modes = [
        "shadow-hunt",
        "usurpers-wake",
        "the-other-you",
        "patron-tour",
    ];
    let mut discovery = HashSet::new();
    let mut confirm = HashSet::new();
    for mode in modes {
        for i in 0..192u32 {
            discovery.insert(format!("solo-bayes-high-{mode}:{i}"));
            discovery.insert(format!("solo-bayes-screen-{mode}:{i}"));
            confirm.insert(format!(
                "{}:{i}",
                mode_confirm_namespace("solo-confirm-v1", mode)
            ));
        }
    }
    assert_eq!(discovery.intersection(&confirm).count(), 0);
}

#[test]
fn independent_usurpers_wake_ablations_include_all_enabled_toggles() {
    let mut cfg = SoloConfig::usurpers_wake_baseline();
    cfg.common.erosion = ErosionRule::WakeCollapse;
    if let SoloArchetypeConfig::UsurpersWake {
        rival_board_mode,
        obsession,
        ..
    } = &mut cfg.archetype
    {
        *rival_board_mode = RivalBoardMode::ClockworkAdvanceGapPause;
        *obsession = UsurperObsession::FixedRedirectDenyStun;
    }
    let kinds: HashSet<&str> = signature_ablations_for(&cfg)
        .into_iter()
        .map(|a| a.kind)
        .collect();
    assert!(kinds.contains("dead-charm-command-120"));
    assert!(kinds.contains("no-erosion"));
    assert!(kinds.contains("no-gap-pause"));
    assert!(kinds.contains("no-obsession"));
}

#[test]
fn frozen_25_manifest_validates_and_rejects_bad_manifests() {
    let path = frozen_manifest_path();
    let (manifest, _raw) = load_confirm_manifest(&path).expect("load frozen 25 manifest");
    assert_eq!(manifest.schema_version, CONFIRM_MANIFEST_SCHEMA_VERSION);
    assert_eq!(manifest.entries.len(), 26);
    assert_eq!(manifest.primary_contrasts.len(), 13);
    assert_eq!(
        manifest
            .primary_contrasts
            .iter()
            .filter(|c| c.pairing == ContrastPairing::Paired)
            .count(),
        12
    );
    assert_eq!(
        manifest
            .primary_contrasts
            .iter()
            .filter(|c| c.pairing == ContrastPairing::Unpaired)
            .count(),
        1
    );
    assert!(manifest.entries.iter().any(|e| e.id == "shadow-2-d32"));

    // Reject cross-archetype contrast labeled as `paired`.
    let mut bad_pair = manifest.clone();
    bad_pair.primary_contrasts.push(ContrastSpec {
        base_id: "tour-1".to_owned(),
        candidate_id: "shadow-1".to_owned(),
        pairing: ContrastPairing::Paired,
    });
    assert!(validate_confirm_manifest(&bad_pair).is_err());

    let groups: HashSet<&str> = manifest.entries.iter().map(|e| e.group.as_str()).collect();
    for g in [
        "finalist",
        "v7-baseline",
        "wave1-preset",
        "pareto-extra",
        "diva-contrast",
    ] {
        assert!(groups.contains(g), "missing group `{g}`");
    }
    let v7_count = manifest
        .entries
        .iter()
        .filter(|e| e.group == "v7-baseline")
        .count();
    assert_eq!(v7_count, 4);

    // Reject duplicate entry ID
    let mut dup_id = manifest.clone();
    let first_id = dup_id.entries[0].id.clone();
    dup_id.entries[1].id = first_id;
    assert!(validate_confirm_manifest(&dup_id).is_err());

    // Reject unsupported schema_version
    let mut bad_ver = manifest.clone();
    bad_ver.schema_version = 99;
    assert!(validate_confirm_manifest(&bad_ver).is_err());

    // Reject control entry
    let mut ctrl = manifest.clone();
    ctrl.entries[0].config.is_control = true;
    assert!(validate_confirm_manifest(&ctrl).is_err());

    // Reject unknown field via strict deserialization
    let unknown_field = r#"{
        "schema_version": 1,
        "manifest_id": "bad",
        "description": "bad",
        "unexpected_extra_key": true,
        "entries": []
    }"#;
    assert!(serde_json::from_str::<ConfirmManifest>(unknown_field).is_err());
}

#[test]
fn stats_wilson_mcnemar_holm_bootstrap_and_mn75_sanity() {
    let (lo, hi) = wilson_interval_95(96, 192);
    assert!((0.42..=0.44).contains(&lo), "wilson lo={lo}");
    assert!((0.56..=0.58).contains(&hi), "wilson hi={hi}");

    assert!((mcnemar_exact_two_sided_p(0, 0) - 1.0).abs() < 1e-12);
    assert!(mcnemar_exact_two_sided_p(0, 12) < 0.001);
    assert!((mcnemar_exact_two_sided_p(5, 5) - 1.0).abs() < 1e-12);

    let adj = holm_bonferroni(&[0.01, 0.04, 0.20]);
    assert!((adj[0] - 0.03).abs() < 1e-12);
    assert!((adj[1] - 0.08).abs() < 1e-12);
    assert!((adj[2] - 0.20).abs() < 1e-12);

    let pairs = vec![(false, true); 10];
    let (b_lo, b_hi) = paired_bootstrap_diff_ci(&pairs, 500, 77);
    assert!((b_lo - 1.0).abs() < 1e-9 && (b_hi - 1.0).abs() < 1e-9);

    assert_eq!(ablation_expected_sign("no-diva-selfie"), -1);
    assert_eq!(ablation_expected_sign("no-taste-persona"), 1);
    assert_eq!(ablation_expected_sign("no-obsession"), 0);

    let sc = SoloScoreBreakdown {
        total: 90.0,
        sk: 90.0,
        dr: 90.0,
        tn: 90.0,
        ae: 90.0,
        sf: 90.0,
        mn: 100.0,
        pass_phase0: true,
        notes: String::new(),
    };
    let mn75 = compute_mn_neutralized_total(&sc);
    assert!((mn75 - 88.5).abs() < 1e-6);

    // 0-based empirical bootstrap quantile indices: ceil(p * B) - 1
    assert_eq!(bootstrap_quantile_indices(2000), (49, 1949));
    assert_eq!(bootstrap_quantile_indices(100), (2, 97));
    assert!(unpaired_two_proportion_p(50, 100, 50, 100) > 0.99);
    assert!(unpaired_two_proportion_p(10, 100, 90, 100) < 1e-6);
}

#[test]
fn holm_families_isolate_exp128_clb32_and_unpaired_contrasts() {
    let mk_recs = |entry_id: &str, tier: &str, wins: &[bool]| -> Vec<PerSeedRecord> {
        wins.iter()
            .enumerate()
            .map(|(i, &w)| PerSeedRecord {
                entry_id: entry_id.to_owned(),
                config_id: entry_id.to_owned(),
                archetype: "shadow-hunt".to_owned(),
                tier: tier.to_owned(),
                ablation: None,
                seed_idx: i as u32,
                deal_seed: format!("ns:{i}"),
                action_seed: i as u64,
                deck_mode: "canonical".to_owned(),
                won: w,
                turns: 12,
                progress_norm: 1.0,
                scoring_entries: 4,
                unique_scored_coords: 4,
                clutch: false,
                defeat_reason: None,
            })
            .collect()
    };

    let mut map: HashMap<(String, String), Vec<PerSeedRecord>> = HashMap::new();
    // Paired exp128: single contrast (p_holm MUST equal p_raw even with clb32 & unpaired present!)
    map.insert(
        ("a".into(), "exp128".into()),
        mk_recs("a", "exp128", &[false; 10]),
    );
    map.insert(
        ("b".into(), "exp128".into()),
        mk_recs(
            "b",
            "exp128",
            &[true, true, true, true, true, true, true, true, false, false],
        ),
    );
    // Paired clb32: tiny p-value that would alter exp128 Holm if pooled!
    map.insert(
        ("a".into(), "clb32".into()),
        mk_recs("a", "clb32", &[false; 10]),
    );
    map.insert(
        ("b".into(), "clb32".into()),
        mk_recs("b", "clb32", &[true; 10]),
    );
    // Cross-mode unpaired contrast
    map.insert(
        ("c".into(), "exp128".into()),
        mk_recs("c", "exp128", &[false; 10]),
    );
    map.insert(
        ("c".into(), "clb32".into()),
        mk_recs("c", "clb32", &[false; 10]),
    );

    let specs = vec![
        ContrastSpec {
            base_id: "a".into(),
            candidate_id: "b".into(),
            pairing: ContrastPairing::Paired,
        },
        ContrastSpec {
            base_id: "c".into(),
            candidate_id: "b".into(),
            pairing: ContrastPairing::Unpaired,
        },
    ];
    let (paired, unpaired) = build_contrasts(&specs, &map, 200);
    assert_eq!(paired.len(), 2);
    assert_eq!(unpaired.len(), 2);
    for p in &paired {
        assert!(
            (p.mcnemar_p_holm - p.mcnemar_p_two_sided).abs() < 1e-12,
            "single paired contrast per tier must not be penalized by other tier or unpaired family"
        );
    }
    for u in &unpaired {
        assert!((u.z_test_p_holm - u.z_test_p_two_sided).abs() < 1e-12);
    }
}

#[tokio::test]
async fn confirm_end_to_end_canonical_and_per_seed_with_identity_control_and_rejection() {
    let (full, _) = load_confirm_manifest(&frozen_manifest_path()).expect("load full manifest");
    let mini = ConfirmManifest {
        schema_version: 1,
        manifest_id: "mini-smoke".to_owned(),
        description: "2-config smoke test".to_owned(),
        primary_contrasts: vec![ContrastSpec {
            base_id: "tour-bgg-diva-off".to_owned(),
            candidate_id: "tour-bgg-diva-on".to_owned(),
            pairing: ContrastPairing::Paired,
        }],
        entries: full
            .entries
            .into_iter()
            .filter(|e| matches!(e.id.as_str(), "tour-bgg-diva-off" | "tour-bgg-diva-on"))
            .collect(),
    };
    assert_eq!(mini.entries.len(), 2);

    let dir = tempfile::Builder::new()
        .prefix("lablife-solo-confirm-smoke-")
        .tempdir()
        .expect("tempdir");
    let mini_path = dir.path().join("mini.json");
    std::fs::write(
        &mini_path,
        serde_json::to_string_pretty(&mini).expect("json"),
    )
    .expect("write mini");
    let stop = AtomicBool::new(false);

    // Reject contaminating discovery namespace loudly.
    let bad_args = ConfirmArgs {
        manifest: mini_path.clone(),
        out_dir: dir.path().join("out-bad"),
        games: 4,
        threads: 4,
        deck_mode: SoloDeckMode::Canonical,
        seed_namespace: "solo-bayes-high".to_owned(),
        jsd_seeds: 2,
        base_mp_bgg: 7.40,
        solo_voter_share: 0.22,
        skip_identity_control: false,
        bootstrap_resamples: 200,
    };
    assert!(run_confirm(bad_args, &stop).await.is_err());

    // Reject directory containing live solo-bayes sentinel files or matching default data dir.
    for sentinel in ["solo-bayes.sqlite", "solo-bayes-status.json"] {
        let sentinel_dir = dir.path().join(format!("live-{sentinel}"));
        std::fs::create_dir_all(&sentinel_dir).expect("mkdir sentinel");
        std::fs::write(sentinel_dir.join(sentinel), b"{}").expect("write sentinel");
        let s_args = ConfirmArgs {
            manifest: mini_path.clone(),
            out_dir: sentinel_dir,
            games: 4,
            threads: 4,
            deck_mode: SoloDeckMode::Canonical,
            seed_namespace: "solo-confirm-smoke".to_owned(),
            jsd_seeds: 2,
            base_mp_bgg: 7.40,
            solo_voter_share: 0.22,
            skip_identity_control: true,
            bootstrap_resamples: 200,
        };
        assert!(run_confirm(s_args, &stop).await.is_err());
    }

    // Stopped/incomplete run must return Err, omit summary.json, and write summary.partial.json.
    let stop_dir = dir.path().join("out-stopped");
    let stopped_flag = AtomicBool::new(true);
    let stopped_args = ConfirmArgs {
        manifest: mini_path.clone(),
        out_dir: stop_dir.clone(),
        games: 4,
        threads: 4,
        deck_mode: SoloDeckMode::Canonical,
        seed_namespace: "solo-confirm-smoke".to_owned(),
        jsd_seeds: 2,
        base_mp_bgg: 7.40,
        solo_voter_share: 0.22,
        skip_identity_control: true,
        bootstrap_resamples: 200,
    };
    assert!(run_confirm(stopped_args, &stopped_flag).await.is_err());
    assert!(
        !stop_dir.join("summary.json").exists(),
        "stopped run must NOT publish summary.json"
    );
    let partial: ConfirmSummaryReport = serde_json::from_str(
        &std::fs::read_to_string(stop_dir.join("summary.partial.json")).expect("read partial"),
    )
    .expect("parse partial");
    assert!(!partial.complete);
    assert!(partial.completed_at.is_none());

    for (mode, sub) in [
        (SoloDeckMode::Canonical, "out-canon"),
        (SoloDeckMode::PerSeed, "out-per-seed"),
    ] {
        let out_dir = dir.path().join(sub);
        let args = ConfirmArgs {
            manifest: mini_path.clone(),
            out_dir: out_dir.clone(),
            games: 4,
            threads: 4,
            deck_mode: mode,
            seed_namespace: "solo-confirm-smoke".to_owned(),
            jsd_seeds: 2,
            base_mp_bgg: 7.40,
            solo_voter_share: 0.22,
            skip_identity_control: false,
            bootstrap_resamples: 200,
        };
        let rep = run_confirm(args, &stop).await.expect("run_confirm");
        assert_ne!(rep.git_sha, "unknown", "expected real git SHA");
        assert!(rep.complete);
        assert!(rep.completed_at.is_some());
        assert_eq!(rep.manifest_sha256.len(), 64);
        assert_eq!(rep.entries.len(), 2);
        assert_eq!(rep.contrasts.len(), 2);
        let id_ctrl = rep.identity_control.expect("identity control ran");
        assert!(id_ctrl.passed, "identity control must pass exactly");
        assert_eq!(id_ctrl.win_delta, 0.0);
        assert_eq!(id_ctrl.policy_jsd, 0.0);

        let parsed: ConfirmSummaryReport = serde_json::from_str(
            &std::fs::read_to_string(out_dir.join("summary.json")).expect("read summary"),
        )
        .expect("parse summary");
        assert_eq!(parsed.deck_mode, mode.as_str());

        let jsonl = std::fs::read_to_string(out_dir.join("per_seed.jsonl")).expect("read jsonl");
        let recs: Vec<PerSeedRecord> = jsonl
            .lines()
            .map(|l| serde_json::from_str(l).expect("parse record"))
            .collect();
        assert_ne!(recs.len(), 0);

        let writer = SoloSqliteWriter::open(&out_dir.join("confirm.sqlite"))
            .await
            .expect("open confirm db");
        let snap = {
            let mut conn = writer.pool().acquire().await.expect("conn");
            SoloSqliteReader::read_dataset_snapshot(&mut conn)
                .await
                .expect("snap")
        };
        writer.close(false).await;
        assert_eq!(snap.configs.len(), 2);
        assert_eq!(snap.evals.len(), 10);
        assert!(snap.configs.iter().all(|c| !c.is_control));
        assert!(
            snap.ablations
                .iter()
                .all(|a| a.ablation_config_id.contains("#abl:"))
        );
    }
}
