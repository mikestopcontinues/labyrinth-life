//! Background publish state tracking, explorer terminal status classification,
//! and concurrency-safe priority request queue management for `bayes_explorer`.

use crate::bayes_worker::{CellOutput, block_size_for_players};
use crate::rules_lab::RulesLabAxes;
use lablife_lab::surrogate::{PRIMARY_PLAYERS, semantic_cell_key};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone)]
struct InFlightPublish {
    deltas: Vec<CellOutput>,
    scout_refresh: HashSet<String>,
    rule_keys: HashSet<String>,
}

/// Tracks queued vs. in-flight background publish state so completing or failing a background
/// publish ONLY resolves the exact keys snapshotted when that publish started, never wiping
/// fresh scout refreshes or newly measured rule keys queued while the publish was running.
#[derive(Debug, Default)]
pub(crate) struct PublishTracker {
    pending_deltas: Vec<CellOutput>,
    pending_scout_refresh: HashSet<String>,
    pending_rule_keys: HashSet<String>,
    in_flight: Option<InFlightPublish>,
}

impl PublishTracker {
    #[inline]
    #[must_use]
    pub(crate) const fn is_in_flight(&self) -> bool {
        self.in_flight.is_some()
    }

    #[inline]
    #[must_use]
    pub(crate) const fn has_pending_deltas(&self) -> bool {
        !self.pending_deltas.is_empty()
    }

    #[inline]
    pub(crate) fn record_delta(&mut self, cell: CellOutput) {
        self.pending_deltas.push(cell);
    }

    #[inline]
    pub(crate) fn record_scout_refresh(&mut self, sem_key: String) {
        self.pending_scout_refresh.insert(sem_key);
    }

    #[inline]
    pub(crate) fn record_rule_key(&mut self, rule_key: String) {
        self.pending_rule_keys.insert(rule_key);
    }

    /// Returns all scout-refresh keys not yet reflected in `plan` (pending + in-flight).
    #[must_use]
    pub(crate) fn active_scout_refresh(&self) -> HashSet<String> {
        let mut out = self.pending_scout_refresh.clone();
        if let Some(in_fl) = self.in_flight.as_ref() {
            out.extend(in_fl.scout_refresh.iter().cloned());
        }
        out
    }

    /// Returns all newly measured rule keys not yet reflected in `plan` (pending + in-flight).
    #[must_use]
    pub(crate) fn active_rule_keys(&self) -> HashSet<String> {
        let mut out = self.pending_rule_keys.clone();
        if let Some(in_fl) = self.in_flight.as_ref() {
            out.extend(in_fl.rule_keys.iter().cloned());
        }
        out
    }

    /// Snapshots all currently pending deltas, scout refreshes, and rule keys into `in_flight`
    /// and returns the delta slice to send to the background publisher thread.
    pub(crate) fn begin_publish(&mut self) -> Vec<CellOutput> {
        debug_assert!(
            self.in_flight.is_none(),
            "begin_publish called while another publish is still in flight"
        );
        let deltas = std::mem::take(&mut self.pending_deltas);
        let scout_refresh = std::mem::take(&mut self.pending_scout_refresh);
        let rule_keys = std::mem::take(&mut self.pending_rule_keys);
        let payload = deltas.clone();
        self.in_flight = Some(InFlightPublish {
            deltas,
            scout_refresh,
            rule_keys,
        });
        payload
    }

    /// Commits a successful publish: drops ONLY the snapshotted `in_flight` keys and deltas,
    /// leaving every entry queued while the publish was in flight intact.
    pub(crate) fn on_publish_ok(&mut self) {
        self.in_flight = None;
    }

    /// Rolls back a failed publish: prepends the failed `in_flight` deltas ahead of any newly
    /// queued deltas (preserving chronological order) and merges back all snapshotted
    /// `scout_refresh` and `rule_keys`. Returns the number of restored deltas.
    pub(crate) fn on_publish_err(&mut self) -> usize {
        let Some(failed) = self.in_flight.take() else {
            return 0;
        };
        let restored_count = failed.deltas.len();
        let mut restored = failed.deltas;
        restored.append(&mut self.pending_deltas);
        self.pending_deltas = restored;
        self.pending_scout_refresh.extend(failed.scout_refresh);
        self.pending_rule_keys.extend(failed.rule_keys);
        restored_count
    }
}

