//! Fail-closed resume provenance verification for `lablife-solo-az bayes-explore`.
//!
//! Ensures an existing SQLite database is never overwritten or silently mixed with incompatible
//! `engine`, `deck_mode`, simulator version, `az_sims`, or neural checkpoint weights before
//! `SoloSqliteWriter::insert_run` mutates `solo_runs`.

use super::BayesExploreArgs;
use crate::provenance::capture_run_metadata_exact;
use anyhow::Result;
use lablife_store::io::RunMetadata;
use lablife_store::solo::SoloRunRow;
use std::collections::HashMap;

/// Simulator/rules compatibility tag stamped into `solo_runs.notes` (`sim=v65`).
/// Legacy Wave 6.5 DBs created before this tag existed are treated as compatible with `v65`.
pub const SIM_COMPAT_VERSION: &str = "v65";

/// Expected provenance of the currently launching `bayes-explore` invocation.
#[derive(Debug, Clone, Copy)]
pub struct ExpectedProvenance<'a> {
    pub engine_mode: &'a str,
    pub deck_mode: &'a str,
    pub az_sims: usize,
    pub model_sha256: Option<&'a str>,
    pub model_display: &'a str,
}

/// Parses `key=value` pairs from pipe-delimited `solo_runs.notes` strings
/// (e.g. `Cross-Mode Solo Bayes Explorer | engine=heuristic | deck=per-seed | ...`).
#[must_use]
pub fn parse_notes_kv(notes: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for segment in notes.split('|') {
        if let Some((k, v)) = segment.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty() {
                map.insert(key.to_owned(), val.to_owned());
            }
        }
    }
    map
}

/// Validates that an existing `bayes-explore*` run matches the active invocation before
/// `insert_run` updates `solo_runs`.
pub fn verify_resume_provenance(
    existing_run: &SoloRunRow,
    existing_meta: Option<&RunMetadata>,
    expected: &ExpectedProvenance<'_>,
) -> Result<()> {
    let kv = parse_notes_kv(&existing_run.notes);
    let stored_engine = kv.get("engine").map(String::as_str).ok_or_else(|| {
        anyhow::anyhow!(
            "refusing to resume run `{}`: missing `engine=` provenance tag in solo_runs.notes ({:?})",
            existing_run.run_id,
            existing_run.notes
        )
    })?;
    if stored_engine != expected.engine_mode {
        anyhow::bail!(
            "refusing to resume run `{}`: engine mismatch (DB has `{stored_engine}`, invocation has `{}`)",
            existing_run.run_id,
            expected.engine_mode
        );
    }

    let stored_deck = kv.get("deck").map(String::as_str).ok_or_else(|| {
        anyhow::anyhow!(
            "refusing to resume run `{}`: missing `deck=` provenance tag in solo_runs.notes ({:?})",
            existing_run.run_id,
            existing_run.notes
        )
    })?;
    if stored_deck != expected.deck_mode {
        anyhow::bail!(
            "refusing to resume run `{}`: deck_mode mismatch (DB has `{stored_deck}`, invocation has `{}` — pass `--deck-mode {stored_deck}`)",
            existing_run.run_id,
            expected.deck_mode
        );
    }

    if let Some(stored_sim) = kv.get("sim").map(String::as_str)
        && stored_sim != SIM_COMPAT_VERSION
    {
        anyhow::bail!(
            "refusing to resume run `{}`: sim version mismatch (DB has `{stored_sim}`, binary expects `{SIM_COMPAT_VERSION}`)",
            existing_run.run_id
        );
    }

    if expected.engine_mode == "neural" {
        let stored_sims = kv.get("az_sims").map(String::as_str).ok_or_else(|| {
            anyhow::anyhow!(
                "refusing to resume neural run `{}`: missing `az_sims=` tag in solo_runs.notes",
                existing_run.run_id
            )
        })?;
        let expected_sims = expected.az_sims.to_string();
        if stored_sims != expected_sims {
            anyhow::bail!(
                "refusing to resume neural run `{}`: az_sims mismatch (DB has `{stored_sims}`, invocation has `{expected_sims}`)",
                existing_run.run_id
            );
        }

        let expected_sha = expected.model_sha256.ok_or_else(|| {
            anyhow::anyhow!("internal error: neural mode missing computed model SHA-256")
        })?;
        if let Some(stored_sha) = existing_meta.and_then(|m| m.parent_model_sha256.as_deref()) {
            if stored_sha != expected_sha {
                anyhow::bail!(
                    "refusing to resume neural run `{}`: model checkpoint SHA-256 mismatch (DB has `{stored_sha}`, invocation has `{expected_sha}`)",
                    existing_run.run_id
                );
            }
        } else {
            let stored_model = kv.get("model").map(String::as_str).ok_or_else(|| {
                anyhow::anyhow!(
                    "refusing to resume neural run `{}`: missing both `runs.parent_model_sha256` and `model=` tag in solo_runs.notes",
                    existing_run.run_id
                )
            })?;
            if stored_model != expected.model_display {
                anyhow::bail!(
                    "refusing to resume neural run `{}`: missing `parent_model_sha256` and `model=` mismatch (DB has `{stored_model}`, invocation has `{}`)",
                    existing_run.run_id,
                    expected.model_display
                );
            }
        }
    }

    Ok(())
}

