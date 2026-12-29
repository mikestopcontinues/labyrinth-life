#![forbid(unsafe_code)]

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use lablife_labd::{LabdConfig, LabdState, build_router};
use lablife_store::io::init_tracing;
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
    let app = build_router(state);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let listener = TcpListener::bind(addr).await?;
    tracing::info!(%addr, "lablife-labd listening");

    let serve_res = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await;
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

    let server = axum::serve(listener, app).with_graceful_shutdown(shutdown_signal());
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
    jobs.shutdown().await;
    if let Some(res) = serve_res {
        res?;
    }
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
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