/// Classifies the persisted explorer status for a snapshot publish:
/// - `"running"` while pipelined GPU batches are still in flight or normal exploration continues
/// - `"paused"` when halted by `stop_flag` (SIGINT/SIGTERM) with no in-flight batches
/// - `"complete"` when iteration/game cap is reached or no eligible cells remain.
#[inline]
#[must_use]
pub(crate) const fn determine_publish_status(
    stopped: bool,
    cap_or_exhausted: bool,
    in_flight_empty: bool,
) -> &'static str {
    if !in_flight_empty {
        return "running";
    }
    if stopped {
        "paused"
    } else if cap_or_exhausted {
        "complete"
    } else {
        "running"
    }
}

#[inline]
#[must_use]
pub(crate) fn cell_match_counts(h: &CellOutput) -> (usize, usize, usize) {
    let sym = if h.uncertainty.sym_games > 0 {
        h.uncertainty.sym_games
    } else {
        h.row.games_per_match
    };
    let ec = if h.uncertainty.ec_games > 0 {
        h.uncertainty.ec_games
    } else if h.uncertainty.sym_games == 0 {
        h.row.games_per_match
    } else {
        0
    };
    let cp = if h.uncertainty.cp_games > 0 {
        h.uncertainty.cp_games
    } else if h.uncertainty.sym_games == 0 {
        h.row.games_per_match
    } else {
        0
    };
    (sym, ec, cp)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PriorityRequestFile {
    #[serde(default = "default_priority_version")]
    pub(crate) version: u32,
    #[serde(default)]
    pub(crate) requests: Vec<PriorityRequest>,
}

const fn default_priority_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PriorityRequest {
    pub(crate) id: String,
    pub(crate) axes: RulesLabAxes,
    pub(crate) players: usize,
    pub(crate) target: i16,
    #[serde(default = "default_priority_min_games")]
    pub(crate) min_games: usize,
    #[serde(default)]
    pub(crate) requested_at: String,
}

const fn default_priority_min_games() -> usize {
    16
}

#[must_use]
pub(crate) fn load_priority_requests(path: &Path) -> Vec<PriorityRequest> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<PriorityRequestFile>(&text).map_or_default(|f| f.requests)
}

#[must_use]
pub(crate) fn is_valid_priority_request(req: &PriorityRequest) -> bool {
    PRIMARY_PLAYERS.contains(&req.players)
        && lablife_audience::try_build_ruleset_from_axes(&req.axes).is_ok()
}

/// Computes the block-aligned target game count for a priority request.
#[inline]
#[must_use]
pub(crate) const fn priority_target_games(
    players: usize,
    min_games: usize,
    max_cap: usize,
) -> usize {
    let prio_cap = if max_cap < 120 {
        120
    } else if max_cap > 360 {
        360
    } else {
        max_cap
    };
    let clamped = if min_games < 4 {
        4
    } else if min_games > prio_cap {
        prio_cap
    } else {
        min_games
    };
    let bsz = block_size_for_players(players);
    clamped.div_ceil(bsz) * bsz
}

/// Returns `true` iff `measured` satisfies every required match kind for `req`:
/// `sym`, `ec`, and (for 2P) `cp` must all meet `priority_target_games`.
#[must_use]
pub(crate) fn is_priority_request_fulfilled(
    req: &PriorityRequest,
    measured: &BTreeMap<String, CellOutput>,
    max_cap: usize,
) -> bool {
    let target = req.target.clamp(3, 50);
    let req_n = priority_target_games(req.players, req.min_games, max_cap);
    let sk = semantic_cell_key(&req.axes, req.players, target);
    let (cur_sym, cur_ec, cur_cp) = measured.get(&sk).map_or((0, 0, 0), cell_match_counts);
    if req.players == 2 {
        cur_sym.min(cur_ec).min(cur_cp) >= req_n
    } else {
        cur_sym.min(cur_ec) >= req_n
    }
}

#[must_use]
pub(crate) fn has_pending_priority_requests(
    path: &Path,
    measured: &BTreeMap<String, CellOutput>,
    max_cap: usize,
) -> bool {
    load_priority_requests(path).into_iter().any(|req| {
        is_valid_priority_request(&req) && !is_priority_request_fulfilled(&req, measured, max_cap)
    })
}

