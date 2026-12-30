import { DatabaseSync } from 'node:sqlite';

export const FIXTURE_SOLO_CONFIG_IDS = {
  usurper: 'solo-e2e-usurper',
  usurperTight: 'solo-e2e-usurper-tight',
  thieves: 'solo-e2e-thieves',
} as const;

function makeCommonJson(deckSize: number): string {
  return JSON.stringify({
    common: {
      board: 'playmat-r3-pm9',
      turn_order: 'Choice',
      clock: { 'deck-as-clock': { deck_size: deckSize } },
      defense_slot: 'sanctuary',
      erosion: 'wake-collapse',
      charm_command: 'mode-verb',
      luck_mode: 'draw2-keep3-return-bottom',
    },
    archetype: {
      target_points: 10,
    },
  });
}

export function buildFixtureSoloSqlite(dbPath: string): void {
  const db = new DatabaseSync(dbPath);
  db.exec(`
    PRAGMA journal_mode = WAL;
    CREATE TABLE solo_runs (
      run_id TEXT PRIMARY KEY,
      started_at TEXT NOT NULL,
      git_sha TEXT NOT NULL,
      host TEXT NOT NULL,
      games_per_tier INTEGER NOT NULL,
      notes TEXT NOT NULL
    ) STRICT;
    CREATE TABLE solo_configs (
      config_id TEXT PRIMARY KEY,
      archetype TEXT NOT NULL,
      label TEXT NOT NULL,
      is_control INTEGER NOT NULL,
      config_json TEXT NOT NULL
    ) STRICT;
    CREATE TABLE solo_scores (
      run_id TEXT NOT NULL,
      config_id TEXT NOT NULL,
      total REAL NOT NULL,
      sk REAL NOT NULL,
      dr REAL NOT NULL,
      tn REAL NOT NULL,
      ae REAL NOT NULL,
      sf REAL NOT NULL,
      mn REAL NOT NULL,
      pass_phase0 INTEGER NOT NULL,
      notes TEXT NOT NULL,
      PRIMARY KEY (run_id, config_id)
    ) STRICT;
    CREATE TABLE solo_evaluations (
      run_id TEXT NOT NULL,
      config_id TEXT NOT NULL,
      agent_tier TEXT NOT NULL,
      num_games INTEGER NOT NULL,
      win_rate REAL NOT NULL,
      avg_turns REAL NOT NULL,
      avg_progress_norm REAL NOT NULL,
      zero_exit_rate REAL NOT NULL,
      pure_rotary_rate REAL NOT NULL,
      stall_rotary_rate REAL,
      unique_coord_ratio REAL NOT NULL,
      charm_cmd_pick_rate REAL NOT NULL,
      charm_cmd_offer_rate REAL NOT NULL,
      sanctuary_use_rate REAL NOT NULL,
      clutch_rate REAL NOT NULL,
      walking_dead_frac REAL NOT NULL,
      avg_q_gap REAL NOT NULL,
      avg_max_no_progress REAL NOT NULL,
      min_power_pick_rate REAL NOT NULL,
      defeat_reasons_json TEXT NOT NULL,
      power_offered_json TEXT NOT NULL,
      power_picked_json TEXT NOT NULL,
      mode_metrics_json TEXT NOT NULL,
      PRIMARY KEY (run_id, config_id, agent_tier)
    ) STRICT;
    CREATE TABLE solo_ablations (
      run_id TEXT NOT NULL,
      base_config_id TEXT NOT NULL,
      ablation_config_id TEXT NOT NULL,
      ablation_kind TEXT NOT NULL,
      win_rate_delta REAL NOT NULL,
      progress_delta REAL NOT NULL,
      policy_jsd REAL NOT NULL,
      num_seeds INTEGER NOT NULL
    ) STRICT;
  `);

  const runId = 'e2e-solo-run-1';
  db.prepare(
    'INSERT INTO solo_runs (run_id, started_at, git_sha, host, games_per_tier, notes) VALUES (?, ?, ?, ?, ?, ?)',
  ).run(runId, '2026-12-27T08:00:00.000Z', 'e2efix', 'e2e-host', 64, 'Deterministic E2E solo DB');

  const insertCfg = db.prepare(
    'INSERT INTO solo_configs (config_id, archetype, label, is_control, config_json) VALUES (?, ?, ?, ?, ?)',
  );
  const insertScore = db.prepare(
    'INSERT INTO solo_scores (run_id, config_id, total, sk, dr, tn, ae, sf, mn, pass_phase0, notes) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
  );
  const insertEval = db.prepare(`
    INSERT INTO solo_evaluations (
      run_id, config_id, agent_tier, num_games, win_rate, avg_turns, avg_progress_norm,
      zero_exit_rate, pure_rotary_rate, stall_rotary_rate, unique_coord_ratio,
      charm_cmd_pick_rate, charm_cmd_offer_rate, sanctuary_use_rate, clutch_rate,
      walking_dead_frac, avg_q_gap, avg_max_no_progress, min_power_pick_rate,
      defeat_reasons_json, power_offered_json, power_picked_json, mode_metrics_json
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
  `);

  const soloSpecs = [
    {
      configId: FIXTURE_SOLO_CONFIG_IDS.usurper,
      archetype: 'usurpers-wake',
      label: 'uw/e2e-champion',
      total: 86.4,
      winAz: 0.54,
      deckSize: 40,
    },
    {
      configId: FIXTURE_SOLO_CONFIG_IDS.usurperTight,
      archetype: 'usurpers-wake',
      label: 'uw/e2e-tight-clock',
      total: 84.8,
      winAz: 0.48,
      deckSize: 36,
    },
    {
      configId: FIXTURE_SOLO_CONFIG_IDS.thieves,
      archetype: 'no-honor-among-thieves',
      label: 'nhat/e2e-contender',
      total: 83.2,
      winAz: 0.49,
      deckSize: 40,
    },
  ] as const;

  for (const s of soloSpecs) {
    insertCfg.run(s.configId, s.archetype, s.label, 0, makeCommonJson(s.deckSize));
    insertScore.run(runId, s.configId, s.total, 85.0, 84.0, 86.0, 88.0, 82.0, 87.0, 1, 'e2e');
    for (const [tier, wr, prog] of [
      ['rnd', 0.05, 0.28],
      ['grd', 0.24, 0.58],
      ['az', s.winAz, 0.84],
    ] as const) {
      insertEval.run(
        runId,
        s.configId,
        tier,
        64,
        wr,
        28.4,
        prog,
        0.01,
        0.03,
        0.01,
        0.85,
        0.28,
        0.4,
        0.24,
        0.41,
        0.04,
        0.15,
        3.0,
        0.09,
        JSON.stringify({ DeckExhausted: 20 }),
        JSON.stringify(Array.from({ length: 16 }, () => 10)),
        JSON.stringify(Array.from({ length: 16 }, () => 5)),
        JSON.stringify({ victory_lap_frac: 0.05 }),
      );
    }
  }

  db.close();
}
