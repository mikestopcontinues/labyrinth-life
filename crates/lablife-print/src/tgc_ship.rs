//! Stage-then-swap concurrent deck shipper for The Game Crafter (`TgcClient`).

use crate::error::{PrintError, PrintResult};
use crate::raster::rasterize_svg_file_to_png_async;
use crate::tgc::{TGC_CARD_PNG_HEIGHT, TGC_CARD_PNG_WIDTH, TgcClient, TgcConfig};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const TGC_CONCURRENCY: usize = 6;

fn verify_all_svg_files_exist(
    build_dir: &Path,
    card_count: usize,
) -> PrintResult<Vec<(String, PathBuf, PathBuf)>> {
    let mut svg_pairs = Vec::with_capacity(card_count);
    for idx in 1..=card_count {
        let id = format!("{idx:03}");
        let game_svg = build_dir.join(format!("game/game-{id}.svg"));
        let maze_svg = build_dir.join(format!("maze/maze-{id}.svg"));
        if !game_svg.is_file() {
            return Err(PrintError::Raster(format!(
                "preflight failed: missing local game SVG {}",
                game_svg.display()
            )));
        }
        if !maze_svg.is_file() {
            return Err(PrintError::Raster(format!(
                "preflight failed: missing local maze SVG {}",
                maze_svg.display()
            )));
        }
        svg_pairs.push((id, game_svg, maze_svg));
    }
    Ok(svg_pairs)
}

async fn rasterize_all_cards<F, Fut>(
    svg_pairs: Vec<(String, PathBuf, PathBuf)>,
    rasterize: Arc<F>,
) -> PrintResult<Vec<(usize, String, Vec<u8>, Vec<u8>)>>
where
    F: Fn(PathBuf) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = PrintResult<Vec<u8>>> + Send + 'static,
{
    let sem = Arc::new(Semaphore::new(TGC_CONCURRENCY));
    let mut join_set = JoinSet::new();
    for (idx, (id, game_svg, maze_svg)) in svg_pairs.into_iter().enumerate() {
        let sem = Arc::clone(&sem);
        let rasterize = Arc::clone(&rasterize);
        join_set.spawn(async move {
            let _permit = sem
                .acquire_owned()
                .await
                .map_err(|_| PrintError::Raster("rasterizer semaphore closed".to_owned()))?;
            let (game_png, maze_png) =
                tokio::try_join!(rasterize(game_svg.clone()), rasterize(maze_svg.clone()))?;
            if game_png.is_empty() {
                return Err(PrintError::Raster(format!(
                    "rasterizer returned empty PNG for {}",
                    game_svg.display()
                )));
            }
            if maze_png.is_empty() {
                return Err(PrintError::Raster(format!(
                    "rasterizer returned empty PNG for {}",
                    maze_svg.display()
                )));
            }
            Ok::<_, PrintError>((idx, id, game_png, maze_png))
        });
    }
    let mut cards = Vec::with_capacity(join_set.len());
    while let Some(res) = join_set.join_next().await {
        match res {
            Ok(Ok(card)) => cards.push(card),
            Ok(Err(err)) => {
                join_set.abort_all();
                return Err(err);
            }
            Err(join_err) => {
                join_set.abort_all();
                return Err(PrintError::Raster(format!(
                    "rasterize task failed: {join_err}"
                )));
            }
        }
    }
    cards.sort_by_key(|(idx, _, _, _)| *idx);
    Ok(cards)
}

async fn run_bounded_deletes<F, Fut>(
    ids: Vec<String>,
    concurrency: usize,
    delete_fn: F,
) -> PrintResult<()>
where
    F: Fn(String) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = PrintResult<()>> + Send + 'static,
{
    if ids.is_empty() {
        return Ok(());
    }
    let sem = Arc::new(Semaphore::new(concurrency));
    let delete_fn = Arc::new(delete_fn);
    let mut join_set = JoinSet::new();
    for id in ids {
        let sem = Arc::clone(&sem);
        let delete_fn = Arc::clone(&delete_fn);
        join_set.spawn(async move {
            let _permit = sem
                .acquire_owned()
                .await
                .map_err(|_| PrintError::Http("delete concurrency semaphore closed".to_owned()))?;
            delete_fn(id).await
        });
    }
    while let Some(res) = join_set.join_next().await {
        match res {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                join_set.abort_all();
                return Err(err);
            }
            Err(join_err) => {
                join_set.abort_all();
                return Err(PrintError::Http(format!("delete task failed: {join_err}")));
            }
        }
    }
    Ok(())
}

