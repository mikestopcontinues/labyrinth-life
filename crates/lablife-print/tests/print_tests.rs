#![allow(clippy::unwrap_used)]

use lablife_core::{DeckGenerationConfig, DeckSpec, Power, RoleCandidate, Seed, generate_deck};
use lablife_print::{
    EdgeKind, Joint, TgcConfig, build_layout_cards, build_layout_tiles, chip_loop_key,
    does_segment_intersect_logo_cutout, encode_rgba_png, generate_maze, is_point_in_logo_cutout,
    missing_maze_chips, render_game_card_svg, render_maze_card_svg, render_style_guide_svg,
    ship_deck_with_rasterizer,
};
use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct TestTempDir(PathBuf);

impl TestTempDir {
    fn new(prefix: &str) -> Self {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let base = std::env::temp_dir();
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        loop {
            let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let name = format!("{prefix}-{pid}-{nanos}-{seq}");
            let path = base.join(name);
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => panic!("failed to create test temp dir {}: {err}", path.display()),
            }
        }
    }
}

impl Deref for TestTempDir {
    type Target = Path;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for TestTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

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
    assert!(does_segment_intersect_logo_cutout(
        [0.0, -5.0],
        [0.0, 5.0],
        0.0
    ));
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
        assert!(
            keys.insert(chip_loop_key(card.chip_loop)),
            "duplicate chip loop!"
        );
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

    let build_dir = TestTempDir::new("lablife-tgc-test");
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
        build_dir: build_dir.to_path_buf(),
        card_count: 1,
    };
    let tiny_png = encode_rgba_png(2, 2, &[0u8; 16]).unwrap();
    let count = ship_deck_with_rasterizer(&cfg, move |_| Ok(tiny_png.clone()))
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
}

#[tokio::test]
async fn tgc_shipper_preflights_local_svgs_and_rasterizer_before_deleting_remote_cards() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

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
    let missing_parent = TestTempDir::new("lablife-tgc-missing");
    let missing_dir = missing_parent.join("nonexistent");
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
    let ok_dir = TestTempDir::new("lablife-tgc-broken-r");
    std::fs::create_dir_all(ok_dir.join("game")).unwrap();
    std::fs::create_dir_all(ok_dir.join("maze")).unwrap();
    std::fs::write(ok_dir.join("game/game-001.svg"), "<svg/>").unwrap();
    std::fs::write(ok_dir.join("maze/maze-001.svg"), "<svg/>").unwrap();
    let cfg_broken = TgcConfig {
        build_dir: ok_dir.to_path_buf(),
        ..cfg_missing
    };
    let err2 = ship_deck_with_rasterizer(&cfg_broken, |_| {
        Err(lablife_print::PrintError::Raster(
            "missing rsvg-convert".to_owned(),
        ))
    })
    .await
    .unwrap_err();
    assert!(err2.to_string().contains("missing rsvg-convert"));
    assert_eq!(remote_hits.load(Ordering::SeqCst), 0);

    server.abort();
}

#[test]
fn global_120_card_maze_graph_is_connected_acyclic_spanning_tree_with_single_entry_and_longest_exit()
 {
    use lablife_print::{Edge, HexCoord};
    use std::collections::VecDeque;

    const SQRT3: f64 = 1.732_050_807_568_877_2;
    const CARD_SUBDIV: i32 = 24;

    let xy_to_hex = |x: f64, y: f64| -> HexCoord {
        let q = (x / 1.5).round() as i32;
        let r = (y / SQRT3 - f64::from(q) * 0.5).round() as i32;
        let h = HexCoord::new(q, r);
        let [rx, ry] = h.to_xy();
        assert!(
            (rx - x).abs() < 1e-6 && (ry - y).abs() < 1e-6,
            "xy roundtrip failed"
        );
        h
    };

    let seed = Seed::new("phase4-global-bfs-maze").unwrap();
    let maze = generate_maze(&seed).unwrap();
    let layout_cards = build_layout_cards();
    let layout_tiles = build_layout_tiles();
    assert_eq!(maze.cards.len(), 120);

    // 1. Build exact global non-cutout vertex set `V` mapped to owning card index
    let mut tile_owner: HashMap<HexCoord, usize> = HashMap::new();
    for (card_idx, card) in maze.cards.iter().enumerate() {
        assert_eq!(card.coord, layout_cards[card_idx].coord);
        let rot_deg = f64::from(card.logo_spin) * 60.0;
        for &local in &layout_tiles {
            if is_point_in_logo_cutout(local.to_xy(), rot_deg) {
                continue;
            }
            let global = HexCoord::new(
                local.q + card.coord.q * CARD_SUBDIV,
                local.r + card.coord.r * CARD_SUBDIV,
            );
            assert!(
                tile_owner.insert(global, card_idx).is_none(),
                "duplicate global tile {global:?}"
            );
        }
    }

    // 2. Reconstruct undirected global adjacency + verify symmetry, cutout clearance, and single entry/exit
    let mut adj: HashMap<HexCoord, Vec<HexCoord>> = HashMap::with_capacity(tile_owner.len());
    let mut internal_edges: HashSet<(HexCoord, HexCoord)> = HashSet::new();
    let mut directed_cross_card: HashSet<(HexCoord, HexCoord)> = HashSet::new();
    let mut open_entries: Vec<(usize, HexCoord)> = Vec::new();
    let mut open_exits: Vec<(usize, HexCoord)> = Vec::new();

    for (card_idx, card) in maze.cards.iter().enumerate() {
        let rot_deg = f64::from(card.logo_spin) * 60.0;
        for seg in &card.segments {
            assert!(
                !does_segment_intersect_logo_cutout([seg.x1, seg.y1], [seg.x2, seg.y2], rot_deg),
                "card {card_idx} corridor intersects rotated logo cutout"
            );
            let l1 = xy_to_hex(seg.x1, seg.y1);
            let l2 = xy_to_hex(seg.x2, seg.y2);
            let dir = Edge::ALL
                .into_iter()
                .find(|&e| l1.neighbor(e) == l2)
                .expect("segment endpoints must be hex neighbors");
            let g1 = HexCoord::new(
                l1.q + card.coord.q * CARD_SUBDIV,
                l1.r + card.coord.r * CARD_SUBDIV,
            );
            let g2 = HexCoord::new(
                l2.q + card.coord.q * CARD_SUBDIV,
                l2.r + card.coord.r * CARD_SUBDIV,
            );
            assert_eq!(tile_owner.get(&g1), Some(&card_idx));

            if let Some(&nb_card) = tile_owner.get(&g2) {
                if nb_card != card_idx {
                    directed_cross_card.insert((g1, g2));
                }
                let canonical = if g1 <= g2 { (g1, g2) } else { (g2, g1) };
                if internal_edges.insert(canonical) {
                    adj.entry(g1).or_default().push(g2);
                    adj.entry(g2).or_default().push(g1);
                }
            } else {
                match layout_cards[card_idx].edge_kinds[dir.index()] {
                    Some(EdgeKind::Entry) => open_entries.push((card_idx, g1)),
                    Some(EdgeKind::Exit) => open_exits.push((card_idx, g1)),
                    None => panic!(
                        "card {card_idx} leaks open corridor across sealed outer edge {dir:?}"
                    ),
                }
            }
        }
    }

    // Every cross-card corridor segment must have an exact symmetric counterpart on its neighbor card
    for &(u, v) in &directed_cross_card {
        assert!(
            directed_cross_card.contains(&(v, u)),
            "asymmetric cross-card corridor segment between {u:?} and {v:?}"
        );
    }

    // Single open entry & single open exit matching reported card indices
    assert_eq!(open_entries.len(), 1, "expected exactly 1 open entry");
    assert_eq!(open_exits.len(), 1, "expected exactly 1 open exit");
    assert_eq!(open_entries[0].0, maze.entry_card_index);
    assert_eq!(open_exits[0].0, maze.exit_card_index);
    assert_ne!(maze.entry_card_index, maze.exit_card_index);

    // 3. Full BFS from the unique entry tile proving connectivity, solvability, and acyclicity
    let entry_tile = open_entries[0].1;
    let exit_tile = open_exits[0].1;
    let mut dist: HashMap<HexCoord, usize> = HashMap::with_capacity(tile_owner.len());
    let mut q = VecDeque::new();
    dist.insert(entry_tile, 0);
    q.push_back(entry_tile);
    while let Some(u) = q.pop_front() {
        let d = dist[&u];
        if let Some(nbs) = adj.get(&u) {
            for &v in nbs {
                if let std::collections::hash_map::Entry::Vacant(e) = dist.entry(v) {
                    e.insert(d + 1);
                    q.push_back(v);
                }
            }
        }
    }

    assert_eq!(
        dist.len(),
        tile_owner.len(),
        "maze must visit 100% of non-cutout tiles across all 120 cards"
    );
    assert_eq!(
        internal_edges.len(),
        tile_owner.len() - 1,
        "connected graph with |E| = |V| - 1 proves strict spanning-tree acyclicity"
    );
    assert_eq!(maze.total_open_paths, internal_edges.len() + 2);

    // Verify exit is solvable and is the longest path among every exit card's minimum-boundary exit
    let exit_dist = dist[&exit_tile];
    assert!(
        exit_dist > 200,
        "expected long solvable path to exit, got {exit_dist}"
    );
    for (card_idx, card) in layout_cards.iter().enumerate() {
        if let Some(exit_dir_idx) = card
            .edge_kinds
            .iter()
            .position(|k| *k == Some(EdgeKind::Exit))
        {
            let exit_dir = Edge::ALL[exit_dir_idx];
            let rot_deg = f64::from(maze.cards[card_idx].logo_spin) * 60.0;
            let min_card_exit_dist = layout_tiles
                .iter()
                .filter(|&&local| {
                    !is_point_in_logo_cutout(local.to_xy(), rot_deg)
                        && !does_segment_intersect_logo_cutout(
                            local.to_xy(),
                            local.neighbor(exit_dir).to_xy(),
                            rot_deg,
                        )
                })
                .filter_map(|&local| {
                    let g = HexCoord::new(
                        local.q + card.coord.q * CARD_SUBDIV,
                        local.r + card.coord.r * CARD_SUBDIV,
                    );
                    let g_nb = g.neighbor(exit_dir);
                    (!tile_owner.contains_key(&g_nb)).then(|| dist[&g])
                })
                .min()
                .unwrap();
            assert!(
                exit_dist >= min_card_exit_dist,
                "chosen exit (dist {exit_dist}) shorter than exit card {card_idx} min dist {min_card_exit_dist}"
            );
        }
    }
}

