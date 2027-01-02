#![forbid(unsafe_code)]

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use lablife_labd::solo::auto_sync::{AutoSyncConfig, spawn_auto_solo_sync};
use lablife_labd::{LabdConfig, LabdState, build_router};
use lablife_store::io::{ShutdownGuard, init_tracing};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::process::{Child, Command};

#[derive(Debug, Parser)]
#[command(
    name = "lablife-labd",
    about = "Labyrinth Life local research daemon & dev orchestrator"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Serve the `LLLab` REST API (and optional built SPA static assets).
    Serve {
        #[arg(long, default_value_t = 4175)]
        port: u16,
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long)]
        data_dir: Option<PathBuf>,
        #[arg(long)]
        static_dir: Option<PathBuf>,
    },
    /// Start `lablife-labd serve` alongside `apps/lllab` Vite SPA with graceful shutdown.
    Dev {
        #[arg(long, default_value_t = 4175)]
        api_port: u16,
        #[arg(long, default_value_t = 4174)]
        ui_port: u16,
        #[arg(long)]
        data_dir: Option<PathBuf>,
    },
}

/// Terminates a child process and its entire Unix process group (`-pgid`) cleanly via
/// `SIGTERM` followed by a bounded grace window and `SIGKILL`, preventing orphaned
/// `node .../vite` grandchildren on shutdown without `unsafe`.
async fn kill_process_group_graceful(child: &mut Child, pid: Option<u32>, grace: Duration) {
    #[cfg(unix)]
    if let Some(pgid) = pid {
        let neg_pgid = format!("-{pgid}");
        let _ = Command::new("kill")
            .args(["-TERM", "--", &neg_pgid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
        if tokio::time::timeout(grace, child.wait()).await.is_ok() {
            // Ensure any stubborn grandchild in the group is also gone.
            let _ = Command::new("kill")
                .args(["-KILL", "--", &neg_pgid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
            return;
        }
        let _ = Command::new("kill")
            .args(["-KILL", "--", &neg_pgid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    #[cfg(not(unix))]
    let _ = (pid, grace);
    let _ = child.kill().await;
    let _ = child.wait().await;
}

async fn shutdown_auto_sync(
    shutdown: &ShutdownGuard,
    auto_sync_handle: Option<tokio::task::JoinHandle<()>>,
    solo_sync_lock: &Arc<tokio::sync::Mutex<()>>,
) {
    shutdown.trigger();
    if let Some(handle) = auto_sync_handle {
        let _ = tokio::time::timeout(Duration::from_secs(2), handle).await;
    }
    // Wait up to 5s for any in-flight supervised sync process group to finish cleanup
    // (mirroring `jobs.shutdown()` waiting on `exec_lock`).
    let _ = tokio::time::timeout(Duration::from_secs(5), solo_sync_lock.lock()).await;
}

async fn run_serve(
    host: String,
    port: u16,
    data_dir: Option<PathBuf>,
    static_dir: Option<PathBuf>,
) -> Result<()> {
    let repo_root = std::env::current_dir().context("resolve current directory")?;
    let cfg = LabdConfig::from_env(data_dir, repo_root, static_dir);
    tracing::info!(data_dir = %cfg.data_dir.display(), port, "starting lablife-labd");

    let state = LabdState::init(cfg)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let jobs = Arc::clone(&state.jobs);
    let solo_sync_lock = Arc::clone(&state.solo_sync_lock);
    let shutdown = ShutdownGuard::install().context("install shutdown guard")?;
    let auto_sync_handle = state.auto_solo_sync.is_enabled().then(|| {
        tracing::info!(
            host = ?state.cfg.solo_cosmo_host,
            "starting background Cosmo -> Mac solo auto-sync"
        );
        spawn_auto_solo_sync(
            state.cfg.clone(),
            Arc::clone(&solo_sync_lock),
            Arc::clone(&state.auto_solo_sync),
            shutdown.clone(),
            AutoSyncConfig::default(),
        )
    });
    let app = build_router(state);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let listener = TcpListener::bind(addr).await?;
    tracing::info!(%addr, "lablife-labd listening");

    let serve_res = axum::serve(listener, app)
        .with_graceful_shutdown(wait_for_shutdown(shutdown.clone()))
        .await;
    shutdown_auto_sync(&shutdown, auto_sync_handle, &solo_sync_lock).await;
    jobs.shutdown().await;
    serve_res?;
    Ok(())
}

async fn run_dev(api_port: u16, ui_port: u16, data_dir: Option<PathBuf>) -> Result<()> {
    let repo_root = std::env::current_dir().context("resolve current directory")?;
    let cfg = LabdConfig::from_env(data_dir, repo_root.clone(), None);
    let state = LabdState::init(cfg)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let jobs = Arc::clone(&state.jobs);
    let solo_sync_lock = Arc::clone(&state.solo_sync_lock);
    let shutdown = ShutdownGuard::install().context("install shutdown guard")?;
    let auto_sync_handle = state.auto_solo_sync.is_enabled().then(|| {
        tracing::info!(
            host = ?state.cfg.solo_cosmo_host,
            "starting background Cosmo -> Mac solo auto-sync"
        );
        spawn_auto_solo_sync(
            state.cfg.clone(),
            Arc::clone(&solo_sync_lock),
            Arc::clone(&state.auto_solo_sync),
            shutdown.clone(),
            AutoSyncConfig::default(),
        )
    });
    let app = build_router(state);
    let addr: SocketAddr = format!("127.0.0.1:{api_port}").parse()?;
    let listener = TcpListener::bind(addr).await?;
    tracing::info!(%addr, ui_port, "lablife dev orchestrator started");

    let mut vite_cmd = Command::new("pnpm");
    vite_cmd
        .args([
            "--filter",
            "@lablife/lllab",
            "exec",
            "vp",
            "dev",
            "--port",
            &ui_port.to_string(),
            "--strictPort",
        ])
        .current_dir(&repo_root)
        .env("LABLIFE_LABD_URL", format!("http://127.0.0.1:{api_port}"))
        .kill_on_drop(true);
    #[cfg(unix)]
    {
        vite_cmd.process_group(0);
    }
    let mut vite = vite_cmd
        .spawn()
        .context("spawn apps/lllab Vite SPA dev server")?;
    let vite_pid = vite.id();

    let server =
        axum::serve(listener, app).with_graceful_shutdown(wait_for_shutdown(shutdown.clone()));
    let serve_res = tokio::select! {
        res = server => {
            kill_process_group_graceful(&mut vite, vite_pid, Duration::from_millis(500)).await;
            Some(res)
        }
        status = vite.wait() => {
            tracing::info!(?status, "Vite dev server exited");
            kill_process_group_graceful(&mut vite, vite_pid, Duration::from_millis(100)).await;
            None
        }
    };
    shutdown_auto_sync(&shutdown, auto_sync_handle, &solo_sync_lock).await;
    jobs.shutdown().await;
    if let Some(res) = serve_res {
        res?;
    }
    Ok(())
}

async fn wait_for_shutdown(shutdown: ShutdownGuard) {
    while !shutdown.is_triggered() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing("lablife_labd=info,tower_http=warn");
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Serve {
            port,
            host,
            data_dir,
            static_dir,
        } => run_serve(host, port, data_dir, static_dir).await,
        Cmd::Dev {
            api_port,
            ui_port,
            data_dir,
        } => run_dev(api_port, ui_port, data_dir).await,
    }
}
