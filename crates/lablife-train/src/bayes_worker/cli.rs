use super::engine::BayesWorkerEngine;
use super::protocol::{WorkerRequest, WorkerResponse};
use anyhow::{Context, Result};
use lablife_ai::fast_net::FastNet;
use std::io::{BufRead, Write};
use std::path::Path;

fn write_worker_response(
    stdout: &mut impl Write,
    resp: &WorkerResponse,
    label: &str,
) -> Result<()> {
    let encoded = serde_json::to_string(resp)
        .with_context(|| format!("serialize bayes-worker {label} response"))?;
    writeln!(stdout, "{encoded}")
        .with_context(|| format!("write bayes-worker {label} response"))?;
    stdout
        .flush()
        .with_context(|| format!("flush bayes-worker {label} response"))?;
    Ok(())
}

/// Persistent Metal GPU batch worker for the Streaming Rate-Shrunk Bayesian Explorer.
/// Warms up `GpuEvalServer` ONCE (~26s), then serves continuous micro-batches over
/// line-delimited JSON stdin/stdout with duplicate-deal skill pairing and crash-safe WAL persistence.
pub fn run_bayes_worker(
    net: &FastNet,
    state_dir: &Path,
    wave: u8,
    workers: usize,
    fibers_per_bank: usize,
) -> Result<()> {
    let mut engine = BayesWorkerEngine::new(net, state_dir, wave, workers, fibers_per_bank)?;
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();

    let ready_resp = engine.ready_response();
    write_worker_response(&mut stdout, &ready_resp, "ready")?;

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: WorkerRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let st = engine.status();
                let err_resp = WorkerResponse {
                    ok: false,
                    batch_id: st.batch_id,
                    wall_sec: 0.0,
                    games_run: 0,
                    leaves_run: 0,
                    games_per_sec: 0.0,
                    evals_per_sec: 0.0,
                    avg_batch_size: 0.0,
                    total_games_run: st.total_games_run,
                    total_leaves_run: st.total_leaves_run,
                    cells: Vec::new(),
                    error: Some(format!("invalid request JSON: {e}")),
                };
                write_worker_response(&mut stdout, &err_resp, "error")?;
                continue;
            }
        };

        match req {
            WorkerRequest::Shutdown => {
                engine.flush_and_compact();
                let st = engine.status();
                let resp = WorkerResponse {
                    ok: true,
                    batch_id: st.batch_id,
                    wall_sec: 0.0,
                    games_run: 0,
                    leaves_run: 0,
                    games_per_sec: 0.0,
                    evals_per_sec: 0.0,
                    avg_batch_size: 0.0,
                    total_games_run: st.total_games_run,
                    total_leaves_run: st.total_leaves_run,
                    cells: Vec::new(),
                    error: None,
                };
                write_worker_response(&mut stdout, &resp, "shutdown")?;
                break;
            }
            WorkerRequest::Status => {
                let resp = engine.status();
                write_worker_response(&mut stdout, &resp, "status")?;
            }
            WorkerRequest::Batch { batch_id, tasks } => {
                let resp = engine.run_batch(batch_id, &tasks);
                write_worker_response(&mut stdout, &resp, "batch")?;
            }
        }
    }
    engine.flush_and_compact();
    Ok(())
}
