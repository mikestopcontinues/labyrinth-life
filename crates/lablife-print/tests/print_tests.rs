#![allow(clippy::unwrap_used)]

use lablife_core::{DeckGenerationConfig, DeckSpec, Power, RoleCandidate, Seed, generate_deck};
use lablife_print::{
    EdgeKind, Joint, TgcConfig, build_layout_cards, build_layout_tiles, chip_loop_key,
    does_segment_intersect_logo_cutout, encode_rgba_png, generate_maze, is_point_in_logo_cutout,
    missing_maze_chips, render_game_card_svg, render_maze_card_svg, render_style_guide_svg,
    ship_deck_with_rasterizer,
};
use std::collections::{HashMap, HashSet};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[test]
fn canonical_layout_matches_120_cards_and_384_tiles_per_card() {
    let cards = build_layout_cards();
    assert_eq!(cards.len(), 120);

    let entry_count = cards
        .iter()
        .filter(|c| c.edge_kinds.contains(&Some(EdgeKind::Entry)))
        .count();
    let exit_count = cards
        .iter()
        .filter(|c| c.edge_kinds.contains(&Some(EdgeKind::Exit)))
        .count();
    assert_eq!(entry_count, 6);
    assert_eq!(exit_count, 6);

    let tiles = build_layout_tiles();
    assert_eq!(tiles.len(), 384);

    assert!(is_point_in_logo_cutout([0.0, 0.0], 0.0));
    assert!(!is_point_in_logo_cutout([0.0, 6.0], 0.0));
    assert!(does_segment_intersect_logo_cutout([0.0, -5.0], [0.0, 5.0], 0.0));
}