async fn run_best_effort_deletes<F, Fut>(ids: Vec<String>, concurrency: usize, delete_fn: F)
where
    F: Fn(String) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = PrintResult<()>> + Send + 'static,
{
    if ids.is_empty() {
        return;
    }
    let sem = Arc::new(Semaphore::new(concurrency));
    let delete_fn = Arc::new(delete_fn);
    let mut join_set = JoinSet::new();
    for id in ids {
        let sem = Arc::clone(&sem);
        let delete_fn = Arc::clone(&delete_fn);
        join_set.spawn(async move {
            let Ok(_permit) = sem.acquire_owned().await else {
                return;
            };
            let _ = delete_fn(id).await;
        });
    }
    while join_set.join_next().await.is_some() {}
}

async fn rollback_staged_resources(
    client: &Arc<TgcClient>,
    staged_card_ids: &Mutex<Vec<String>>,
    staged_file_ids: &Mutex<Vec<String>>,
) {
    let card_ids = std::mem::take(
        &mut *staged_card_ids
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    let file_ids = std::mem::take(
        &mut *staged_file_ids
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    let c_cards = Arc::clone(client);
    run_best_effort_deletes(card_ids, TGC_CONCURRENCY, move |card_id| {
        let c = Arc::clone(&c_cards);
        async move { c.delete_card(&card_id).await }
    })
    .await;
    let c_files = Arc::clone(client);
    run_best_effort_deletes(file_ids, TGC_CONCURRENCY, move |file_id| {
        let c = Arc::clone(&c_files);
        async move { c.delete_file(&file_id).await }
    })
    .await;
}

/// Uploads a rendered build directory (`game/game-NNN.svg` + `maze/maze-NNN.svg`) to TGC using
/// an injected `TgcClient` and async rasterizer: preflights & rasterizes every card locally first,
/// stages all new uploads/cards + deck back update, and deletes prior cards/files only after success.
pub async fn ship_deck_with_client<F, Fut>(
    client: Arc<TgcClient>,
    config: &TgcConfig,
    rasterize: F,
) -> PrintResult<usize>
where
    F: Fn(PathBuf) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = PrintResult<Vec<u8>>> + Send + 'static,
{
    if config.card_count == 0 {
        return Ok(0);
    }

    // 1. Preflight & rasterize EVERY local SVG into validated PNG bytes before touching remote state.
    let svg_pairs = verify_all_svg_files_exist(&config.build_dir, config.card_count)?;
    let rasterized = rasterize_all_cards(svg_pairs, Arc::new(rasterize)).await?;

    // 2. Snapshot prior remote cards & files before staging the replacement deck.
    let existing_card_ids: Vec<String> = client
        .get_deck_cards(&config.deck_id)
        .await?
        .into_iter()
        .map(|c| c.id)
        .collect();
    let folder = client.upsert_folder(&config.folder_name).await?;
    let existing_file_ids: Vec<String> = client
        .get_folder_files(&folder.id)
        .await?
        .into_iter()
        .map(|f| f.id)
        .collect();

    // 3. Stage: upload all new PNGs and create all new cards concurrently before any deletes.
    //    Track every newly uploaded file & created card immediately on Ok so any mid-stage or
    //    deck-back failure can roll back newly staged remote resources without touching prior ones.
    let sem = Arc::new(Semaphore::new(TGC_CONCURRENCY));
    let folder_id = Arc::new(folder.id);
    let deck_id = Arc::new(config.deck_id.clone());
    let staged_file_ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let staged_card_ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let mut join_set: JoinSet<PrintResult<(usize, String)>> = JoinSet::new();

    for (idx, id, game_png, maze_png) in rasterized {
        let sem = Arc::clone(&sem);
        let client = Arc::clone(&client);
        let folder_id = Arc::clone(&folder_id);
        let deck_id = Arc::clone(&deck_id);
        let staged_files = Arc::clone(&staged_file_ids);
        let staged_cards = Arc::clone(&staged_card_ids);
        join_set.spawn(async move {
            let _permit = sem
                .acquire_owned()
                .await
                .map_err(|_| PrintError::Http("card pipeline semaphore closed".to_owned()))?;
            let upload_and_track = |name: String, png: Vec<u8>| {
                let c = Arc::clone(&client);
                let fid = Arc::clone(&folder_id);
                let files = Arc::clone(&staged_files);
                async move {
                    let uploaded = c.upload_file(&name, png, &fid).await?;
                    files
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push(uploaded.id.clone());
                    Ok::<_, PrintError>(uploaded)
                }
            };
            let game_name = format!("game-{id}.png");
            let maze_name = format!("maze-{id}.png");
            let (game_file, maze_file) = tokio::try_join!(
                upload_and_track(game_name, game_png),
                upload_and_track(maze_name, maze_png),
            )?;
            let card = client
                .create_card(&id, &game_file.id, &maze_file.id, &deck_id)
                .await?;
            staged_cards
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(card.id);
            Ok((idx, maze_file.id))
        });
    }

    let mut card0_maze_file_id: Option<String> = None;
    let mut stage_err: Option<PrintError> = None;
    while let Some(res) = join_set.join_next().await {
        match res {
            Ok(Ok((idx, maze_id))) => {
                if idx == 0 {
                    card0_maze_file_id = Some(maze_id);
                }
            }
            Ok(Err(err)) => {
                stage_err = Some(err);
                break;
            }
            Err(join_err) => {
                stage_err = Some(PrintError::Http(format!(
                    "card upload task failed: {join_err}"
                )));
                break;
            }
        }
    }

    if let Some(err) = stage_err {
        join_set.abort_all();
        while join_set.join_next().await.is_some() {}
        rollback_staged_resources(&client, &staged_card_ids, &staged_file_ids).await;
        return Err(err);
    }

    if let Some(back_id) = card0_maze_file_id
        && let Err(err) = client.update_deck_back(&config.deck_id, &back_id).await
    {
        rollback_staged_resources(&client, &staged_card_ids, &staged_file_ids).await;
        return Err(err);
    }

    // 4. Swap complete: delete superseded remote cards first, then superseded folder files.
    let c_del_cards = Arc::clone(&client);
    run_bounded_deletes(existing_card_ids, TGC_CONCURRENCY, move |card_id| {
        let c = Arc::clone(&c_del_cards);
        async move { c.delete_card(&card_id).await }
    })
    .await?;
    let c_del_files = Arc::clone(&client);
    run_bounded_deletes(existing_file_ids, TGC_CONCURRENCY, move |file_id| {
        let c = Arc::clone(&c_del_files);
        async move { c.delete_file(&file_id).await }
    })
    .await?;

    Ok(config.card_count)
}

/// Uploads a rendered build directory using the default `TgcClient` and an async rasterizer.
pub async fn ship_deck_with_async_rasterizer<F, Fut>(
    config: &TgcConfig,
    rasterize: F,
) -> PrintResult<usize>
where
    F: Fn(PathBuf) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = PrintResult<Vec<u8>>> + Send + 'static,
{
    let client = Arc::new(TgcClient::new(
        &config.base_url,
        &config.session_id,
        &config.username,
    ));
    ship_deck_with_client(client, config, rasterize).await
}

/// Uploads a rendered build directory using a synchronous rasterizer offloaded onto
/// `tokio::task::spawn_blocking`.
pub async fn ship_deck_with_rasterizer<F>(config: &TgcConfig, rasterize: F) -> PrintResult<usize>
where
    F: Fn(&Path) -> PrintResult<Vec<u8>> + Send + Sync + 'static,
{
    let rasterize = Arc::new(rasterize);
    ship_deck_with_async_rasterizer(config, move |svg_path| {
        let rasterize = Arc::clone(&rasterize);
        async move {
            tokio::task::spawn_blocking(move || rasterize(&svg_path))
                .await
                .map_err(|e| PrintError::Raster(format!("rasterizer task failed: {e}")))?
        }
    })
    .await
}

/// Default deck shipper using [`rasterize_svg_file_to_png_async`] at `1200x1050` TGC print resolution.
pub async fn ship_deck(config: &TgcConfig) -> PrintResult<usize> {
    ship_deck_with_async_rasterizer(config, |svg_path| {
        rasterize_svg_file_to_png_async(svg_path, TGC_CARD_PNG_WIDTH, TGC_CARD_PNG_HEIGHT)
    })
    .await
}