fn assert_well_formed_svg_xml(svg: &str, label: &str) {
    let trimmed = svg.trim();
    assert!(
        trimmed.starts_with("<svg ") && trimmed.ends_with("</svg>"),
        "{label}: must have single <svg> root"
    );
    assert!(
        trimmed.contains(r#"xmlns="http://www.w3.org/2000/svg""#),
        "{label}: missing SVG namespace"
    );

    let check_entities = |text: &str, ctx: &str| {
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'&' {
                let tail = &text[i..];
                let ok = tail.starts_with("&amp;")
                    || tail.starts_with("&lt;")
                    || tail.starts_with("&gt;")
                    || tail.starts_with("&quot;")
                    || tail.starts_with("&apos;")
                    || (tail.starts_with("&#") && tail[2..].contains(';'));
                assert!(ok, "{label}: unescaped '&' in {ctx}: {tail:.24}");
            }
            i += 1;
        }
    };

    let mut stack: Vec<String> = Vec::new();
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut j = i + 1;
            let mut in_quote: Option<u8> = None;
            while j < bytes.len() {
                let b = bytes[j];
                if let Some(q) = in_quote {
                    if b == q {
                        in_quote = None;
                    } else if b == b'<' {
                        panic!("{label}: unescaped '<' inside attribute value");
                    }
                } else if b == b'"' || b == b'\'' {
                    in_quote = Some(b);
                } else if b == b'>' {
                    break;
                }
                j += 1;
            }
            assert!(
                j < bytes.len() && in_quote.is_none(),
                "{label}: unclosed tag or attribute quote"
            );
            let tag_inner = &trimmed[i + 1..j];
            if let Some(closing) = tag_inner.strip_prefix('/') {
                let name = closing.trim();
                let popped = stack
                    .pop()
                    .unwrap_or_else(|| panic!("{label}: unexpected </{name}>"));
                assert_eq!(
                    popped, name,
                    "{label}: mismatched closing tag </{name}> for <{popped}>"
                );
            } else {
                let self_closing = tag_inner.ends_with('/');
                let body = tag_inner.strip_suffix('/').unwrap_or(tag_inner).trim();
                let name = body
                    .split(|c: char| c.is_ascii_whitespace())
                    .next()
                    .unwrap_or("");
                assert!(!name.is_empty(), "{label}: empty tag name");
                check_entities(body, &format!("tag <{name}>"));
                if !self_closing {
                    stack.push(name.to_owned());
                }
            }
            i = j + 1;
        } else {
            let next_lt = trimmed[i..].find('<').map_or(bytes.len(), |off| i + off);
            let text_node = &trimmed[i..next_lt];
            assert!(
                !text_node.contains('>'),
                "{label}: unescaped '>' in text node: {text_node}"
            );
            check_entities(text_node, "text node");
            i = next_lt;
        }
    }
    assert!(stack.is_empty(), "{label}: unclosed XML tags: {stack:?}");
}

