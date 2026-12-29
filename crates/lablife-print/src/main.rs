#![forbid(unsafe_code)]

use anyhow::{Context, Result, anyhow};
use clap::{Parser, Subcommand};
use lablife_core::{
    DeckGenerationConfig, DeckSpec, GeneratedDeck, Power, RoleCandidate, Seed, generate_deck,
};
use lablife_print::{
    GeneratedMaze, TgcConfig, generate_maze, render_game_card_svg, render_maze_card_svg,
    render_style_guide_svg, ship_deck,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static ATOMIC_WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Parser)]
#[command(
    name = "lablife-print",
    about = "Labyrinth Life print deck, maze, SVG, and TGC pipeline"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Generate a deterministic 120-card balanced game deck + unique 120-card maze back JSON pack.
    Pack {
        #[arg(long, default_value = "canonical-print")]
        seed: String,
        #[arg(long, default_value = ".out/pack.json")]
        out: PathBuf,
    },
    /// Render `style-guide.svg` + 120 `Card_N` game SVGs + 120 maze-back SVGs.
    Draw {
        /// Optional existing pack.json produced by `lablife-print pack` (if omitted, generates from --seed).
        #[arg(long)]
        pack: Option<PathBuf>,
        #[arg(long, default_value = "canonical-print")]
        seed: String,
        #[arg(long, default_value = ".out")]
        out: PathBuf,
    },
    /// Rasterize rendered SVGs to PNG and upload all 120 cards to The Game Crafter API.
    Ship {
        #[arg(long, default_value = ".out")]
        dir: PathBuf,
    },
    /// Render only the 16-power canonical OKLCH & icon proof sheet SVG.
    StyleGuide {
        #[arg(long, default_value = ".out/style-guide.svg")]
        out: PathBuf,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrintPackBundle {
    seed: String,
    deck: GeneratedDeck,
    maze: GeneratedMaze,
}

#[derive(Debug, Deserialize)]
struct RolesFile {
    roles: Vec<RoleCandidate>,
}

fn load_canonical_deck_spec(seed_str: &str, roles_path: &Path) -> Result<DeckSpec> {
    let powers: Vec<String> = Power::ALL.iter().map(|p| p.id().to_owned()).collect();
    let role_pool = if roles_path.exists() {
        let raw = std::fs::read_to_string(roles_path)
            .with_context(|| format!("failed reading {}", roles_path.display()))?;
        let parsed: RolesFile = serde_json::from_str(&raw)?;
        parsed.roles
    } else {
        let mut fallback = Vec::with_capacity(120);
        for i in 0..powers.len() {
            for j in (i + 1)..powers.len() {
                fallback.push(RoleCandidate {
                    id: format!("base-{:03}", fallback.len() + 1),
                    powers: [powers[i].clone(), powers[j].clone()],
                    name: format!("{}\n{}", powers[i], powers[j]),
                    canon: true,
                });
            }
        }
        fallback
    };
    Ok(DeckSpec {
        seed: seed_str.to_owned(),
        powers,
        role_pool,
        config: DeckGenerationConfig::default(),
    })
}

fn build_pack_bundle(seed_str: &str) -> Result<PrintPackBundle> {
    let seed = Seed::new(seed_str).map_err(|e| anyhow!(e))?;
    let deck_spec = load_canonical_deck_spec(seed_str, Path::new("data/roles/base.json"))?;
    let deck = generate_deck(&deck_spec).map_err(|e| anyhow!(e))?;
    let maze = generate_maze(&seed)?;
    Ok(PrintPackBundle {
        seed: seed_str.to_owned(),
        deck,
        maze,
    })
}

fn write_file_atomic(target: &Path, content: &str) -> Result<()> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let seq = ATOMIC_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("output");
    let tmp = target.with_file_name(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));
    if let Err(err) = std::fs::write(&tmp, content) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err.into());
    }
    if let Err(err) = std::fs::rename(&tmp, target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

fn draw_bundle(bundle: &PrintPackBundle, out_dir: &Path) -> Result<()> {
    let game_dir = out_dir.join("game");
    let maze_dir = out_dir.join("maze");
    std::fs::create_dir_all(&game_dir)?;
    std::fs::create_dir_all(&maze_dir)?;

    write_file_atomic(&out_dir.join("style-guide.svg"), &render_style_guide_svg())?;

    for (idx, card) in bundle.deck.cards.iter().enumerate() {
        let id = format!("{:03}", idx + 1);
        let svg = render_game_card_svg(card);
        write_file_atomic(&game_dir.join(format!("game-{id}.svg")), &svg)?;
    }

    for (idx, maze_card) in bundle.maze.cards.iter().enumerate() {
        let id = format!("{:03}", idx + 1);
        let svg = render_maze_card_svg(maze_card)?;
        write_file_atomic(&maze_dir.join(format!("maze-{id}.svg")), &svg)?;
    }

    println!(
        "Rendered style-guide.svg + {} game SVGs + {} maze SVGs to {}",
        bundle.deck.cards.len(),
        bundle.maze.cards.len(),
        out_dir.display()
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Command::Pack { seed, out } => {
            let bundle = build_pack_bundle(&seed)?;
            let json = serde_json::to_string_pretty(&bundle)?;
            write_file_atomic(&out, &format!("{json}\n"))?;
            println!(
                "Packed {} game cards (power_value_delta={:.2}) + {} unique maze cards ({} open paths) -> {}",
                bundle.deck.cards.len(),
                bundle.deck.power_value_delta,
                bundle.maze.cards.len(),
                bundle.maze.total_open_paths,
                out.display()
            );
            Ok(())
        }
        Command::Draw { pack, seed, out } => {
            let bundle = if let Some(pack_path) = pack {
                let raw = std::fs::read_to_string(&pack_path)
                    .with_context(|| format!("failed reading {}", pack_path.display()))?;
                serde_json::from_str(&raw)?
            } else {
                build_pack_bundle(&seed)?
            };
            draw_bundle(&bundle, &out)
        }
        Command::Ship { dir } => {
            let cfg = TgcConfig::from_env(dir)?;
            let uploaded = ship_deck(&cfg).await?;
            println!("Shipped {uploaded} cards to TGC deck {}", cfg.deck_id);
            Ok(())
        }
        Command::StyleGuide { out } => {
            write_file_atomic(&out, &render_style_guide_svg())?;
            println!("Rendered 16-power style guide -> {}", out.display());
            Ok(())
        }
    }
}