/// Evaluates the current `priority-requests.json` snapshot and returns the IDs of requests that
/// are either invalid or fulfilled against `measured`.
#[must_use]
pub(crate) fn collect_fulfilled_priority_ids(
    path: &Path,
    measured: &BTreeMap<String, CellOutput>,
    max_cap: usize,
) -> HashSet<String> {
    load_priority_requests(path)
        .into_iter()
        .filter(|req| {
            !is_valid_priority_request(req) || is_priority_request_fulfilled(req, measured, max_cap)
        })
        .map(|req| req.id)
        .collect()
}

/// Re-reads the latest `priority-requests.json` immediately before atomic write, removing ONLY
/// requests whose `id` is in `fulfilled_ids` (and still invalid or fulfilled against `measured`)
/// so any request concurrently appended or bumped by `lablife-labd` is preserved intact.
pub(crate) fn remove_fulfilled_priority_ids(
    path: &Path,
    fulfilled_ids: &HashSet<String>,
    measured: &BTreeMap<String, CellOutput>,
    max_cap: usize,
) -> std::io::Result<usize> {
    if fulfilled_ids.is_empty() || !path.exists() {
        return Ok(0);
    }
    let text = std::fs::read_to_string(path)?;
    let Ok(mut latest) = serde_json::from_str::<PriorityRequestFile>(&text) else {
        return Ok(0);
    };
    let before = latest.requests.len();
    latest.requests.retain(|req| {
        if !fulfilled_ids.contains(&req.id) {
            return true;
        }
        is_valid_priority_request(req) && !is_priority_request_fulfilled(req, measured, max_cap)
    });
    let removed = before.saturating_sub(latest.requests.len());
    if removed > 0 {
        lablife_store::io::atomic_write_json(path, &latest, false)
            .map_err(std::io::Error::other)?;
    }
    Ok(removed)
}