#[test]
fn deterministic_120_card_maze_has_unique_chip_loops_shared_joints_and_valid_svgs() {
    let seed = Seed::new("phase3-print-golden").unwrap();
    let maze_a = generate_maze(&seed).unwrap();
    let maze_b = generate_maze(&seed).unwrap();
    assert_eq!(maze_a, maze_b, "maze generation must be deterministic");
    assert_eq!(maze_a.cards.len(), 120);
    assert!(maze_a.total_open_paths > 35_000);

    // Verify all 120 cards have unique rotation-normalized 6-chip loops and valid missing-2-chip dots
    let mut keys = HashSet::new();
    let mut spin_counts = [0usize; 6];
    let mut card_by_coord = HashMap::new();
    for card in &maze_a.cards {
        assert!(keys.insert(chip_loop_key(card.chip_loop)), "duplicate chip loop!");
        let unique_in_card: HashSet<u8> = card.chip_loop.iter().copied().collect();
        assert_eq!(unique_in_card.len(), 6);
        let missing = missing_maze_chips(card.chip_loop).unwrap();
        assert!(missing[0] < missing[1]);
        spin_counts[usize::from(card.logo_spin)] += 1;
        card_by_coord.insert(card.coord, card);
    }
    assert_eq!(keys.len(), 120);
    assert_eq!(spin_counts, [20, 20, 20, 20, 20, 20]);

    // Verify shared corners agree seamlessly across every adjacent card pair
    for card in &maze_a.cards {
        for joint in Joint::ALL {
            let my_chip = card.chip_loop[joint.index()];
            for (nb_edge, nb_joint) in joint.shared_neighbors() {
                if let Some(nb) = card_by_coord.get(&card.coord.neighbor(nb_edge)) {
                    assert_eq!(
                        nb.chip_loop[nb_joint.index()],
                        my_chip,
                        "shared corner mismatch between {:?} and {:?}",
                        card.coord,
                        nb.coord
                    );
                }
            }
        }
    }

    // Verify Card_N game SVG, maze SVG, and 16-power style guide SVG
    let powers: Vec<String> = Power::ALL.iter().map(|p| p.id().to_owned()).collect();
    let mut role_pool = Vec::with_capacity(120);
    for i in 0..powers.len() {
        for j in (i + 1)..powers.len() {
            role_pool.push(RoleCandidate {
                id: format!("base-{:03}", role_pool.len() + 1),
                powers: [powers[i].clone(), powers[j].clone()],
                name: format!("the {}\n{}", powers[i], powers[j]),
                canon: true,
            });
        }
    }
    let deck = generate_deck(&DeckSpec {
        seed: seed.as_str().to_owned(),
        powers,
        role_pool,
        config: DeckGenerationConfig::default(),
    })
    .unwrap();
    assert_eq!(deck.cards.len(), 120);
    let game_svg = render_game_card_svg(&deck.cards[0]);
    assert!(game_svg.contains("card_mask"));
    assert!(game_svg.contains("role_hex"));
    assert!(game_svg.contains("game_powers"));
    assert!(game_svg.contains("#929594"));
    assert!(
        !game_svg.contains(r#"dominant-baseline="middle""#),
        "pre-shifted print card text must not set dominant-baseline=\"middle\""
    );

    let maze_svg = render_maze_card_svg(&maze_a.cards[0]).unwrap();
    assert!(maze_svg.contains("maze-paths"));
    assert!(maze_svg.contains("maze-logo"));
    assert!(maze_svg.contains("dot-labyrinth"));
    assert!(maze_svg.contains("dot-life"));

    let guide = render_style_guide_svg();
    assert!(guide.contains("style_lust"));
    assert!(guide.contains("style_curiosity"));
    assert!(
        !guide.contains(r#"dominant-baseline="middle""#),
        "pre-shifted style-guide text must not set dominant-baseline=\"middle\""
    );
}

#[test]
fn pure_rust_png_encoding_emits_valid_png_bytes() {
    let rgba = vec![255u8; 4 * 4 * 4];
    let bytes = encode_rgba_png(4, 4, &rgba).unwrap();
    assert_eq!(&bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
}

#[tokio::test]
async fn tgc_shipper_uploads_cards_and_updates_deck_back_against_local_mock() {
    use std::sync::{Arc, Mutex};

    let build_dir = std::env::temp_dir().join(format!("lablife-tgc-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&build_dir);
    std::fs::create_dir_all(build_dir.join("game")).unwrap();
    std::fs::create_dir_all(build_dir.join("maze")).unwrap();
    std::fs::write(build_dir.join("game/game-001.svg"), "<svg/>").unwrap();
    std::fs::write(build_dir.join("maze/maze-001.svg"), "<svg/>").unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen_requests: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_srv = Arc::clone(&seen_requests);

    let server = tokio::spawn(async move {
        let mut handled = 0usize;
        while handled < 12 {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let mut buf = vec![0u8; 16_384];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("").to_owned();
            seen_srv.lock().unwrap().push(first_line.clone());
            let body = if first_line.starts_with("GET /api/deck/d1/cards")
                || first_line.starts_with("GET /api/folder/f1/files")
                || first_line.starts_with("GET /api/folder/root-f/folders")
            {
                r#"{"result":{"items":[]}}"#
            } else if first_line.starts_with("GET /api/session/") {
                r#"{"result":{"id":"sess-123","user_id":"u-42"}}"#
            } else if first_line.starts_with("GET /api/user/u-42") {
                r#"{"result":{"id":"u-42","root_folder_id":"root-f"}}"#
            } else if first_line.starts_with("POST /api/folder") {
                r#"{"result":{"id":"f1","name":"labyrinth life & cards"}}"#
            } else if first_line.starts_with("POST /api/file") {
                r#"{"result":{"id":"file1","name":"card.png"}}"#
            } else if first_line.starts_with("POST /api/card") {
                r#"{"result":{"id":"card1"}}"#
            } else if first_line.starts_with("PUT /api/deck/d1") {
                r#"{"result":{"id":"d1","name":"Labyrinth Life"}}"#
            } else {
                r#"{"result":{}}"#
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
            handled += 1;
        }
    });

    let cfg = TgcConfig {
        base_url: format!("http://{addr}/api"),
        session_id: "sess-123".to_owned(),
        username: "mike".to_owned(),
        deck_id: "d1".to_owned(),
        folder_name: "labyrinth life & cards".to_owned(),
        build_dir: build_dir.clone(),
        card_count: 1,
    };
    let tiny_png = encode_rgba_png(2, 2, &[0u8; 16]).unwrap();
    let count = ship_deck_with_rasterizer(&cfg, |_| Ok(tiny_png.clone()))
        .await
        .unwrap();
    assert_eq!(count, 1);
    server.abort();

    let reqs = seen_requests.lock().unwrap();
    assert!(
        reqs.iter()
            .any(|l| l.starts_with("GET /api/folder/root-f/folders")),
        "upsert_folder must list existing folders before creating: {reqs:?}"
    );
    let post_folder = reqs
        .iter()
        .find(|l| l.starts_with("POST /api/folder"))
        .expect("POST /api/folder");
    assert!(post_folder.contains("user_id=u-42"));
    assert!(post_folder.contains("parent_id=root-f"));
    assert!(
        post_folder.contains("name=labyrinth+life+%26+cards")
            || post_folder.contains("name=labyrinth%20life%20%26%20cards"),
        "query parameters must be URL-encoded: {post_folder}"
    );

    let _ = std::fs::remove_dir_all(&build_dir);
}

#[tokio::test]
async fn tgc_shipper_preflights_local_svgs_and_rasterizer_before_deleting_remote_cards() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let remote_hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = Arc::clone(&remote_hits);

    let server = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            hits_srv.fetch_add(1, Ordering::SeqCst);
            let _ = stream
                .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n")
                .await;
        }
    });

    // 1. Missing SVG directory must fail preflight with ZERO remote API calls.
    let missing_dir =
        std::env::temp_dir().join(format!("lablife-tgc-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&missing_dir);
    let cfg_missing = TgcConfig {
        base_url: format!("http://{addr}/api"),
        session_id: "secret-sess-abc".to_owned(),
        username: "mike".to_owned(),
        deck_id: "d1".to_owned(),
        folder_name: "labyrinth-life-cards".to_owned(),
        build_dir: missing_dir,
        card_count: 1,
    };
    let err = ship_deck_with_rasterizer(&cfg_missing, |_| Ok(vec![1, 2, 3]))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("preflight failed"));
    assert_eq!(remote_hits.load(Ordering::SeqCst), 0);

    // 2. Existing SVGs but broken rasterizer must also fail BEFORE any remote API calls.
    let ok_dir = std::env::temp_dir().join(format!("lablife-tgc-broken-r-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&ok_dir);
    std::fs::create_dir_all(ok_dir.join("game")).unwrap();
    std::fs::create_dir_all(ok_dir.join("maze")).unwrap();
    std::fs::write(ok_dir.join("game/game-001.svg"), "<svg/>").unwrap();
    std::fs::write(ok_dir.join("maze/maze-001.svg"), "<svg/>").unwrap();
    let cfg_broken = TgcConfig {
        build_dir: ok_dir.clone(),
        ..cfg_missing
    };
    let err2 = ship_deck_with_rasterizer(&cfg_broken, |_| {
        Err(lablife_print::PrintError::Raster("missing rsvg-convert".to_owned()))
    })
    .await
    .unwrap_err();
    assert!(err2.to_string().contains("missing rsvg-convert"));
    assert_eq!(remote_hits.load(Ordering::SeqCst), 0);

    server.abort();
    let _ = std::fs::remove_dir_all(&ok_dir);
}