/// Verifies an existing `bayes-explore*` run's provenance (if present) and constructs the new
/// `(run_id, RunMetadata, notes)` tuple before `SoloSqliteWriter::insert_run` mutates `solo_runs`.
pub(super) fn resolve_and_verify_run(
    args: &BayesExploreArgs,
    existing_run: Option<&SoloRunRow>,
    existing_runs: &[RunMetadata],
    engine_mode: &str,
    deck_mode_str: &str,
    model_sha256: Option<String>,
    total_cells: usize,
) -> Result<(String, RunMetadata, String)> {
    let model_display = args
        .model
        .as_ref()
        .map_or("none(heuristic)", |p| p.to_str().unwrap_or("custom"));
    if let Some(run) = existing_run {
        if !run.run_id.starts_with("bayes-explore") {
            anyhow::bail!(
                "refusing to resume non-bayes-explore DB (latest run_id=`{}`); use a dedicated `bayes-explore` DB path",
                run.run_id
            );
        }
        let existing_meta = existing_runs.iter().find(|r| r.run_id == run.run_id);
        verify_resume_provenance(
            run,
            existing_meta,
            &ExpectedProvenance {
                engine_mode,
                deck_mode: deck_mode_str,
                az_sims: args.az_sims,
                model_sha256: model_sha256.as_deref(),
                model_display,
            },
        )?;
    }

    let run_meta = capture_run_metadata_exact(
        format!("lablife-solo-az bayes-explore --deck-mode {deck_mode_str}"),
        &format!(
            "engine={engine_mode};deck={deck_mode_str};sim={SIM_COMPAT_VERSION};modes=4;cells={total_cells};alpha={:.2};screen={}/{};promote={}/{};max_cell={};oracle={};az_sims={}",
            args.frontier_alpha,
            args.screen_budget,
            args.screen_games,
            args.promote_budget,
            args.promote_games,
            args.max_cell_games,
            args.oracle_games,
            args.az_sims
        ),
        model_sha256,
        Some(args.seed.to_string()),
    );
    let run_id = existing_run
        .map(|r| r.run_id.clone())
        .filter(|id| id.starts_with("bayes-explore"))
        .unwrap_or_else(|| format!("bayes-explore-{}", run_meta.run_id));
    let notes = format!(
        "Cross-Mode Solo Bayes Explorer | engine={engine_mode} | deck={deck_mode_str} | sim={SIM_COMPAT_VERSION} | model={model_display} | cells={total_cells} | screen={}x{} | promote={}x{} | max_cell={} | oracle={} | az_sims={}",
        args.screen_budget,
        args.screen_games,
        args.promote_budget,
        args.promote_games,
        args.max_cell_games,
        args.oracle_games,
        args.az_sims
    );
    Ok((run_id, run_meta, notes))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::panic)]
    use super::*;

    fn wave65_run(notes: &str) -> SoloRunRow {
        SoloRunRow {
            run_id: "bayes-explore-run-fcbcbf48c285f196".to_owned(),
            started_at: "2027-01-01T00:00:00Z".to_owned(),
            git_sha: "abc123".to_owned(),
            host: "cosmo".to_owned(),
            games_per_tier: 96,
            notes: notes.to_owned(),
        }
    }

    fn meta_with_sha(sha: Option<&str>) -> RunMetadata {
        RunMetadata {
            run_id: "bayes-explore-run-fcbcbf48c285f196".to_owned(),
            command: "lablife-solo-az bayes-explore".to_owned(),
            git_sha: "abc123".to_owned(),
            git_dirty: false,
            started_at: "2027-01-01T00:00:00Z".to_owned(),
            host: "cosmo".to_owned(),
            config_hash: "00".to_owned(),
            parent_model_sha256: sha.map(str::to_owned),
            rng_seed: Some("2026".to_owned()),
        }
    }

    #[test]
    fn provenance_accepts_legacy_wave65_and_rejects_mismatches() {
        let wave65_notes = "Cross-Mode Solo Bayes Explorer | engine=heuristic | deck=per-seed | model=none(heuristic) | cells=42480 | screen=12x32 | promote=4x96 | oracle=64 | az_sims=128";
        let run = wave65_run(wave65_notes);
        let ok = ExpectedProvenance {
            engine_mode: "heuristic",
            deck_mode: "per-seed",
            az_sims: 128,
            model_sha256: None,
            model_display: "none(heuristic)",
        };
        assert!(verify_resume_provenance(&run, None, &ok).is_ok());

        let bad_deck = ExpectedProvenance {
            deck_mode: "canonical",
            ..ok
        };
        assert!(
            verify_resume_provenance(&run, None, &bad_deck)
                .expect_err("deck mismatch")
                .to_string()
                .contains("deck_mode mismatch")
        );

        let bad_engine = ExpectedProvenance {
            engine_mode: "neural",
            model_sha256: Some("deadbeef"),
            model_display: "m.llnn",
            ..ok
        };
        assert!(
            verify_resume_provenance(&run, None, &bad_engine)
                .expect_err("engine mismatch")
                .to_string()
                .contains("engine mismatch")
        );

        let bad_sim = wave65_run(&format!("{wave65_notes} | sim=v66"));
        assert!(
            verify_resume_provenance(&bad_sim, None, &ok)
                .expect_err("sim mismatch")
                .to_string()
                .contains("sim version mismatch")
        );

        let neural_notes = "Cross-Mode Solo Bayes Explorer | engine=neural | deck=per-seed | sim=v65 | model=best.llnn | az_sims=128";
        let nrun = wave65_run(neural_notes);
        let nmeta = meta_with_sha(Some("aaa111"));
        let nok = ExpectedProvenance {
            engine_mode: "neural",
            deck_mode: "per-seed",
            az_sims: 128,
            model_sha256: Some("aaa111"),
            model_display: "moved/path/best.llnn",
        };
        assert!(verify_resume_provenance(&nrun, Some(&nmeta), &nok).is_ok());
        assert!(
            verify_resume_provenance(
                &nrun,
                Some(&nmeta),
                &ExpectedProvenance {
                    model_sha256: Some("bbb222"),
                    ..nok
                }
            )
            .expect_err("sha mismatch")
            .to_string()
            .contains("SHA-256 mismatch")
        );
        assert!(
            verify_resume_provenance(
                &nrun,
                Some(&nmeta),
                &ExpectedProvenance { az_sims: 64, ..nok }
            )
            .expect_err("sims mismatch")
            .to_string()
            .contains("az_sims mismatch")
        );
    }
}
