//! Thin domain adapter bridging `lablife-solo` / `lablife-solo-ai` structs onto
//! `lablife_store::solo::SoloSqliteWriter`.

use anyhow::Result;
use lablife_solo::config::SoloConfig;
use lablife_solo_ai::{SoloEvalSummary, SoloScoreBreakdown};
use lablife_store::io::RunMetadata;
use lablife_store::solo::{
    SoloAblationRow, SoloConfigRow, SoloEvalRow, SoloScoreRow, SoloSqliteWriter, SoloSummaryRow,
};
use std::path::Path;

pub async fn open_solo_db(path: &Path) -> Result<SoloSqliteWriter> {
    Ok(SoloSqliteWriter::open(path).await?)
}

pub async fn insert_run(
    writer: &SoloSqliteWriter,
    run_id: &str,
    run_meta: &RunMetadata,
    games_per_tier: i64,
    notes: &str,
) -> Result<()> {
    writer
        .insert_run(run_id, run_meta, games_per_tier, notes)
        .await?;
    Ok(())
}

pub async fn upsert_config(writer: &SoloSqliteWriter, cfg: &SoloConfig) -> Result<()> {
    writer
        .upsert_config(&SoloConfigRow {
            config_id: cfg.config_id(),
            archetype: cfg.archetype.key().to_owned(),
            label: cfg.label.clone(),
            is_control: cfg.is_control,
            config_json: serde_json::to_string(cfg)?,
        })
        .await?;
    Ok(())
}

pub async fn insert_eval(
    writer: &SoloSqliteWriter,
    run_id: &str,
    s: &SoloEvalSummary,
) -> Result<()> {
    writer
        .insert_eval(&SoloEvalRow {
            run_id: run_id.to_owned(),
            config_id: s.config_id.clone(),
            agent_tier: s.agent_tier.clone(),
            num_games: i64::from(s.num_games),
            win_rate: f64::from(s.win_rate),
            avg_turns: f64::from(s.avg_turns),
            avg_progress_norm: f64::from(s.avg_progress_norm),
            zero_exit_rate: f64::from(s.zero_exit_rate),
            pure_rotary_rate: f64::from(s.pure_rotary_rate),
            stall_rotary_rate: f64::from(s.stall_rotary_rate),
            unique_coord_ratio: f64::from(s.unique_coord_ratio),
            charm_cmd_pick_rate: f64::from(s.charm_cmd_pick_rate),
            charm_cmd_offer_rate: f64::from(s.charm_cmd_offer_rate),
            sanctuary_use_rate: f64::from(s.sanctuary_use_rate),
            clutch_rate: f64::from(s.clutch_rate),
            walking_dead_frac: f64::from(s.walking_dead_frac),
            avg_q_gap: f64::from(s.avg_q_gap),
            avg_max_no_progress: f64::from(s.avg_max_no_progress),
            min_power_pick_rate: f64::from(s.min_power_pick_rate),
            defeat_reasons_json: serde_json::to_string(&s.defeat_reasons)?,
            power_offered_json: serde_json::to_string(&s.power_offered)?,
            power_picked_json: serde_json::to_string(&s.power_picked)?,
            mode_metrics_json: serde_json::to_string(&s.mode_metrics)?,
        })
        .await?;
    Ok(())
}

pub async fn insert_score(
    writer: &SoloSqliteWriter,
    run_id: &str,
    config_id: &str,
    sc: &SoloScoreBreakdown,
) -> Result<()> {
    writer
        .insert_score(&SoloScoreRow {
            run_id: run_id.to_owned(),
            config_id: config_id.to_owned(),
            total: f64::from(sc.total),
            sk: f64::from(sc.sk),
            dr: f64::from(sc.dr),
            tn: f64::from(sc.tn),
            ae: f64::from(sc.ae),
            sf: f64::from(sc.sf),
            mn: f64::from(sc.mn),
            pass_phase0: sc.pass_phase0,
            notes: sc.notes.clone(),
        })
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_ablation(
    writer: &SoloSqliteWriter,
    run_id: &str,
    base_config_id: &str,
    ablation_config_id: &str,
    ablation_kind: &str,
    win_rate_delta: f32,
    progress_delta: f32,
    policy_jsd: f32,
    num_seeds: u32,
) -> Result<()> {
    writer
        .insert_ablation(&SoloAblationRow {
            run_id: run_id.to_owned(),
            base_config_id: base_config_id.to_owned(),
            ablation_config_id: ablation_config_id.to_owned(),
            ablation_kind: ablation_kind.to_owned(),
            win_rate_delta: f64::from(win_rate_delta),
            progress_delta: f64::from(progress_delta),
            policy_jsd: f64::from(policy_jsd),
            num_seeds: i64::from(num_seeds),
        })
        .await?;
    Ok(())
}

pub async fn load_summary_rows(writer: &SoloSqliteWriter) -> Result<Vec<SoloSummaryRow>> {
    Ok(writer.read_summary_rows(25).await?)
}

pub async fn checkpoint_and_close(writer: SoloSqliteWriter) -> Result<()> {
    writer.close(true).await;
    Ok(())
}