#[test]
fn svg_renderers_produce_well_formed_xml_and_escape_all_xml_entities() {
    let seed = Seed::new("phase4-xml-escape").unwrap();
    let powers: Vec<String> = Power::ALL.iter().map(|p| p.id().to_owned()).collect();
    let mut role_pool = Vec::with_capacity(120);
    for i in 0..powers.len() {
        for j in (i + 1)..powers.len() {
            let name = if role_pool.is_empty() {
                "a & b <c>\n\"quoted\" 'single' > all".to_owned()
            } else {
                format!("the {}\n{}", powers[i], powers[j])
            };
            role_pool.push(RoleCandidate {
                id: format!("base-{:03}", role_pool.len() + 1),
                powers: [powers[i].clone(), powers[j].clone()],
                name,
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

    // Find the card with our 5-character XML-escaping stress role name
    let escaped_card = deck
        .cards
        .iter()
        .find(|c| c.role_print_name.contains('&'))
        .expect("special-character role card");
    let escaped_svg = render_game_card_svg(escaped_card);
    assert!(escaped_svg.contains("a &amp; b &lt;c&gt;"));
    assert!(escaped_svg.contains("&quot;quoted&quot; &apos;single&apos; &gt; all"));
    assert_well_formed_svg_xml(&escaped_svg, "escaped game card");

    // Validate well-formedness across normal game cards, maze cards (all 6 spins), and style guide
    for card in deck.cards.iter().take(16) {
        assert_well_formed_svg_xml(&render_game_card_svg(card), "game card");
    }
    let maze = generate_maze(&seed).unwrap();
    let mut seen_spins = HashSet::new();
    for mc in &maze.cards {
        if seen_spins.insert(mc.logo_spin) {
            let maze_svg = render_maze_card_svg(mc).unwrap();
            assert_well_formed_svg_xml(&maze_svg, &format!("maze card spin {}", mc.logo_spin));
        }
        if seen_spins.len() == 6 {
            break;
        }
    }
    assert_eq!(seen_spins.len(), 6);
    assert_well_formed_svg_xml(&render_style_guide_svg(), "style guide");
}

#[tokio::test]
async fn tgc_shipper_preflight_blocks_partial_build_deletes_and_redacts_api_errors() {
    use std::sync::{Arc, Mutex};

    let build_dir = TestTempDir::new("lablife-tgc-partial");
    std::fs::create_dir_all(build_dir.join("game")).unwrap();
    std::fs::create_dir_all(build_dir.join("maze")).unwrap();

    // Cards 1 and 2 exist, card 3 has game SVG but is MISSING maze-003.svg!
    for idx in 1..=3 {
        std::fs::write(build_dir.join(format!("game/game-{idx:03}.svg")), "<svg/>").unwrap();
    }
    for idx in 1..=2 {
        std::fs::write(build_dir.join(format!("maze/maze-{idx:03}.svg")), "<svg/>").unwrap();
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_srv = Arc::clone(&seen);
    let secret_session = "super-secret-session-token-777";

    let server = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = vec![0u8; 8192];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let first = req.lines().next().unwrap_or("").to_owned();
            seen_srv.lock().unwrap().push(first.clone());
            // Echo back session_id in an HTTP 500 body to verify redaction
            let body = format!(r#"{{"error":"upstream failed for session_id={secret_session}"}}"#);
            let resp = format!(
                "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });

    let cfg = TgcConfig {
        base_url: format!("http://{addr}/api"),
        session_id: secret_session.to_owned(),
        username: "mike".to_owned(),
        deck_id: "d1".to_owned(),
        folder_name: "labyrinth-life-cards".to_owned(),
        build_dir: build_dir.to_path_buf(),
        card_count: 3,
    };

    // Partial build failure must abort BEFORE any remote GET/DELETE call
    let preflight_err = ship_deck_with_rasterizer(&cfg, |_| Ok(vec![1, 2, 3]))
        .await
        .unwrap_err();
    assert!(preflight_err.to_string().contains("maze-003.svg"));
    assert!(
        seen.lock().unwrap().is_empty(),
        "partial build preflight failure must issue zero remote calls: {:?}",
        seen.lock().unwrap()
    );

    // Completing card 3 passes preflight, hits server 500, and MUST redact session_id from error
    std::fs::write(build_dir.join("maze/maze-003.svg"), "<svg/>").unwrap();
    let api_err = ship_deck_with_rasterizer(&cfg, |_| Ok(vec![1, 2, 3]))
        .await
        .unwrap_err();
    let err_str = api_err.to_string();
    assert!(
        err_str.contains("500"),
        "expected TGC 500 error, got: {err_str}"
    );
    assert!(
        !err_str.contains(secret_session),
        "session_id leaked into error: {err_str}"
    );
    assert!(err_str.contains("[REDACTED]"));

    server.abort();
}

async fn read_full_http_request(stream: &mut tokio::net::TcpStream) -> String {
    let mut raw = Vec::with_capacity(4096);
    let mut buf = [0u8; 4096];
    let mut expected_total: Option<usize> = None;

    loop {
        let n = stream.read(&mut buf).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
        if expected_total.is_none()
            && let Some(header_end) = raw.windows(4).position(|w| w == b"\r\n\r\n")
        {
            let body_start = header_end + 4;
            let header_str = String::from_utf8_lossy(&raw[..header_end]);
            let content_len = header_str
                .lines()
                .find_map(|line| {
                    let (k, v) = line.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            expected_total = Some(body_start + content_len);
        }
        if let Some(total) = expected_total
            && raw.len() >= total
        {
            break;
        }
    }
    String::from_utf8_lossy(&raw).into_owned()
}

fn query_param(request_line: &str, key: &str) -> Option<String> {
    let target = request_line.split_whitespace().nth(1)?;
    let (_, query) = target.split_once('?')?;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v.to_owned());
        }
    }
    None
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tgc_shipper_parallelizes_deletes_rasterization_and_uploads_with_exact_integrity() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::sync::Barrier;

    const CARD_COUNT: usize = 12;
    const EXISTING_CARDS: usize = 6;
    const EXISTING_FILES: usize = 12;
    const EXPECTED_UPLOAD_CONCURRENCY: usize = 6;
    const EXPECTED_DELETE_CONCURRENCY: usize = 4;

    #[derive(Default)]
    struct MockState {
        deleted_cards: Vec<String>,
        deleted_files: Vec<String>,
        uploaded_files: HashSet<String>,
        created_cards: HashMap<String, (String, String)>,
        deck_back_id: Option<String>,
        events: Vec<String>,
    }

    let build_dir = TestTempDir::new("lablife-tgc-concurrent");
    std::fs::create_dir_all(build_dir.join("game")).unwrap();
    std::fs::create_dir_all(build_dir.join("maze")).unwrap();
    for idx in 1..=CARD_COUNT {
        std::fs::write(build_dir.join(format!("game/game-{idx:03}.svg")), "<svg/>").unwrap();
        std::fs::write(build_dir.join(format!("maze/maze-{idx:03}.svg")), "<svg/>").unwrap();
    }

    let state = Arc::new(Mutex::new(MockState::default()));
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak_in_flight = Arc::new(AtomicUsize::new(0));
    let upload_in_flight = Arc::new(AtomicUsize::new(0));
    let peak_upload_in_flight = Arc::new(AtomicUsize::new(0));
    let upload_barrier_entered = Arc::new(AtomicUsize::new(0));
    let upload_barrier = Arc::new(Barrier::new(EXPECTED_UPLOAD_CONCURRENCY));
    let delete_in_flight = Arc::new(AtomicUsize::new(0));
    let peak_delete_in_flight = Arc::new(AtomicUsize::new(0));
    let delete_barrier_entered = Arc::new(AtomicUsize::new(0));
    let delete_barrier = Arc::new(Barrier::new(EXPECTED_DELETE_CONCURRENCY));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let state_srv = Arc::clone(&state);
    let in_flight_srv = Arc::clone(&in_flight);
    let peak_srv = Arc::clone(&peak_in_flight);
    let up_in_flight_srv = Arc::clone(&upload_in_flight);
    let up_peak_srv = Arc::clone(&peak_upload_in_flight);
    let up_entered_srv = Arc::clone(&upload_barrier_entered);
    let up_barrier_srv = Arc::clone(&upload_barrier);
    let del_in_flight_srv = Arc::clone(&delete_in_flight);
    let del_peak_srv = Arc::clone(&peak_delete_in_flight);
    let del_entered_srv = Arc::clone(&delete_barrier_entered);
    let del_barrier_srv = Arc::clone(&delete_barrier);

    let server = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let state = Arc::clone(&state_srv);
            let in_flight = Arc::clone(&in_flight_srv);
            let peak = Arc::clone(&peak_srv);
            let up_in_flight = Arc::clone(&up_in_flight_srv);
            let up_peak = Arc::clone(&up_peak_srv);
            let up_entered = Arc::clone(&up_entered_srv);
            let up_barrier = Arc::clone(&up_barrier_srv);
            let del_in_flight = Arc::clone(&del_in_flight_srv);
            let del_peak = Arc::clone(&del_peak_srv);
            let del_entered = Arc::clone(&del_entered_srv);
            let del_barrier = Arc::clone(&del_barrier_srv);
            tokio::spawn(async move {
                let req = read_full_http_request(&mut stream).await;
                let first_line = req.lines().next().unwrap_or("").to_owned();
                let is_upload = first_line.starts_with("POST /api/file");
                let is_del_card = first_line.starts_with("DELETE /api/card/");
                let is_mutating = first_line.starts_with("DELETE /api/")
                    || is_upload
                    || first_line.starts_with("POST /api/card")
                    || first_line.starts_with("PUT /api/deck/");

                if is_mutating {
                    let cur = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(cur, Ordering::SeqCst);
                }
                if is_upload {
                    let cur = up_in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                    up_peak.fetch_max(cur, Ordering::SeqCst);
                    if up_entered.fetch_add(1, Ordering::SeqCst) < EXPECTED_UPLOAD_CONCURRENCY {
                        let _ = tokio::time::timeout(Duration::from_secs(5), up_barrier.wait())
                            .await;
                    }
                }
                if is_del_card {
                    let cur = del_in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                    del_peak.fetch_max(cur, Ordering::SeqCst);
                    if del_entered.fetch_add(1, Ordering::SeqCst) < EXPECTED_DELETE_CONCURRENCY {
                        let _ = tokio::time::timeout(Duration::from_secs(5), del_barrier.wait())
                            .await;
                    }
                }

                let body = if first_line.starts_with("GET /api/deck/d1/cards") {
                    let items: Vec<String> = (1..=EXISTING_CARDS)
                        .map(|i| format!(r#"{{"id":"old-c{i}"}}"#))
                        .collect();
                    format!(r#"{{"result":{{"items":[{}]}}}}"#, items.join(","))
                } else if first_line.starts_with("DELETE /api/card/") {
                    let id = first_line
                        .split_whitespace()
                        .nth(1)
                        .unwrap()
                        .trim_start_matches("/api/card/")
                        .split('?')
                        .next()
                        .unwrap()
                        .to_owned();
                    let mut guard = state.lock().unwrap();
                    guard.deleted_cards.push(id);
                    guard.events.push("del_card".to_owned());
                    r#"{"result":{}}"#.to_owned()
                } else if first_line.starts_with("GET /api/session/") {
                    r#"{"result":{"id":"sess-conc","user_id":"u-42"}}"#.to_owned()
                } else if first_line.starts_with("GET /api/user/u-42") {
                    r#"{"result":{"id":"u-42","root_folder_id":"root-f"}}"#.to_owned()
                } else if first_line.starts_with("GET /api/folder/root-f/folders") {
                    r#"{"result":{"items":[{"id":"f1","name":"labyrinth-life-cards"}]}}"#.to_owned()
                } else if first_line.starts_with("GET /api/folder/f1/files") {
                    let items: Vec<String> = (1..=EXISTING_FILES)
                        .map(|i| format!(r#"{{"id":"old-f{i}","name":"old-{i}.png"}}"#))
                        .collect();
                    format!(r#"{{"result":{{"items":[{}]}}}}"#, items.join(","))
                } else if first_line.starts_with("DELETE /api/file/") {
                    let id = first_line
                        .split_whitespace()
                        .nth(1)
                        .unwrap()
                        .trim_start_matches("/api/file/")
                        .split('?')
                        .next()
                        .unwrap()
                        .to_owned();
                    let mut guard = state.lock().unwrap();
                    guard.deleted_files.push(id);
                    guard.events.push("del_file".to_owned());
                    r#"{"result":{}}"#.to_owned()
                } else if first_line.starts_with("POST /api/file") {
                    let filename = req
                        .split("filename=\"")
                        .nth(1)
                        .and_then(|s| s.split('"').next())
                        .unwrap_or("unknown.png")
                        .to_owned();
                    let stem = filename.trim_end_matches(".png");
                    let file_id = format!("file-{stem}");
                    let mut guard = state.lock().unwrap();
                    guard.uploaded_files.insert(filename.clone());
                    guard.events.push("upload".to_owned());
                    format!(r#"{{"result":{{"id":"{file_id}","name":"{filename}"}}}}"#)
                } else if first_line.starts_with("POST /api/card") {
                    let name = query_param(&first_line, "name").unwrap();
                    let face_id = query_param(&first_line, "face_id").unwrap();
                    let back_id = query_param(&first_line, "back_id").unwrap();
                    let mut guard = state.lock().unwrap();
                    guard.created_cards.insert(name.clone(), (face_id, back_id));
                    guard.events.push("create_card".to_owned());
                    format!(r#"{{"result":{{"id":"card-{name}"}}}}"#)
                } else if first_line.starts_with("PUT /api/deck/d1") {
                    let back_id = query_param(&first_line, "back_id").unwrap();
                    let mut guard = state.lock().unwrap();
                    guard.deck_back_id = Some(back_id);
                    guard.events.push("update_back".to_owned());
                    r#"{"result":{"id":"d1","name":"Labyrinth Life"}}"#.to_owned()
                } else {
                    r#"{"result":{}}"#.to_owned()
                };

                if is_upload {
                    up_in_flight.fetch_sub(1, Ordering::SeqCst);
                }
                if is_del_card {
                    del_in_flight.fetch_sub(1, Ordering::SeqCst);
                }
                if is_mutating {
                    in_flight.fetch_sub(1, Ordering::SeqCst);
                }

                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    let cfg = TgcConfig {
        base_url: format!("http://{addr}/api"),
        session_id: "sess-conc".to_owned(),
        username: "mike".to_owned(),
        deck_id: "d1".to_owned(),
        folder_name: "labyrinth-life-cards".to_owned(),
        build_dir: build_dir.to_path_buf(),
        card_count: CARD_COUNT,
    };

    let tiny_png = encode_rgba_png(2, 2, &[0u8; 16]).unwrap();
    let count = ship_deck_with_rasterizer(&cfg, move |_svg_path| Ok(tiny_png.clone()))
        .await
        .unwrap();
    server.abort();

    assert_eq!(count, CARD_COUNT);
    assert!(
        peak_upload_in_flight.load(Ordering::SeqCst) >= EXPECTED_UPLOAD_CONCURRENCY,
        "expected >= {EXPECTED_UPLOAD_CONCURRENCY} concurrent remote uploads, peak was {}",
        peak_upload_in_flight.load(Ordering::SeqCst)
    );
    assert!(
        peak_delete_in_flight.load(Ordering::SeqCst) >= EXPECTED_DELETE_CONCURRENCY,
        "expected >= {EXPECTED_DELETE_CONCURRENCY} concurrent remote card deletes, peak was {}",
        peak_delete_in_flight.load(Ordering::SeqCst)
    );
    assert!(
        peak_in_flight.load(Ordering::SeqCst) >= EXPECTED_UPLOAD_CONCURRENCY,
        "expected >= {EXPECTED_UPLOAD_CONCURRENCY} concurrent remote API calls, peak in-flight was {}",
        peak_in_flight.load(Ordering::SeqCst)
    );

    // Verify exact delete ordering, card integrity, and deck back ID.
    let guard = state.lock().unwrap();
    assert_eq!(guard.deleted_cards.len(), EXISTING_CARDS);
    assert_eq!(guard.deleted_files.len(), EXISTING_FILES);
    assert_eq!(guard.uploaded_files.len(), CARD_COUNT * 2);
    assert_eq!(guard.created_cards.len(), CARD_COUNT);
    for idx in 1..=CARD_COUNT {
        let id = format!("{idx:03}");
        let (face_id, back_id) = guard
            .created_cards
            .get(&id)
            .unwrap_or_else(|| panic!("missing created card {id}"));
        assert_eq!(face_id, &format!("file-game-{id}"));
        assert_eq!(back_id, &format!("file-maze-{id}"));
    }
    assert_eq!(guard.deck_back_id.as_deref(), Some("file-maze-001"));

    // Verify strict stage-then-swap phase boundaries:
    //   all uploads & card creates < deck back update < all old card deletes < all old file deletes.
    let last_upload = guard.events.iter().rposition(|e| e == "upload").unwrap();
    let last_create = guard
        .events
        .iter()
        .rposition(|e| e == "create_card")
        .unwrap();
    let back_idx = guard
        .events
        .iter()
        .position(|e| e == "update_back")
        .unwrap();
    let first_card_del = guard.events.iter().position(|e| e == "del_card").unwrap();
    let last_card_del = guard.events.iter().rposition(|e| e == "del_card").unwrap();
    let first_file_del = guard.events.iter().position(|e| e == "del_file").unwrap();
    assert!(
        last_upload < back_idx,
        "uploads must finish before update_back"
    );
    assert!(
        last_create < back_idx,
        "card creates must finish before update_back"
    );
    assert!(
        back_idx < first_card_del,
        "old cards must only be deleted after update_back succeeds"
    );
    assert!(
        last_card_del < first_file_del,
        "old cards must be deleted before old folder files"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tgc_shipper_preserves_prior_deck_on_mid_ship_or_late_card_raster_failure() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    let build_dir = TestTempDir::new("lablife-tgc-failfast");
    std::fs::create_dir_all(build_dir.join("game")).unwrap();
    std::fs::create_dir_all(build_dir.join("maze")).unwrap();
    for idx in 1..=8 {
        std::fs::write(build_dir.join(format!("game/game-{idx:03}.svg")), "<svg/>").unwrap();
        std::fs::write(build_dir.join(format!("maze/maze-{idx:03}.svg")), "<svg/>").unwrap();
    }

    let back_updated = Arc::new(AtomicBool::new(false));
    let remote_hits = Arc::new(AtomicUsize::new(0));
    let deleted_ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let back_srv = Arc::clone(&back_updated);
    let hits_srv = Arc::clone(&remote_hits);
    let del_srv = Arc::clone(&deleted_ids);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let back_srv = Arc::clone(&back_srv);
            let hits_srv = Arc::clone(&hits_srv);
            let del_srv = Arc::clone(&del_srv);
            tokio::spawn(async move {
                hits_srv.fetch_add(1, Ordering::SeqCst);
                let req = read_full_http_request(&mut stream).await;
                let first_line = req.lines().next().unwrap_or("").to_owned();
                let (status, body) = if first_line.starts_with("GET /api/deck/d1/cards") {
                    (
                        "200 OK",
                        r#"{"result":{"items":[{"id":"old-c1"},{"id":"old-c2"}]}}"#.to_owned(),
                    )
                } else if first_line.starts_with("GET /api/folder/f1/files") {
                    (
                        "200 OK",
                        r#"{"result":{"items":[{"id":"old-f1","name":"old-1.png"},{"id":"old-f2","name":"old-2.png"}]}}"#.to_owned(),
                    )
                } else if first_line.starts_with("DELETE /api/") {
                    del_srv.lock().unwrap().push(first_line.clone());
                    ("200 OK", r#"{"result":{}}"#.to_owned())
                } else if first_line.starts_with("GET /api/session/") {
                    (
                        "200 OK",
                        r#"{"result":{"id":"s","user_id":"u1"}}"#.to_owned(),
                    )
                } else if first_line.starts_with("GET /api/user/u1") {
                    (
                        "200 OK",
                        r#"{"result":{"id":"u1","root_folder_id":"rf"}}"#.to_owned(),
                    )
                } else if first_line.starts_with("GET /api/folder/rf/folders") {
                    (
                        "200 OK",
                        r#"{"result":{"items":[{"id":"f1","name":"labyrinth-life-cards"}]}}"#
                            .to_owned(),
                    )
                } else if first_line.starts_with("POST /api/file") {
                    if req.contains("game-003.png") {
                        (
                            "503 Service Unavailable",
                            r#"{"error":"boom-card-3"}"#.to_owned(),
                        )
                    } else {
                        (
                            "200 OK",
                            r#"{"result":{"id":"f-ok","name":"ok.png"}}"#.to_owned(),
                        )
                    }
                } else if first_line.starts_with("POST /api/card") {
                    ("200 OK", r#"{"result":{"id":"c-ok"}}"#.to_owned())
                } else if first_line.starts_with("PUT /api/deck/d1") {
                    back_srv.store(true, Ordering::SeqCst);
                    (
                        "200 OK",
                        r#"{"result":{"id":"d1","name":"Labyrinth Life"}}"#.to_owned(),
                    )
                } else {
                    ("200 OK", r#"{"result":{}}"#.to_owned())
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    let cfg = TgcConfig {
        base_url: format!("http://{addr}/api"),
        session_id: "s".to_owned(),
        username: "mike".to_owned(),
        deck_id: "d1".to_owned(),
        folder_name: "labyrinth-life-cards".to_owned(),
        build_dir: build_dir.to_path_buf(),
        card_count: 8,
    };

    // 1. Raster failure on card 4 (after cards 1..3 rasterize OK) must make ZERO remote calls.
    let raster_err = ship_deck_with_rasterizer(&cfg, |p| {
        if p.to_string_lossy().contains("maze-004.svg") {
            return Err(lablife_print::PrintError::Raster(
                "corrupt card 4".to_owned(),
            ));
        }
        Ok(vec![1, 2, 3, 4])
    })
    .await
    .unwrap_err();
    assert!(raster_err.to_string().contains("corrupt card 4"));
    assert_eq!(
        remote_hits.load(Ordering::SeqCst),
        0,
        "late-card raster failure must abort before touching remote TGC state"
    );

    // 2. Mid-ship upload failure (503 on card 3) must NOT update deck back AND must NOT delete
    //    any existing prior remote cards or files (only newly staged resources are rolled back!).
    let err = ship_deck_with_rasterizer(&cfg, |_| Ok(vec![1, 2, 3, 4]))
        .await
        .unwrap_err();
    server.abort();
    assert!(err.to_string().contains("503"), "unexpected err: {err}");
    assert!(
        !back_updated.load(Ordering::SeqCst),
        "deck back must not be updated when a card upload fails"
    );
    let deleted = deleted_ids.lock().unwrap();
    for prior in ["old-c1", "old-c2", "old-f1", "old-f2"] {
        assert!(
            !deleted.iter().any(|req_line| req_line.contains(prior)),
            "prior remote resource `{prior}` must NEVER be deleted on mid-ship failure: {deleted:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tgc_shipper_retries_idempotent_5xx_and_post_429_while_failing_fast_on_post_502() {
    use lablife_print::{TgcClient, ship_deck_with_client};
    use std::sync::{Arc, Mutex};

    const CARD_COUNT: usize = 6;

    #[derive(Default)]
    struct RetryMockState {
        hits: HashMap<String, usize>,
        uploaded_files: HashSet<String>,
        created_cards: HashMap<String, (String, String)>,
        deleted_cards: Vec<String>,
        deck_back_id: Option<String>,
    }

    let build_dir = TestTempDir::new("lablife-tgc-retry");
    std::fs::create_dir_all(build_dir.join("game")).unwrap();
    std::fs::create_dir_all(build_dir.join("maze")).unwrap();
    for idx in 1..=CARD_COUNT {
        std::fs::write(build_dir.join(format!("game/game-{idx:03}.svg")), "<svg/>").unwrap();
        std::fs::write(build_dir.join(format!("maze/maze-{idx:03}.svg")), "<svg/>").unwrap();
    }

    let state = Arc::new(Mutex::new(RetryMockState::default()));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let state_srv = Arc::clone(&state);

    let server = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let state = Arc::clone(&state_srv);
            tokio::spawn(async move {
                let req = read_full_http_request(&mut stream).await;
                let first_line = req.lines().next().unwrap_or("").to_owned();

                let (status, extra_header, body) = if first_line
                    .starts_with("GET /api/deck/d1/cards")
                {
                    let hit = {
                        let mut g = state.lock().unwrap();
                        let c = g.hits.entry("get_cards".to_owned()).or_insert(0);
                        *c += 1;
                        *c
                    };
                    if hit == 1 {
                        (
                            "503 Service Unavailable",
                            "",
                            r#"{"error":"transient-list"}"#.to_owned(),
                        )
                    } else {
                        (
                            "200 OK",
                            "",
                            r#"{"result":{"items":[{"id":"old-retry-card"}]}}"#.to_owned(),
                        )
                    }
                } else if first_line.starts_with("GET /api/session/") {
                    (
                        "200 OK",
                        "",
                        r#"{"result":{"id":"sess-retry","user_id":"u-1"}}"#.to_owned(),
                    )
                } else if first_line.starts_with("GET /api/user/u-1") {
                    (
                        "200 OK",
                        "",
                        r#"{"result":{"id":"u-1","root_folder_id":"root-f"}}"#.to_owned(),
                    )
                } else if first_line.starts_with("GET /api/folder/root-f/folders") {
                    (
                        "200 OK",
                        "",
                        r#"{"result":{"items":[{"id":"f1","name":"labyrinth-life-cards"}]}}"#
                            .to_owned(),
                    )
                } else if first_line.starts_with("GET /api/folder/f1/files") {
                    ("200 OK", "", r#"{"result":{"items":[]}}"#.to_owned())
                } else if first_line.starts_with("POST /api/file") {
                    let filename = req
                        .split("filename=\"")
                        .nth(1)
                        .and_then(|s| s.split('"').next())
                        .unwrap_or("unknown.png")
                        .to_owned();
                    let has_png_magic = req.contains("PNG");
                    let hit = {
                        let mut g = state.lock().unwrap();
                        let c = g.hits.entry(format!("upload:{filename}")).or_insert(0);
                        *c += 1;
                        *c
                    };
                    if filename == "game-002.png" && hit <= 2 {
                        (
                            "429 Too Many Requests",
                            "Retry-After: 0\r\n",
                            r#"{"error":"rate-limited"}"#.to_owned(),
                        )
                    } else if filename == "fail-502.png" {
                        (
                            "502 Bad Gateway",
                            "",
                            r#"{"error":"bad-gateway-after-write"}"#.to_owned(),
                        )
                    } else {
                        assert!(
                            has_png_magic,
                            "retried multipart upload for {filename} lost PNG body"
                        );
                        let stem = filename.trim_end_matches(".png");
                        state
                            .lock()
                            .unwrap()
                            .uploaded_files
                            .insert(filename.clone());
                        (
                            "200 OK",
                            "",
                            format!(r#"{{"result":{{"id":"file-{stem}","name":"{filename}"}}}}"#),
                        )
                    }
                } else if first_line.starts_with("POST /api/card") {
                    let name = query_param(&first_line, "name").unwrap();
                    let face_id = query_param(&first_line, "face_id").unwrap();
                    let back_id = query_param(&first_line, "back_id").unwrap();
                    let hit = {
                        let mut g = state.lock().unwrap();
                        let c = g.hits.entry(format!("create:{name}")).or_insert(0);
                        *c += 1;
                        *c
                    };
                    if name == "003" && hit <= 2 {
                        (
                            "429 Too Many Requests",
                            "Retry-After: 0\r\n",
                            r#"{"error":"card-rate-limit"}"#.to_owned(),
                        )
                    } else if name == "fail-502-card" {
                        (
                            "502 Bad Gateway",
                            "",
                            r#"{"error":"card-gateway-error"}"#.to_owned(),
                        )
                    } else {
                        state
                            .lock()
                            .unwrap()
                            .created_cards
                            .insert(name.clone(), (face_id, back_id));
                        (
                            "200 OK",
                            "",
                            format!(r#"{{"result":{{"id":"card-{name}"}}}}"#),
                        )
                    }
                } else if first_line.starts_with("PUT /api/deck/d1") {
                    let hit = {
                        let mut g = state.lock().unwrap();
                        let c = g.hits.entry("put_deck".to_owned()).or_insert(0);
                        *c += 1;
                        *c
                    };
                    if hit == 1 {
                        (
                            "503 Service Unavailable",
                            "",
                            r#"{"error":"deck-busy"}"#.to_owned(),
                        )
                    } else {
                        let back_id = query_param(&first_line, "back_id").unwrap();
                        state.lock().unwrap().deck_back_id = Some(back_id);
                        (
                            "200 OK",
                            "",
                            r#"{"result":{"id":"d1","name":"Labyrinth Life"}}"#.to_owned(),
                        )
                    }
                } else if first_line.starts_with("DELETE /api/card/old-retry-card") {
                    let hit = {
                        let mut g = state.lock().unwrap();
                        let c = g.hits.entry("delete_502".to_owned()).or_insert(0);
                        *c += 1;
                        *c
                    };
                    if hit == 1 {
                        ("502 Bad Gateway", "", r#"{"error":"del-retry"}"#.to_owned())
                    } else {
                        state
                            .lock()
                            .unwrap()
                            .deleted_cards
                            .push("old-retry-card".to_owned());
                        ("200 OK", "", r#"{"result":{}}"#.to_owned())
                    }
                } else if first_line.starts_with("DELETE /api/card/bad-400") {
                    let mut g = state.lock().unwrap();
                    *g.hits.entry("delete_400".to_owned()).or_insert(0) += 1;
                    (
                        "400 Bad Request",
                        "",
                        r#"{"error":"bad-request"}"#.to_owned(),
                    )
                } else {
                    ("200 OK", "", r#"{"result":{}}"#.to_owned())
                };

                let resp = format!(
                    "HTTP/1.1 {status}\r\n{extra_header}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    let cfg = TgcConfig {
        base_url: format!("http://{addr}/api"),
        session_id: "sess-retry".to_owned(),
        username: "mike".to_owned(),
        deck_id: "d1".to_owned(),
        folder_name: "labyrinth-life-cards".to_owned(),
        build_dir: build_dir.to_path_buf(),
        card_count: CARD_COUNT,
    };
    let client = Arc::new(
        TgcClient::new(&cfg.base_url, &cfg.session_id, &cfg.username).with_retry_base_delay_ms(5),
    );
    let tiny_png = encode_rgba_png(2, 2, &[0u8; 16]).unwrap();

    let png_for_ship = tiny_png.clone();
    let shipped = ship_deck_with_client(Arc::clone(&client), &cfg, move |_svg_path| {
        let png = png_for_ship.clone();
        async move { Ok(png) }
    })
    .await
    .unwrap();
    assert_eq!(shipped, CARD_COUNT);

    // Non-idempotent POST must FAIL FAST on 502 (exactly 1 attempt, zero duplicates!).
    let err_upload_502 = client
        .upload_file("fail-502.png", tiny_png, "f1")
        .await
        .unwrap_err();
    assert!(
        err_upload_502.to_string().contains("502"),
        "got {err_upload_502}"
    );
    let err_card_502 = client
        .create_card("fail-502-card", "f1", "f2", "d1")
        .await
        .unwrap_err();
    assert!(
        err_card_502.to_string().contains("502"),
        "got {err_card_502}"
    );

    // Non-retryable 400 must NOT retry.
    let err_400 = client.delete_card("bad-400").await.unwrap_err();
    assert!(err_400.to_string().contains("400"), "got {err_400}");

    server.abort();

    let guard = state.lock().unwrap();
    assert_eq!(guard.uploaded_files.len(), CARD_COUNT * 2);
    assert_eq!(guard.created_cards.len(), CARD_COUNT);
    assert_eq!(guard.deleted_cards, vec!["old-retry-card".to_owned()]);
    assert_eq!(guard.deck_back_id.as_deref(), Some("file-maze-001"));
    assert_eq!(guard.hits.get("get_cards"), Some(&2));
    assert_eq!(guard.hits.get("upload:game-002.png"), Some(&3));
    assert_eq!(guard.hits.get("create:003"), Some(&3));
    assert_eq!(guard.hits.get("put_deck"), Some(&2));
    assert_eq!(guard.hits.get("delete_502"), Some(&2));
    assert_eq!(
        guard.hits.get("upload:fail-502.png"),
        Some(&1),
        "non-idempotent POST upload must fail fast on 502 without creating duplicates"
    );
    assert_eq!(
        guard.hits.get("create:fail-502-card"),
        Some(&1),
        "non-idempotent POST create_card must fail fast on 502 without creating duplicates"
    );
    assert_eq!(guard.hits.get("delete_400"), Some(&1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tgc_shipper_rolls_back_staged_cards_and_files_on_mid_stage_and_update_deck_back_failure() {
    use lablife_print::{TgcClient, ship_deck_with_client};
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::sync::Notify;

    const CARD_COUNT: usize = 5;
    const SIBLING_CARDS: usize = CARD_COUNT - 1;

    #[derive(Default)]
    struct RollbackMockState {
        created_file_ids: HashSet<String>,
        created_card_ids: HashSet<String>,
        delete_log: Vec<String>,
        fail_mode: String,
    }

    let build_dir = TestTempDir::new("lablife-tgc-rollback");
    std::fs::create_dir_all(build_dir.join("game")).unwrap();
    std::fs::create_dir_all(build_dir.join("maze")).unwrap();
    for idx in 1..=CARD_COUNT {
        std::fs::write(build_dir.join(format!("game/game-{idx:03}.svg")), "<svg/>").unwrap();
        std::fs::write(build_dir.join(format!("maze/maze-{idx:03}.svg")), "<svg/>").unwrap();
    }

    let state = Arc::new(Mutex::new(RollbackMockState {
        fail_mode: "mid_stage".to_owned(),
        ..Default::default()
    }));
    let game_003_committed = Arc::new(AtomicBool::new(false));
    let sibling_cards_committed = Arc::new(AtomicUsize::new(0));
    let mid_stage_notify = Arc::new(Notify::new());

    let srv_state = Arc::clone(&state);
    let srv_game_003 = Arc::clone(&game_003_committed);
    let srv_siblings = Arc::clone(&sibling_cards_committed);
    let srv_notify = Arc::clone(&mid_stage_notify);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let state = Arc::clone(&srv_state);
            let game_003 = Arc::clone(&srv_game_003);
            let siblings = Arc::clone(&srv_siblings);
            let notify = Arc::clone(&srv_notify);
            tokio::spawn(async move {
                let req = read_full_http_request(&mut stream).await;
                let first_line = req.lines().next().unwrap_or("").to_owned();
                let mode = state.lock().unwrap().fail_mode.clone();

                let mut signal_game_003 = false;
                let mut signal_sibling_card = false;

                let (status, body) = if first_line.starts_with("GET /api/deck/d1/cards") {
                    (
                        "200 OK",
                        r#"{"result":{"items":[{"id":"prior-card-1"},{"id":"prior-card-2"}]}}"#
                            .to_owned(),
                    )
                } else if first_line.starts_with("GET /api/session/") {
                    (
                        "200 OK",
                        r#"{"result":{"id":"sess-rb","user_id":"u1"}}"#.to_owned(),
                    )
                } else if first_line.starts_with("GET /api/user/u1") {
                    (
                        "200 OK",
                        r#"{"result":{"id":"u1","root_folder_id":"rf"}}"#.to_owned(),
                    )
                } else if first_line.starts_with("GET /api/folder/rf/folders") {
                    (
                        "200 OK",
                        r#"{"result":{"items":[{"id":"f1","name":"labyrinth-life-cards"}]}}"#
                            .to_owned(),
                    )
                } else if first_line.starts_with("GET /api/folder/f1/files") {
                    (
                        "200 OK",
                        r#"{"result":{"items":[{"id":"prior-file-1","name":"p1.png"},{"id":"prior-file-2","name":"p2.png"}]}}"#.to_owned(),
                    )
                } else if first_line.starts_with("POST /api/file") {
                    let filename = req
                        .split("filename=\"")
                        .nth(1)
                        .and_then(|s| s.split('"').next())
                        .unwrap_or("unknown.png")
                        .to_owned();
                    if mode == "mid_stage" && filename == "maze-003.png" {
                        // Deterministically wait until `game-003.png` AND all sibling cards have
                        // committed and delivered their responses so mid-stage rollback ALWAYS
                        // exercises both complete cards and orphaned half-uploaded `game-003.png`.
                        let wait_fut = async {
                            loop {
                                let notified = notify.notified();
                                if game_003.load(Ordering::SeqCst)
                                    && siblings.load(Ordering::SeqCst) >= SIBLING_CARDS
                                {
                                    break;
                                }
                                notified.await;
                            }
                        };
                        tokio::time::timeout(Duration::from_secs(10), wait_fut)
                            .await
                            .expect("mid-stage barrier timed out waiting for game-003 and sibling cards");
                        tokio::task::yield_now().await;
                        (
                            "503 Service Unavailable",
                            r#"{"error":"mid-stage-maze-003-failed"}"#.to_owned(),
                        )
                    } else {
                        let id = format!("staged-file-{}", filename.trim_end_matches(".png"));
                        state.lock().unwrap().created_file_ids.insert(id.clone());
                        if mode == "mid_stage" && filename == "game-003.png" {
                            signal_game_003 = true;
                        }
                        (
                            "200 OK",
                            format!(r#"{{"result":{{"id":"{id}","name":"{filename}"}}}}"#),
                        )
                    }
                } else if first_line.starts_with("POST /api/card") {
                    let name = query_param(&first_line, "name").unwrap();
                    let id = format!("staged-card-{name}");
                    state.lock().unwrap().created_card_ids.insert(id.clone());
                    if mode == "mid_stage" && name != "003" {
                        signal_sibling_card = true;
                    }
                    ("200 OK", format!(r#"{{"result":{{"id":"{id}"}}}}"#))
                } else if first_line.starts_with("PUT /api/deck/d1") {
                    (
                        "400 Bad Request",
                        r#"{"error":"update-deck-back-rejected"}"#.to_owned(),
                    )
                } else if first_line.starts_with("DELETE /api/card/") {
                    let path = first_line.split_whitespace().nth(1).unwrap_or("");
                    let card_id = path
                        .trim_start_matches("/api/card/")
                        .split('?')
                        .next()
                        .unwrap_or("")
                        .to_owned();
                    state
                        .lock()
                        .unwrap()
                        .delete_log
                        .push(format!("card:{card_id}"));
                    // Simulate a transient rollback delete error on one card to prove best-effort
                    // rollback still deletes all other staged cards and files!
                    if card_id == "staged-card-002" {
                        (
                            "400 Bad Request",
                            r#"{"error":"rb-del-ignored"}"#.to_owned(),
                        )
                    } else {
                        ("200 OK", r#"{"result":{}}"#.to_owned())
                    }
                } else if first_line.starts_with("DELETE /api/file/") {
                    let path = first_line.split_whitespace().nth(1).unwrap_or("");
                    let file_id = path
                        .trim_start_matches("/api/file/")
                        .split('?')
                        .next()
                        .unwrap_or("")
                        .to_owned();
                    state
                        .lock()
                        .unwrap()
                        .delete_log
                        .push(format!("file:{file_id}"));
                    ("200 OK", r#"{"result":{}}"#.to_owned())
                } else {
                    ("200 OK", r#"{"result":{}}"#.to_owned())
                };

                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.flush().await;
                if signal_game_003 || signal_sibling_card {
                    let _ = stream.shutdown().await;
                    let mut eof = [0u8; 1];
                    let _ = tokio::time::timeout(
                        Duration::from_millis(500),
                        stream.read(&mut eof),
                    )
                    .await;
                    if signal_game_003 {
                        game_003.store(true, Ordering::SeqCst);
                    }
                    if signal_sibling_card {
                        siblings.fetch_add(1, Ordering::SeqCst);
                    }
                    notify.notify_waiters();
                }
            });
        }
    });

    let cfg = TgcConfig {
        base_url: format!("http://{addr}/api"),
        session_id: "sess-rb".to_owned(),
        username: "mike".to_owned(),
        deck_id: "d1".to_owned(),
        folder_name: "labyrinth-life-cards".to_owned(),
        build_dir: build_dir.to_path_buf(),
        card_count: CARD_COUNT,
    };
    let client = Arc::new(
        TgcClient::new(&cfg.base_url, &cfg.session_id, &cfg.username).with_retry_base_delay_ms(2),
    );

    // Case A: Mid-stage failure rolls back every newly created card & uploaded file (including
    // half-uploaded game-003.png), deletes cards before files, and never touches prior resources.
    let err_mid = ship_deck_with_client(Arc::clone(&client), &cfg, |_| async {
        Ok(vec![1, 2, 3, 4])
    })
    .await
    .unwrap_err();
    assert!(
        err_mid.to_string().contains("mid-stage-maze-003-failed"),
        "expected original mid-stage error, got: {err_mid}"
    );
    {
        let g = state.lock().unwrap();
        assert!(
            g.created_file_ids.contains("staged-file-game-003"),
            "deterministic barrier must guarantee game-003.png committed before maze-003.png failed"
        );
        assert_eq!(
            g.created_card_ids.len(),
            SIBLING_CARDS,
            "deterministic barrier must guarantee all sibling cards committed before mid-stage abort"
        );
        let deleted_set: HashSet<&str> = g.delete_log.iter().map(String::as_str).collect();
        assert!(
            deleted_set.contains("file:staged-file-game-003"),
            "orphaned half-uploaded game-003.png must be rolled back: {:?}",
            g.delete_log
        );
        for cid in &g.created_card_ids {
            assert!(
                deleted_set.contains(format!("card:{cid}").as_str()),
                "newly staged card `{cid}` was leaked on mid-stage rollback: {:?}",
                g.delete_log
            );
        }
        for fid in &g.created_file_ids {
            assert!(
                deleted_set.contains(format!("file:{fid}").as_str()),
                "newly staged file `{fid}` was leaked on mid-stage rollback: {:?}",
                g.delete_log
            );
        }
        let last_card_pos = g.delete_log.iter().rposition(|e| e.starts_with("card:"));
        let first_file_pos = g.delete_log.iter().position(|e| e.starts_with("file:"));
        if let (Some(lc), Some(ff)) = (last_card_pos, first_file_pos) {
            assert!(
                lc < ff,
                "staged cards must be deleted before staged files: {:?}",
                g.delete_log
            );
        }
        for prior in [
            "card:prior-card-1",
            "card:prior-card-2",
            "file:prior-file-1",
            "file:prior-file-2",
        ] {
            assert!(
                !deleted_set.contains(prior),
                "prior resource `{prior}` must remain untouched on mid-stage rollback"
            );
        }
    }

    // Case B: `update_deck_back` failure rolls back ALL 5 staged cards and ALL 10 staged files
    // while leaving all prior deck cards & files completely untouched.
    {
        let mut g = state.lock().unwrap();
        g.created_file_ids.clear();
        g.created_card_ids.clear();
        g.delete_log.clear();
        g.fail_mode = "update_back".to_owned();
    }
    let err_back = ship_deck_with_client(Arc::clone(&client), &cfg, |_| async {
        Ok(vec![1, 2, 3, 4])
    })
    .await
    .unwrap_err();
    server.abort();
    assert!(
        err_back.to_string().contains("update-deck-back-rejected"),
        "expected original update_deck_back error, got: {err_back}"
    );
    {
        let g = state.lock().unwrap();
        assert_eq!(g.created_card_ids.len(), CARD_COUNT);
        assert_eq!(g.created_file_ids.len(), CARD_COUNT * 2);
        let deleted_set: HashSet<&str> = g.delete_log.iter().map(String::as_str).collect();
        for cid in &g.created_card_ids {
            assert!(
                deleted_set.contains(format!("card:{cid}").as_str()),
                "staged card `{cid}` leaked on update_deck_back rollback"
            );
        }
        for fid in &g.created_file_ids {
            assert!(
                deleted_set.contains(format!("file:{fid}").as_str()),
                "staged file `{fid}` leaked on update_deck_back rollback"
            );
        }
        let last_card_pos = g
            .delete_log
            .iter()
            .rposition(|e| e.starts_with("card:"))
            .unwrap();
        let first_file_pos = g
            .delete_log
            .iter()
            .position(|e| e.starts_with("file:"))
            .unwrap();
        assert!(
            last_card_pos < first_file_pos,
            "all staged cards must be deleted before staged files: {:?}",
            g.delete_log
        );
        for prior in [
            "card:prior-card-1",
            "card:prior-card-2",
            "file:prior-file-1",
            "file:prior-file-2",
        ] {
            assert!(
                !deleted_set.contains(prior),
                "prior resource `{prior}` must remain untouched on update_deck_back rollback"
            );
        }
    }
}