pub(crate) fn prune_fulfilled_priority_requests(
    path: &Path,
    measured: &BTreeMap<String, CellOutput>,
    max_cap: usize,
) {
    if !path.exists() {
        return;
    }
    let fulfilled_ids = collect_fulfilled_priority_ids(path, measured, max_cap);
    if fulfilled_ids.is_empty() {
        return;
    }
    if let Err(err) = remove_fulfilled_priority_ids(path, &fulfilled_ids, measured, max_cap) {
        eprintln!(
            "[rust-bayes-explore] WARNING: failed to prune priority requests at {}: {err}",
            path.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bayes_worker::CellUncertaintySummary;
    use crate::rules_lab::{RawCellAccumulator, build_rules_lab_row};

    fn dummy_cell(
        axes: &RulesLabAxes,
        players: usize,
        target: i16,
        sym: usize,
        ec: usize,
        cp: usize,
    ) -> CellOutput {
        let sk = semantic_cell_key(axes, players, target);
        let id = format!("cell-{players}p-t{target}");
        let acc = RawCellAccumulator::new(id.clone(), players, target);
        let row = build_rules_lab_row(
            10,
            &id,
            &id,
            axes,
            players,
            target,
            sym.min(ec),
            acc.sym.finalize(),
            None,
            None,
            None,
        );
        let unc = CellUncertaintySummary {
            key: sk.clone(),
            players,
            target,
            games_per_match: sym.min(ec),
            sym_games: sym,
            ec_games: ec,
            cp_games: cp,
            pol0_games: 0,
            ec_block_count: 0,
            ec_gap_se: None,
            cp_block_count: 0,
            cp_gap_se: None,
            ec_margin_mean: None,
            ec_margin_se: None,
            ec_gap_margin_corr: None,
            cp_margin_mean: None,
            cp_margin_se: None,
            cp_gap_margin_corr: None,
            pol0_means: None,
            sym_by_deal: Vec::new(),
            pol0_by_deal: Vec::new(),
            turns_se: None,
            late_lc_se: None,
            close_2nd_se: None,
            ru_margin_se: None,
            kl_se: None,
            q_spread_se: None,
            dead_ends_se: None,
            voids_se: None,
            sd_count: 0,
            draw_count: 0,
            sd_or_draw_count: Some(0),
            vvl_tot: 0,
            ded_tot: 0,
            mv_tot: 100,
            unclamp_tot: 5,
            scoring_turn_tot: 50,
            pturn_tot: 100,
            max_fizzle_num: 0,
            max_fizzle_den: 0,
        };
        CellOutput {
            cell_key: sk,
            row,
            uncertainty: unc,
        }
    }

    #[test]
    fn publish_tracker_preserves_entries_added_while_publish_is_in_flight() {
        let ax = RulesLabAxes::default();
        let mut tracker = PublishTracker::default();
        tracker.record_delta(dummy_cell(&ax, 2, 16, 4, 0, 0));
        tracker.record_scout_refresh("scout-1".to_owned());
        tracker.record_rule_key("rule-1".to_owned());

        let sent = tracker.begin_publish();
        assert_eq!(sent.len(), 1);
        assert!(tracker.is_in_flight());

        // While publish #1 is running, batch #2 finishes and queues fresh entries (including a
        // re-queued key `rule-1`!). Both in-flight and fresh entries must be visible to planner.
        tracker.record_delta(dummy_cell(&ax, 3, 18, 6, 0, 0));
        tracker.record_scout_refresh("scout-2".to_owned());
        tracker.record_rule_key("rule-2".to_owned());
        tracker.record_rule_key("rule-1".to_owned());

        let active_scouts = tracker.active_scout_refresh();
        assert!(active_scouts.contains("scout-1") && active_scouts.contains("scout-2"));
        let active_rules = tracker.active_rule_keys();
        assert!(active_rules.contains("rule-1") && active_rules.contains("rule-2"));

        // Publish #1 completes successfully: ONLY publish #1's snapshot is cleared!
        tracker.on_publish_ok();
        assert!(!tracker.is_in_flight());
        assert!(tracker.has_pending_deltas());
        assert!(!tracker.active_scout_refresh().contains("scout-1"));
        assert!(
            tracker.active_scout_refresh().contains("scout-2"),
            "scout-2 added during publish #1 must survive publish #1 completion"
        );
        assert!(
            tracker.active_rule_keys().contains("rule-2")
                && tracker.active_rule_keys().contains("rule-1"),
            "rule keys added during publish #1 must survive publish #1 completion"
        );

        // Publish #2 starts and FAILS: all snapshotted keys + deltas must be retained for retry,
        // with failed deltas ordered ahead of any newer deltas!
        let sent2 = tracker.begin_publish();
        assert_eq!(sent2.len(), 1);
        tracker.record_delta(dummy_cell(&ax, 4, 20, 4, 0, 0));
        tracker.record_scout_refresh("scout-3".to_owned());

        let restored = tracker.on_publish_err();
        assert_eq!(restored, 1);
        assert!(!tracker.is_in_flight());
        assert!(tracker.active_scout_refresh().contains("scout-2"));
        assert!(tracker.active_scout_refresh().contains("scout-3"));
        assert!(tracker.active_rule_keys().contains("rule-2"));

        let retry_payload = tracker.begin_publish();
        assert_eq!(retry_payload.len(), 2);
        assert_eq!(
            retry_payload[0].row.players, 3,
            "failed delta must precede newer delta"
        );
        assert_eq!(retry_payload[1].row.players, 4);
    }

    #[test]
    fn determine_publish_status_distinguishes_paused_complete_and_running() {
        assert_eq!(determine_publish_status(false, false, true), "running");
        assert_eq!(determine_publish_status(true, false, false), "running");
        assert_eq!(determine_publish_status(false, true, false), "running");
        assert_eq!(determine_publish_status(true, false, true), "paused");
        assert_eq!(determine_publish_status(true, true, true), "paused");
        assert_eq!(determine_publish_status(false, true, true), "complete");
    }

    struct TestTempDir(std::path::PathBuf);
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
                    Err(err) => panic!("mkdir {}: {err}", path.display()),
                }
            }
        }
    }
    impl Drop for TestTempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn valid_test_axes() -> RulesLabAxes {
        RulesLabAxes {
            board: "open".to_owned(),
            turn_order: "choice".to_owned(),
            hazards: "physical-only".to_owned(),
            void_rule: "optional-swap".to_owned(),
            hazard_move: "ricochet".to_owned(),
            luck: "draw2-keep3".to_owned(),
            sanctuary_slot: "none".to_owned(),
            sanctuary_mode: "none".to_owned(),
            command: "canon5".to_owned(),
            know_how_override: "remove-only".to_owned(),
            deck_exhaustion: "reshuffle".to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn priority_fulfillment_checks_2p_cp_shortfall_and_preserves_concurrent_appends() {
        let ax = valid_test_axes();
        let req_2p = PriorityRequest {
            id: "req-2p".to_owned(),
            axes: ax.clone(),
            players: 2,
            target: 20,
            min_games: 16,
            requested_at: "2026-12-28T00:00:00Z".to_owned(),
        };
        let req_3p = PriorityRequest {
            id: "req-3p".to_owned(),
            axes: ax.clone(),
            players: 3,
            target: 18,
            min_games: 16,
            requested_at: "2026-12-28T00:00:00Z".to_owned(),
        };
        assert!(is_valid_priority_request(&req_2p));
        assert!(is_valid_priority_request(&req_3p));

        // 2P with sym=16, ec=16, cp=0 must NOT be considered fulfilled!
        let mut measured = BTreeMap::new();
        let c2_short = dummy_cell(&ax, 2, 20, 16, 16, 0);
        measured.insert(c2_short.cell_key.clone(), c2_short);
        assert!(
            !is_priority_request_fulfilled(&req_2p, &measured, 180),
            "2P priority request with cp=0 shortfall must remain unfulfilled"
        );

        // Once 2P cp reaches 16, it IS fulfilled.
        let c2_done = dummy_cell(&ax, 2, 20, 16, 16, 16);
        measured.insert(c2_done.cell_key.clone(), c2_done);
        assert!(is_priority_request_fulfilled(&req_2p, &measured, 180));

        // 3P (bsz=6 -> req_n=18) with sym=18, ec=18, cp=0 IS fulfilled (cp is 2P-only).
        let c3_done = dummy_cell(&ax, 3, 18, 18, 18, 0);
        measured.insert(c3_done.cell_key.clone(), c3_done);
        assert!(is_priority_request_fulfilled(&req_3p, &measured, 180));

        // Concurrent append preservation test:
        let dir = TestTempDir::new("lablife-prio-concurrent-test");
        let path = dir.0.join("priority-requests.json");

        let req_pending = PriorityRequest {
            id: "req-4p-pending".to_owned(),
            axes: ax.clone(),
            players: 4,
            target: 18,
            min_games: 16,
            requested_at: "2026-12-28T00:00:00Z".to_owned(),
        };
        assert!(is_valid_priority_request(&req_pending));
        let initial = PriorityRequestFile {
            version: 1,
            requests: vec![req_2p.clone(), req_pending.clone()],
        };
        lablife_store::io::atomic_write_json(&path, &initial, false).expect("write initial");

        // Step 1: Explorer evaluates snapshot and identifies req-2p as fulfilled.
        let fulfilled = collect_fulfilled_priority_ids(&path, &measured, 180);
        assert_eq!(fulfilled, HashSet::from(["req-2p".to_owned()]));

        // Step 2: Before atomic write, `lablife-labd` concurrently appends `req-concurrent-new`
        // (and even `req-3p` which happens to already be measured, proving non-snapshotted IDs
        // are NEVER clobbered by a stale prune pass!).
        let req_concurrent = PriorityRequest {
            id: "req-concurrent-new".to_owned(),
            axes: ax,
            players: 5,
            target: 16,
            min_games: 20,
            requested_at: "2026-12-28T00:00:05Z".to_owned(),
        };
        let concurrent_state = PriorityRequestFile {
            version: 1,
            requests: vec![req_2p, req_pending, req_concurrent, req_3p],
        };
        lablife_store::io::atomic_write_json(&path, &concurrent_state, false)
            .expect("write concurrent append");

        // Step 3: Explorer re-reads right before atomic write and prunes ONLY `req-2p`.
        let removed = remove_fulfilled_priority_ids(&path, &fulfilled, &measured, 180)
            .expect("prune fulfilled");
        assert_eq!(removed, 1);

        let remaining = load_priority_requests(&path);
        let remaining_ids: Vec<&str> = remaining.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            remaining_ids,
            vec!["req-4p-pending", "req-concurrent-new", "req-3p"],
            "concurrently appended priority requests must be preserved!"
        );
    }
}
