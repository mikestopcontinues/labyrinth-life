import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { afterEach, describe, expect, it } from 'vitest';
import {
  computeSoloParetoFrontier,
  extractCommonSoloChips,
  formatSoloModeMetric,
  formatSoloVariantLabel,
  getOracleEvalTier,
  getPrimaryEvalTier,
  humanModeMetricKey,
  humanSoloArchetype,
  humanSoloTier,
  isSoloOracleTier,
  mapAblationSummariesByConfig,
  mapControlsByArchetype,
  pickArchetypeChampions,
  sortSoloTiers,
} from '~/lib/domain/solo';
import {
  getSoloFingerprint,
  loadSoloDatasetFromDir,
  loadSoloDatasetFromDirs,
} from './soloSqliteLoader';

const tempDirs: string[] = [];

function createTempSoloDir(): string {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'lllab-solo-test-'));
  tempDirs.push(dir);
  return dir;
}

function seedSoloSqlite(dbPath: string): void {
  const db = new DatabaseSync(dbPath);
  try {
    db.exec(`
      CREATE TABLE solo_runs (
        run_id TEXT PRIMARY KEY,
        started_at TEXT NOT NULL,
        git_sha TEXT NOT NULL,
        host TEXT NOT NULL,
        games_per_tier INTEGER NOT NULL,
        notes TEXT NOT NULL
      );
      CREATE TABLE solo_configs (
        config_id TEXT PRIMARY KEY,
        archetype TEXT NOT NULL,
        label TEXT NOT NULL,
        is_control INTEGER NOT NULL,
        config_json TEXT NOT NULL
      );
      CREATE TABLE solo_evaluations (
        eval_id TEXT PRIMARY KEY,
        run_id TEXT NOT NULL,
        config_id TEXT NOT NULL,
        agent_tier TEXT NOT NULL,
        num_games INTEGER NOT NULL,
        win_rate REAL NOT NULL,
        avg_turns REAL NOT NULL,
        avg_progress_norm REAL NOT NULL,
        zero_exit_rate REAL NOT NULL,
        pure_rotary_rate REAL NOT NULL,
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
        mode_metrics_json TEXT NOT NULL
      );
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
      );
      CREATE TABLE solo_ablations (
        run_id TEXT NOT NULL,
        base_config_id TEXT NOT NULL,
        ablation_config_id TEXT NOT NULL,
        ablation_kind TEXT NOT NULL,
        win_rate_delta REAL NOT NULL,
        progress_delta REAL NOT NULL,
        policy_jsd REAL NOT NULL,
        num_seeds INTEGER NOT NULL,
        PRIMARY KEY (run_id, base_config_id, ablation_config_id)
      );
    `);

    db.prepare(
      `INSERT INTO solo_runs VALUES ('run-1', '2026-12-25T10:00:00Z', 'abc123', 'cosmo', 32, 'phase1')`,
    ).run();

    const cfgJson = JSON.stringify({
      label: 'usurpers-wake/sanc-freeze',
      common: {
        board: 'open-table',
        turn_order: 'PlayThenMove',
        defense_slot: 'sanctuary',
        erosion: 'wake-collapse',
        charm_command: 'verbatim-pawn',
        luck_mode: 'draw2-keep3-return-bottom',
        restless_labyrinth: true,
        clock: { 'deck-as-clock': { deck_size: 42 } },
      },
    });

    db.prepare(`INSERT INTO solo_configs VALUES (?, ?, ?, ?, ?)`).run(
      'cfg-uw-1',
      'usurpers-wake',
      'usurpers-wake/sanc-freeze',
      0,
      cfgJson,
    );
    db.prepare(`INSERT INTO solo_configs VALUES (?, ?, ?, ?, ?)`).run(
      'cfg-uw-ctrl',
      'usurpers-wake',
      'usurpers-wake/control-null',
      1,
      cfgJson,
    );

    db.prepare(`INSERT INTO solo_scores VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`).run(
      'run-1',
      'cfg-uw-1',
      77.25,
      74.1,
      76.4,
      100.0,
      56.4,
      99.7,
      50.0,
      1,
      'phase1',
    );
    db.prepare(`INSERT INTO solo_scores VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`).run(
      'run-1',
      'cfg-uw-ctrl',
      81.0,
      70.0,
      70.0,
      80.0,
      60.0,
      90.0,
      50.0,
      0,
      'control',
    );

    const insertEval = db.prepare(`
      INSERT INTO solo_evaluations VALUES (
        ?, 'run-1', 'cfg-uw-1', ?, ?, ?, ?, ?, 0.01, 0.02, 0.72, 0.45, 0.8, 0.3,
        0.25, 0.05, 0.14, 2.0, 0.2, '{"DeckExhausted":4}', '[]', '[]', '{"rival_steals":1.5}'
      )
    `);
    insertEval.run('e-orc', 'orc384', 16, 0.88, 17.5, 0.94);
    insertEval.run('e-rnd', 'rnd', 32, 0.06, 14.0, 0.25);
    insertEval.run('e-exp', 'exp128', 32, 0.68, 18.2, 0.85);
  } finally {
    db.close();
  }
}

function writePhase2Db(dbPath: string, runId: string): void {
  const db = new DatabaseSync(dbPath);
  try {
    db.exec(`
      CREATE TABLE solo_runs (run_id TEXT PRIMARY KEY, started_at TEXT NOT NULL, git_sha TEXT NOT NULL, host TEXT NOT NULL, games_per_tier INTEGER NOT NULL, notes TEXT NOT NULL);
      CREATE TABLE solo_configs (config_id TEXT PRIMARY KEY, archetype TEXT NOT NULL, label TEXT NOT NULL, is_control INTEGER NOT NULL, config_json TEXT NOT NULL);
      CREATE TABLE solo_evaluations (
        eval_id TEXT PRIMARY KEY, run_id TEXT NOT NULL, config_id TEXT NOT NULL, agent_tier TEXT NOT NULL,
        num_games INTEGER NOT NULL, win_rate REAL NOT NULL, avg_turns REAL NOT NULL, avg_progress_norm REAL NOT NULL,
        zero_exit_rate REAL NOT NULL, pure_rotary_rate REAL NOT NULL, stall_rotary_rate REAL NOT NULL,
        unique_coord_ratio REAL NOT NULL, charm_cmd_pick_rate REAL NOT NULL, charm_cmd_offer_rate REAL NOT NULL,
        sanctuary_use_rate REAL NOT NULL, clutch_rate REAL NOT NULL, walking_dead_frac REAL NOT NULL,
        avg_q_gap REAL NOT NULL, avg_max_no_progress REAL NOT NULL, min_power_pick_rate REAL NOT NULL,
        defeat_reasons_json TEXT NOT NULL, power_offered_json TEXT NOT NULL, power_picked_json TEXT NOT NULL,
        mode_metrics_json TEXT NOT NULL
      );
      CREATE TABLE solo_scores (run_id TEXT NOT NULL, config_id TEXT NOT NULL, total REAL NOT NULL, sk REAL NOT NULL, dr REAL NOT NULL, tn REAL NOT NULL, ae REAL NOT NULL, sf REAL NOT NULL, mn REAL NOT NULL, pass_phase0 INTEGER NOT NULL, notes TEXT NOT NULL, PRIMARY KEY (run_id, config_id));
      CREATE TABLE solo_ablations (run_id TEXT NOT NULL, base_config_id TEXT NOT NULL, ablation_config_id TEXT NOT NULL, ablation_kind TEXT NOT NULL, win_rate_delta REAL NOT NULL, progress_delta REAL NOT NULL, policy_jsd REAL NOT NULL, num_seeds INTEGER NOT NULL, PRIMARY KEY (run_id, base_config_id, ablation_config_id));
    `);
    db.prepare(
      `INSERT INTO solo_runs VALUES (?, '2026-12-25T19:30:00Z', 'sha2', 'local', 64, 'phase2-v4r8')`,
    ).run(runId);
    db.prepare(
      `INSERT INTO solo_configs VALUES ('c2', 'usurpers-wake', 'usurpers-wake/base', 0, '{}')`,
    ).run();
    db.prepare(
      `INSERT INTO solo_scores VALUES (?, 'c2', 78.6, 84, 72, 95, 81, 90, 22.9, 1, 'phase2')`,
    ).run(runId);
    const ins = db.prepare(`
      INSERT INTO solo_evaluations VALUES (
        ?, ?, 'c2', ?, 64, ?, 17.5, 0.90, 0.01, 0.06, 0.01, 0.80, 0.45, 0.8, 0.25, 0.28, 0.03, 0.16, 1.4, 0.22, '{}', '[]', '[]', '{}'
      )
    `);
    ins.run('e-rnd', runId, 'rnd', 0.05);
    ins.run('e-grd', runId, 'grd', 0.18);
    ins.run('e-clb', runId, 'clb32', 0.44);
    ins.run('e-pol', runId, 'pol', 0.62);
    ins.run('e-az', runId, 'az', 0.8);
    db.prepare(
      `INSERT INTO solo_ablations VALUES (?, 'c2', 'c2-ab1', 'dead-charm-command-120', 0.172, 0.05, 0.0294, 64)`,
    ).run(runId);
    db.prepare(
      `INSERT INTO solo_ablations VALUES (?, 'c2', 'c2-ab2', 'no-wake-collapse', 0.266, 0.09, 0.0191, 64)`,
    ).run(runId);
  } finally {
    db.close();
  }
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop()!;
    rmSync(dir, { recursive: true, force: true });
  }
});

describe('soloSqliteLoader & solo domain helpers', () => {
  it('returns ready=false gracefully when no solo SQLite files exist', () => {
    const dir = createTempSoloDir();
    const res = loadSoloDatasetFromDir(dir);
    expect(res.ready).toBe(false);
    expect(res.availableDatasets).toEqual([]);
    expect(res.configs).toEqual([]);
    expect(getSoloFingerprint([dir])).toBe('empty');
  });

  it('loads configs, sorts tiers canonically, extracts human chips, and picks non-control champions', () => {
    const dir = createTempSoloDir();
    seedSoloSqlite(path.join(dir, 'solo-phase1.sqlite'));

    const res = loadSoloDatasetFromDir(dir, 'phase1');
    expect(res.ready).toBe(true);
    expect(res.availableDatasets).toEqual(['phase1']);
    expect(res.run?.host).toBe('cosmo');
    expect(res.configs).toHaveLength(2);

    const champs = pickArchetypeChampions(res.configs);
    expect(champs).toHaveLength(1);
    expect(champs[0]?.configId).toBe('cfg-uw-1'); // prefers non-control over higher-scoring control
    const ctrls = mapControlsByArchetype(res.configs);
    expect(ctrls.get('usurpers-wake')?.configId).toBe('cfg-uw-ctrl');

    const tiers = champs[0]!.tiers;
    expect(tiers.map((t) => t.agentTier)).toEqual(['rnd', 'exp128', 'orc384']);
    expect(getPrimaryEvalTier(tiers)?.agentTier).toBe('exp128');
    expect(getOracleEvalTier(tiers)?.agentTier).toBe('orc384');

    expect(humanSoloArchetype('usurpers-wake')).toBe("Usurper's Wake");
    expect(formatSoloVariantLabel('usurpers-wake/sanc-freeze')).toBe('sanc-freeze');
    expect(
      extractCommonSoloChips({ common: { board: 'open-table', restless_labyrinth: true } }),
    ).toEqual(['Open table', 'Restless Labyrinth']);
    expect(champs[0]!.commonAxes).toContain('42-card deck clock');
    expect(champs[0]!.commonAxes).toContain('Wake collapse');
    expect(getSoloFingerprint([dir])).toContain('phase1:');
  });

  it('loads Phase-0 solo-sweep.sqlite archives that predate the pure_rotary_rate column', () => {
    const dir = createTempSoloDir();
    const dbPath = path.join(dir, 'solo-sweep.sqlite');
    const db = new DatabaseSync(dbPath);
    try {
      db.exec(`
        CREATE TABLE solo_runs (run_id TEXT PRIMARY KEY, started_at TEXT NOT NULL, git_sha TEXT NOT NULL, host TEXT NOT NULL, games_per_tier INTEGER NOT NULL, notes TEXT NOT NULL);
        CREATE TABLE solo_configs (config_id TEXT PRIMARY KEY, archetype TEXT NOT NULL, label TEXT NOT NULL, is_control INTEGER NOT NULL, config_json TEXT NOT NULL);
        CREATE TABLE solo_evaluations (
          eval_id TEXT PRIMARY KEY, run_id TEXT NOT NULL, config_id TEXT NOT NULL, agent_tier TEXT NOT NULL,
          num_games INTEGER NOT NULL, win_rate REAL NOT NULL, avg_turns REAL NOT NULL, avg_progress_norm REAL NOT NULL,
          zero_exit_rate REAL NOT NULL, unique_coord_ratio REAL NOT NULL, charm_cmd_pick_rate REAL NOT NULL,
          charm_cmd_offer_rate REAL NOT NULL, sanctuary_use_rate REAL NOT NULL, clutch_rate REAL NOT NULL,
          walking_dead_frac REAL NOT NULL, avg_q_gap REAL NOT NULL, avg_max_no_progress REAL NOT NULL,
          min_power_pick_rate REAL NOT NULL, defeat_reasons_json TEXT NOT NULL, power_offered_json TEXT NOT NULL,
          power_picked_json TEXT NOT NULL, mode_metrics_json TEXT NOT NULL
        );
        CREATE TABLE solo_scores (run_id TEXT NOT NULL, config_id TEXT NOT NULL, total REAL NOT NULL, sk REAL NOT NULL, dr REAL NOT NULL, tn REAL NOT NULL, ae REAL NOT NULL, sf REAL NOT NULL, mn REAL NOT NULL, pass_phase0 INTEGER NOT NULL, notes TEXT NOT NULL, PRIMARY KEY (run_id, config_id));
        CREATE TABLE solo_ablations (run_id TEXT NOT NULL, base_config_id TEXT NOT NULL, ablation_config_id TEXT NOT NULL, ablation_kind TEXT NOT NULL, win_rate_delta REAL NOT NULL, progress_delta REAL NOT NULL, policy_jsd REAL NOT NULL, num_seeds INTEGER NOT NULL, PRIMARY KEY (run_id, base_config_id, ablation_config_id));
      `);
      db.prepare(
        `INSERT INTO solo_runs VALUES ('r0', '2026-12-24T00:00:00Z', 'sha0', 'unknown', 32, 'phase0')`,
      ).run();
      db.prepare(
        `INSERT INTO solo_configs VALUES ('c0', 'shadow-hunt', 'shadow-hunt/base', 0, '{}')`,
      ).run();
      db.prepare(
        `INSERT INTO solo_scores VALUES ('r0', 'c0', 71.5, 70, 72, 74, 70, 75, 50, 1, 'phase0')`,
      ).run();
      db.prepare(`
        INSERT INTO solo_evaluations VALUES (
          'e0', 'r0', 'c0', 'clb32', 32, 0.55, 16.0, 0.72, 0.02, 0.70, 0.45, 0.8, 0.2, 0.15, 0.08, 0.12, 2.0, 0.2, '{}', '[]', '[]', '{}'
        )
      `).run();
    } finally {
      db.close();
    }

    const res = loadSoloDatasetFromDir(dir, 'phase0');
    expect(res.ready).toBe(true);
    expect(res.dataset).toBe('phase0');
    expect(res.configs).toHaveLength(1);
    expect(res.configs[0]?.tiers[0]?.pureRotaryRate).toBe(0);
    expect(res.configs[0]?.tiers[0]?.stallRotaryRate).toBeNull();
  });

  it('prefers solo-phase15.sqlite as default and loads stall_rotary_rate and solo_ablations', () => {
    const dir = createTempSoloDir();
    seedSoloSqlite(path.join(dir, 'solo-phase1.sqlite'));
    const p15Path = path.join(dir, 'solo-phase15.sqlite');
    const db = new DatabaseSync(p15Path);
    try {
      db.exec(`
        CREATE TABLE solo_runs (run_id TEXT PRIMARY KEY, started_at TEXT NOT NULL, git_sha TEXT NOT NULL, host TEXT NOT NULL, games_per_tier INTEGER NOT NULL, notes TEXT NOT NULL);
        CREATE TABLE solo_configs (config_id TEXT PRIMARY KEY, archetype TEXT NOT NULL, label TEXT NOT NULL, is_control INTEGER NOT NULL, config_json TEXT NOT NULL);
        CREATE TABLE solo_evaluations (
          eval_id TEXT PRIMARY KEY, run_id TEXT NOT NULL, config_id TEXT NOT NULL, agent_tier TEXT NOT NULL,
          num_games INTEGER NOT NULL, win_rate REAL NOT NULL, avg_turns REAL NOT NULL, avg_progress_norm REAL NOT NULL,
          zero_exit_rate REAL NOT NULL, pure_rotary_rate REAL NOT NULL, stall_rotary_rate REAL NOT NULL,
          unique_coord_ratio REAL NOT NULL, charm_cmd_pick_rate REAL NOT NULL, charm_cmd_offer_rate REAL NOT NULL,
          sanctuary_use_rate REAL NOT NULL, clutch_rate REAL NOT NULL, walking_dead_frac REAL NOT NULL,
          avg_q_gap REAL NOT NULL, avg_max_no_progress REAL NOT NULL, min_power_pick_rate REAL NOT NULL,
          defeat_reasons_json TEXT NOT NULL, power_offered_json TEXT NOT NULL, power_picked_json TEXT NOT NULL,
          mode_metrics_json TEXT NOT NULL
        );
        CREATE TABLE solo_scores (run_id TEXT NOT NULL, config_id TEXT NOT NULL, total REAL NOT NULL, sk REAL NOT NULL, dr REAL NOT NULL, tn REAL NOT NULL, ae REAL NOT NULL, sf REAL NOT NULL, mn REAL NOT NULL, pass_phase0 INTEGER NOT NULL, notes TEXT NOT NULL, PRIMARY KEY (run_id, config_id));
        CREATE TABLE solo_ablations (run_id TEXT NOT NULL, base_config_id TEXT NOT NULL, ablation_config_id TEXT NOT NULL, ablation_kind TEXT NOT NULL, win_rate_delta REAL NOT NULL, progress_delta REAL NOT NULL, policy_jsd REAL NOT NULL, num_seeds INTEGER NOT NULL, PRIMARY KEY (run_id, base_config_id, ablation_config_id));
      `);
      db.prepare(
        `INSERT INTO solo_runs VALUES ('r15', '2026-12-25T17:00:00Z', 'sha15', 'cosmo', 32, 'phase15')`,
      ).run();
      db.prepare(
        `INSERT INTO solo_configs VALUES ('c15', 'the-other-you', 'other-you/p1-q3-e2-l4-d42', 0, '{}')`,
      ).run();
      db.prepare(
        `INSERT INTO solo_scores VALUES ('r15', 'c15', 87.28, 75, 80, 99, 80, 93, 100, 1, 'phase15')`,
      ).run();
      db.prepare(`
        INSERT INTO solo_evaluations VALUES (
          'e15', 'r15', 'c15', 'exp128', 32, 0.72, 17.0, 0.88, 0.01, 0.08, 0.015, 0.80, 0.50, 0.8, 0.2, 0.25, 0.04, 0.14, 1.5, 0.25, '{}', '[]', '[]', '{}'
        )
      `).run();
      db.prepare(
        `INSERT INTO solo_ablations VALUES ('r15', 'c15', 'c15-ab1', 'dead-charm-command-120', 0.078, 0.01, 0.1183, 64)`,
      ).run();
    } finally {
      db.close();
    }

    const res = loadSoloDatasetFromDir(dir);
    expect(res.ready).toBe(true);
    expect(res.dataset).toBe('phase15');
    expect(res.availableDatasets).toEqual(['phase15', 'phase1']);
    expect(res.configs[0]?.tiers[0]?.stallRotaryRate).toBeCloseTo(0.015, 4);
    expect(res.ablations).toHaveLength(1);
    expect(res.ablations[0]?.ablationKind).toBe('dead-charm-command-120');
    expect(res.ablations[0]?.numSeeds).toBe(64);

    // Phase-1.5 BGG study schema (rankedWave1Finalists + actionAppPct + per-variant matching)
    const studyPath = path.join(dir, 'solo_phase15_bgg_study.json');
    writeFileSync(
      studyPath,
      JSON.stringify({
        studyId: 'labyrinth-life-1p-solo-phase15-bgg-calibration',
        rankedWave1Finalists: [
          {
            id: 'other-you/p1-q3-e2-l4-d42',
            archetype: 'the-other-you',
            unifiedSoloBgg: 6.904,
            quantSoloCqrBgg: 7.026,
            unified1PApprovalPct: 65.02,
            topChoiceSharePct: 0,
            byCohort: {
              S1_brisk_spatial_solitaire_addicts: { score1To5: 4.1, actionAppPct: 90 },
            },
          },
        ],
      }),
    );
    const withAud = loadSoloDatasetFromDirs([dir], 'phase15', [studyPath]);
    expect(withAud.audienceStudyLabel).toBe('Phase 1.5');
    expect(withAud.audienceByVariant['other-you/p1-q3-e2-l4-d42']?.unifiedSoloBgg).toBeCloseTo(
      6.904,
      3,
    );
    expect(
      withAud.audienceByArchetype['the-other-you']?.byCohort.S1_brisk_spatial_solitaire_addicts
        ?.actionApp,
    ).toBe(90);
  });

  it('prefers solo-phase2.sqlite, selects neural az over clb32, summarizes ablation deltas, and deduplicates identical solo-sweep.sqlite', () => {
    const dir = createTempSoloDir();
    seedSoloSqlite(path.join(dir, 'solo-phase1.sqlite'));

    writePhase2Db(path.join(dir, 'solo-phase2.sqlite'), 'phase2-v4r8-1798226110');
    writePhase2Db(path.join(dir, 'solo-sweep.sqlite'), 'phase2-v4r8-1798226110');

    const res = loadSoloDatasetFromDir(dir);
    expect(res.ready).toBe(true);
    expect(res.dataset).toBe('phase2');
    // Identical run_id in solo-sweep.sqlite is deduplicated out of availableDatasets
    expect(res.availableDatasets).toEqual(['phase2', 'phase1']);
    expect(res.datasetLabels.phase2).toBe('Phase 2 · AlphaZero (5 tiers)');

    const tiers = res.configs[0]!.tiers;
    expect(tiers.map((t) => t.agentTier)).toEqual(['rnd', 'grd', 'clb32', 'pol', 'az']);
    expect(getPrimaryEvalTier(tiers)?.agentTier).toBe('az');
    expect(getPrimaryEvalTier(tiers)?.winRate).toBeCloseTo(0.8, 3);

    const summaries = mapAblationSummariesByConfig(res.ablations);
    const uwSummary = summaries.get('c2');
    expect(uwSummary?.primaryKind).toBe('no-wake-collapse');
    expect(uwSummary?.primaryDelta).toBeCloseTo(0.266, 3);
    expect(uwSummary?.count).toBe(2);
    expect(uwSummary?.tooltip).toContain('No Wake Collapse: +26.6%');
    expect(uwSummary?.tooltip).toContain('Dead Charm/Cmd (120-card): +17.2%');
  });

  it('loads SoloCQR v2 calibration JSON with 23-config quant scores, C1..C6 cohorts, and Wave-2 finalist lift', () => {
    const dir = createTempSoloDir();
    writePhase2Db(path.join(dir, 'solo-phase2.sqlite'), 'phase2-v4r8-1798226110');

    const cqrPath = path.join(dir, 'solo-cqr-v2-calibration.json');
    writeFileSync(
      cqrPath,
      JSON.stringify({
        schemaVersion: 'solo-cqr-v2.0.0',
        validationSummary: {
          pollRecPlusSlices: {
            sharedBoxes2PPlus: { n: 963, mae: 0.137, spearmanRho: 0.4568 },
          },
          ratingAndSplitConformalSlices: {
            sharedBoxes2PPlus: {
              n: 752,
              r2: 0.4205,
              mae: 0.3145,
              weightedCoverage80: 0.8079,
              weightedCoverage90: 0.9152,
            },
          },
          simplexViolations: 0,
        },
        empiricalDecision2BenchmarkAnchor: {
          loocvMetrics: { n: 10, r2: 0.685, mae: 0.2953, pearsonR: 0.8292, spearmanRho: 0.7455 },
        },
        hypeImmunityNegativeControlAudit: {
          neutralStrip91CalibratedBgg: 6.247,
          hypedStrip91CalibratedBgg: 6.192,
          hypeInflationBggDelta: -0.055,
          bothStrictlyBelowAllFinalists: true,
        },
        finalistUnifiedSummary: [
          {
            modePrefix: 'LL_WAKE',
            engineLabel: 'usurpers-wake/base',
            currentBaseline: {
              quantSoloCqrV2Bgg: 7.524,
              quantCi80: [7.061, 8.074],
              poll1PRecPlus: 0.7997,
              poll1PBest: 0.1882,
              mechDeltaBgg: -0.0061,
              avatarD1To5: 3.117,
              avatarCalibratedBgg: 7.362,
              avatarRecPlus: 0.598,
              avatarBounce: 0.229,
              bySharedBoxCohortD1To5: {
                C6_CozySpatial: 2.246,
                C5_EuroPurist: 4.056,
              },
              unifiedSoloBggV2: 7.451,
              unifiedCi80: [7.129, 7.812],
            },
            wave2ZeroComponentEnhanced: {
              quantSoloCqrV2Bgg: 7.841,
              quantCi80: [7.304, 8.406],
              poll1PRecPlus: 0.8473,
              poll1PBest: 0.229,
              mechDeltaBgg: 0.073,
              avatarD1To5: 3.876,
              avatarCalibratedBgg: 7.884,
              avatarRecPlus: 0.838,
              avatarBounce: 0.011,
              bySharedBoxCohortD1To5: {
                C6_CozySpatial: 3.551,
                C5_EuroPurist: 3.842,
              },
              unifiedSoloBggV2: 7.86,
              unifiedCi80: [7.505, 8.228],
            },
            wave2StructuralLiftBgg: 0.409,
            wave2AvatarLiftBgg: 0.522,
          },
        ],
        all23Phase2QuantV2: [
          {
            configId: 'c2',
            label: 'usurpers-wake/base',
            archetype: 'usurpers-wake',
            poll: { pBest: 0.1882, pRecPlus: 0.7997 },
            mechHealth: { mechDeltaBgg: -0.0061 },
            soloCqrV2: { pointBgg: 7.524, ci80: [7.061, 8.074] },
          },
          {
            configId: 'c2-rc',
            label: 'usurpers-wake/rival-cycle',
            archetype: 'usurpers-wake',
            poll: { pBest: 0.182, pRecPlus: 0.774 },
            mechHealth: { mechDeltaBgg: -0.05 },
            soloCqrV2: { pointBgg: 7.46, ci80: [7.0, 8.01] },
          },
        ],
      }),
    );

    const res = loadSoloDatasetFromDirs([dir], 'phase2', [cqrPath]);
    expect(res.audienceStudyLabel).toBe('SoloCQR v2');
    expect(res.audienceCalibration?.sharedBoxValidation.coverage80).toBeCloseTo(0.8079, 4);
    expect(res.audienceCalibration?.benchmarkAnchor.mae).toBeCloseTo(0.2953, 4);
    expect(res.audienceCalibration?.hypeAudit.belowAllFinalists).toBe(true);
    expect(res.audienceCalibration?.finalists).toHaveLength(1);
    expect(res.audienceCalibration?.finalists[0]?.wave2Bgg).toBeCloseTo(7.86, 3);

    const wakeBase = res.audienceByVariant['usurpers-wake/base'];
    expect(wakeBase?.isFinalistUnified).toBe(true);
    expect(wakeBase?.unifiedSoloBgg).toBeCloseTo(7.451, 3);
    expect(wakeBase?.byCohort.C6_CozySpatial?.score1To5).toBeCloseTo(2.246, 3);
    expect(wakeBase?.wave2?.byCohortD1To5.C6_CozySpatial).toBeCloseTo(3.551, 3);

    const wakeRival = res.audienceByVariant['usurpers-wake/rival-cycle'];
    expect(wakeRival?.isFinalistUnified).toBe(false);
    expect(wakeRival?.unifiedSoloBgg).toBeCloseTo(7.46, 3);
    expect(wakeRival?.unified1PApprovalPct).toBeCloseTo(77.4, 1);

    // When a finalist engineLabel has wave2Enhanced: true (solo-v5), unifiedSoloBgg uses Wave-2 BGG
    const cqrW2Path = path.join(dir, 'solo-cqr-v2-w2.json');
    writeFileSync(
      cqrW2Path,
      JSON.stringify({
        schemaVersion: 'solo-cqr-v2.0.0',
        validationSummary: {
          pollRecPlusSlices: { sharedBoxes2PPlus: { n: 963, mae: 0.137, spearmanRho: 0.4568 } },
          ratingAndSplitConformalSlices: {
            sharedBoxes2PPlus: {
              n: 752,
              r2: 0.4205,
              mae: 0.3145,
              weightedCoverage80: 0.8079,
              weightedCoverage90: 0.9152,
            },
          },
          simplexViolations: 0,
        },
        empiricalDecision2BenchmarkAnchor: {
          loocvMetrics: { n: 10, r2: 0.685, mae: 0.2953, pearsonR: 0.8292, spearmanRho: 0.7455 },
        },
        hypeImmunityNegativeControlAudit: {
          neutralStrip91CalibratedBgg: 6.247,
          hypedStrip91CalibratedBgg: 6.192,
          hypeInflationBggDelta: -0.055,
          bothStrictlyBelowAllFinalists: true,
        },
        finalistUnifiedSummary: [
          {
            modePrefix: 'LL_SHADOW',
            engineLabel: 'shadow-final/r25-gaze-dare-t9-d28-l3',
            currentBaseline: {
              quantSoloCqrV2Bgg: 7.3,
              quantCi80: [6.8, 7.8],
              poll1PRecPlus: 0.78,
              poll1PBest: 0.24,
              mechDeltaBgg: -0.1,
              avatarD1To5: 3.4,
              avatarCalibratedBgg: 7.55,
              avatarRecPlus: 0.66,
              avatarBounce: 0.16,
              bySharedBoxCohortD1To5: { C6_CozySpatial: 2.77 },
              unifiedSoloBggV2: 7.419,
              unifiedCi80: [7.09, 7.78],
            },
            wave2ZeroComponentEnhanced: {
              quantSoloCqrV2Bgg: 7.56,
              quantCi80: [7.02, 8.1],
              poll1PRecPlus: 0.83,
              poll1PBest: 0.29,
              mechDeltaBgg: 0.08,
              avatarD1To5: 4.25,
              avatarCalibratedBgg: 8.14,
              avatarRecPlus: 0.92,
              avatarBounce: 0.01,
              bySharedBoxCohortD1To5: { C6_CozySpatial: 3.85 },
              unifiedSoloBggV2: 7.819,
              unifiedCi80: [7.46, 8.19],
            },
            wave2StructuralLiftBgg: 0.4,
            wave2AvatarLiftBgg: 0.59,
          },
        ],
        all23Phase2QuantV2: [
          {
            configId: 'sh-1',
            label: 'shadow-final/r25-gaze-dare-t9-d28-l3',
            archetype: 'shadow-hunt',
            wave2Enhanced: true,
            poll: { pBest: 0.29, pRecPlus: 0.83 },
            mechHealth: { mechDeltaBgg: 0.08 },
            soloCqrV2: { pointBgg: 7.56, ci80: [7.02, 8.1] },
          },
        ],
      }),
    );
    const resW2 = loadSoloDatasetFromDirs([dir], 'phase2', [cqrW2Path]);
    const sh = resW2.audienceByVariant['shadow-final/r25-gaze-dare-t9-d28-l3'];
    expect(sh?.isWave2Enhanced).toBe(true);
    expect(sh?.unifiedSoloBgg).toBeCloseTo(7.819, 3);
    expect(sh?.baselineSoloBgg).toBeCloseTo(7.419, 3);
    expect(sh?.unified1PApprovalPct).toBeCloseTo(83, 1);

    // SoloCQR v3: detects SoloCQR v3 label, Bradley-Terry tournament leaderboard, and multi-mode portfolio
    const cqrV3Path = path.join(dir, 'solo-cqr-v3-calibration.json');
    writeFileSync(
      cqrV3Path,
      JSON.stringify({
        schemaVersion: 'solo-cqr-v3.0.0',
        validationSummary: {
          pollRecPlusSlices: { sharedBoxes2PPlus: { n: 963, mae: 0.137, spearmanRho: 0.4568 } },
          ratingAndSplitConformalSlices: {
            sharedBoxes2PPlus: {
              n: 752,
              r2: 0.4205,
              mae: 0.3145,
              weightedCoverage80: 0.8079,
              weightedCoverage90: 0.9152,
            },
          },
          simplexViolations: 0,
        },
        empiricalDecision2BenchmarkAnchor: {
          loocvMetrics: { n: 24, r2: 0.7153, mae: 0.2362, pearsonR: 0.8458, spearmanRho: 0.8174 },
        },
        hypeImmunityNegativeControlAudit: {
          neutralStrip91CalibratedBgg: 6.247,
          hypedStrip91CalibratedBgg: 6.192,
          hypeInflationBggDelta: -0.055,
          bothStrictlyBelowAllFinalists: true,
        },
        finalistUnifiedSummary: [],
        all23Phase2QuantV2: [],
        pairwiseBradleyTerryTournament: {
          leaderboard: [
            {
              code: 'LL_SPOTLIGHT_W35_WAKE',
              engineLabel: 'w35-rival/spotlight-cw-wake-t11-r6-d28',
              archetype: 'usurpers-wake',
              btLogStrength: 0.2901,
              meanPairwiseWinRate: 0.5794,
              stationarySingleCellAvatarBgg: 7.577,
              btShrinkageAvatarBgg: 7.618,
            },
          ],
        },
        multiModePortfolioAnalysis: [
          {
            packageId: 'PKG_2B_TOUR_PLUS_SHADOW',
            label: '2 Modes · Grand Tour + Shadow Hunt',
            modeCount: 2,
            soloRulebookPages: 1.6,
            firstNightSmoothStartProb: 0.835,
            directRecPlusProb: 0.854,
            empiricalRulebookBloatDragBgg: 0.034,
            portfolio1PSoloBggV3: 7.805,
            projectedOverall1To6PBoxBgg: 7.825,
          },
        ],
        v6NeuralEvaluationSummary: [
          {
            label: 'v6-patron/r2-wander-taste2-t15-d30',
            archetype: 'patron-tour',
            quantSoloCqrV3Bgg: 7.673,
            unifiedSoloBggV3: 7.63,
            ci80: [7.202, 8.178],
            r10PolicyUndertrained: true,
            r10Note: 'R10 cold-start undertrained',
          },
        ],
        wave4EvaluationSummary: [
          {
            label: 'w4-patron/p1-diva-selfie-t14-d30',
            archetype: 'patron-tour',
            quantSoloCqrV3Bgg: 7.89,
            unifiedSoloBggV3: 7.835,
            ci80: [7.35, 8.34],
          },
        ],
      }),
    );
    const resV3 = loadSoloDatasetFromDirs([dir], 'phase2', [cqrV3Path]);
    expect(resV3.audienceStudyLabel).toBe('SoloCQR v3');
    expect(resV3.audienceCalibration?.benchmarkAnchor.n).toBe(24);
    expect(resV3.audienceCalibration?.benchmarkAnchor.mae).toBeCloseTo(0.2362, 4);
    expect(resV3.audienceCalibration?.btLeaderboard).toHaveLength(1);
    expect(resV3.audienceCalibration?.btLeaderboard[0]?.meanPairwiseWinRate).toBeCloseTo(0.5794, 4);
    expect(resV3.audienceCalibration?.portfolioPackages).toHaveLength(1);
    expect(resV3.audienceCalibration?.portfolioPackages[0]?.portfolio1PSoloBggV3).toBeCloseTo(
      7.805,
      3,
    );
    const v6Patron = resV3.audienceByVariant['v6-patron/r2-wander-taste2-t15-d30'];
    expect(v6Patron?.unifiedSoloBgg).toBeCloseTo(7.63, 3);
    expect(v6Patron?.r10PolicyUndertrained).toBe(true);
    expect(v6Patron?.r10Note).toBe('R10 cold-start undertrained');
    const w4Patron = resV3.audienceByVariant['w4-patron/p1-diva-selfie-t14-d30'];
    expect(w4Patron?.unifiedSoloBgg).toBeCloseTo(7.835, 3);
  });

  it('supports matched-budget az_orc & orc128 Oracle tiers, wave2/wave25 DBs, and new mode metrics formatting', () => {
    const dir = createTempSoloDir();
    writePhase2Db(path.join(dir, 'solo-wave25.sqlite'), 'wave25-run-1');
    writePhase2Db(path.join(dir, 'solo-wave2.sqlite'), 'wave2-run-1');

    const res = loadSoloDatasetFromDir(dir);
    expect(res.ready).toBe(true);
    expect(res.dataset).toBe('wave25');
    expect(res.availableDatasets).toEqual(['wave25', 'wave2']);
    expect(res.datasetLabels.wave25).toBe('Wave 2.5 · Refined (5 tiers)');
    expect(res.datasetLabels.wave2).toBe('Wave 2 · Enhanced (5 tiers)');

    const sampleTiers = [
      { ...res.configs[0]!.tiers[0]!, agentTier: 'az_orc', winRate: 0.91 },
      { ...res.configs[0]!.tiers[0]!, agentTier: 'az', winRate: 0.78 },
      { ...res.configs[0]!.tiers[0]!, agentTier: 'pol', winRate: 0.55 },
      { ...res.configs[0]!.tiers[0]!, agentTier: 'clb32', winRate: 0.4 },
      { ...res.configs[0]!.tiers[0]!, agentTier: 'rnd', winRate: 0.05 },
    ];
    const sorted = sortSoloTiers(sampleTiers);
    expect(sorted.map((t) => t.agentTier)).toEqual(['rnd', 'clb32', 'pol', 'az', 'az_orc']);
    expect(getPrimaryEvalTier(sorted)?.agentTier).toBe('az');
    expect(getOracleEvalTier(sorted)?.agentTier).toBe('az_orc');
    expect(humanSoloTier('az_orc')).toBe('AZ-Orc');
    expect(humanSoloTier('orc128')).toBe('Orc128');
    expect(isSoloOracleTier('az_orc')).toBe(true);
    expect(isSoloOracleTier('orc128')).toBe(true);
    expect(isSoloOracleTier('az')).toBe(false);

    // CPU Wave-2.5 tiers: exp128 primary + orc128 matched-budget oracle
    const cpuTiers = [
      { ...res.configs[0]!.tiers[0]!, agentTier: 'orc128', winRate: 0.84 },
      { ...res.configs[0]!.tiers[0]!, agentTier: 'exp128', winRate: 0.66 },
    ];
    expect(getPrimaryEvalTier(cpuTiers)?.agentTier).toBe('exp128');
    expect(getOracleEvalTier(cpuTiers)?.agentTier).toBe('orc128');

    // Mode metrics formatting
    expect(humanModeMetricKey('identity_policy_jsd')).toBe('Identity Policy JSD');
    expect(formatSoloModeMetric('identity_policy_jsd', 0.0342)).toBe('0.0342');
    expect(formatSoloModeMetric('avg_q_consequence', 0.1456)).toBe('0.146');
    expect(formatSoloModeMetric('live_finish_rate', 0.625)).toBe('62.5%');
    expect(formatSoloModeMetric('victory_lap_frac', 0.042)).toBe('4.2%');
    expect(formatSoloModeMetric('dares_scored', 3.4)).toBe('3.40');
  });

  it('computes per-game Pareto frontiers, cross-wave convergence history, wave3 slot, and solo-rules-report.json', () => {
    const dir = createTempSoloDir();
    seedSoloSqlite(path.join(dir, 'solo-phase1.sqlite'));
    writePhase2Db(path.join(dir, 'solo-phase2.sqlite'), 'phase2-v5-run');
    writePhase2Db(path.join(dir, 'solo-wave3.sqlite'), 'wave3-run');
    writePhase2Db(path.join(dir, 'solo-wave35.sqlite'), 'wave35-run');
    writePhase2Db(path.join(dir, 'solo-v6-final.sqlite'), 'v6-final-run');
    writePhase2Db(path.join(dir, 'solo-wave4.sqlite'), 'w4-run');
    writePhase2Db(path.join(dir, 'solo-wave45.sqlite'), 'w45-run');
    writePhase2Db(path.join(dir, 'solo-wave5.sqlite'), 'w5-run');
    writePhase2Db(path.join(dir, 'solo-wave55.sqlite'), 'w55-run');
    writePhase2Db(path.join(dir, 'solo-v7-final.sqlite'), 'v7-final-run');

    writeFileSync(
      path.join(dir, 'solo-rules-report.json'),
      JSON.stringify({
        schemaVersion: 'solo-rules-report.v1',
        updatedAt: '2026-12-26T02:20:00Z',
        title: '1P Solo Modes · Rules & Variations',
        modes: [
          {
            archetype: 'usurpers-wake',
            name: "Usurper's Wake",
            tagline: 'Pendulum rival market race.',
            currentChampionLabel: 'wake-final/r3-obs-simple-r4-d48',
            setup: ['Shuffle 120-card deck.'],
            turnStructure: ['Play a card, resolve power, move pawn.'],
            specialRules: ['Rival sweeps left-to-right across the market.'],
            winLoss: {
              win: 'Reach 10+ points and beat Rival.',
              loss: 'Deck empties while behind.',
            },
            evaluatedVariations: [
              {
                label: 'wake-final/r3-obs-simple-r4-d48',
                wave: 'v5',
                status: 'champion',
                change: '4-card obs simple',
                finding: '80.06 SoloScore, 7.83 BGG',
              },
            ],
            upcomingWave3Variations: [
              {
                name: 'wake-trail-no-memory',
                hypothesis: 'Remove oldest-card erosion memory load',
                targetMetric: 'Cozy Spatial +0.4',
              },
            ],
          },
        ],
      }),
    );

    const res = loadSoloDatasetFromDir(dir);
    expect(res.dataset).toBe('v7');
    expect(res.availableDatasets).toEqual([
      'v7',
      'wave55',
      'wave5',
      'wave45',
      'wave4',
      'v6',
      'wave35',
      'wave3',
      'phase2',
      'phase1',
    ]);
    expect(res.datasetLabels.v7).toBe('Wave 5 Final · solo-v7 AZ (5 tiers)');
    expect(res.datasetLabels.wave55).toBe('Wave 5.5 · Centering (5 tiers)');
    expect(res.datasetLabels.wave5).toBe('Wave 5 · 8.00+ (5 tiers)');
    expect(res.datasetLabels.wave45).toBe('Wave 4.5 · Stacked (5 tiers)');
    expect(res.datasetLabels.wave4).toBe('Wave 4 · Breakthroughs (5 tiers)');
    expect(res.datasetLabels.v6).toBe('Wave 3.5 Final · solo-v6 AZ (5 tiers)');
    expect(res.datasetLabels.wave35).toBe('Wave 3.5 · Zero-BFS (5 tiers)');
    expect(res.datasetLabels.wave3).toBe('Wave 3 · Unified (5 tiers)');
    expect(res.rulesReport?.modes).toHaveLength(1);
    expect(res.rulesReport?.modes[0]?.upcomingWave3Variations[0]?.name).toBe(
      'wake-trail-no-memory',
    );

    const conv = res.convergenceByArchetype['usurpers-wake'] ?? [];
    expect(conv.map((p) => p.waveKey)).toEqual([
      'phase1',
      'phase2',
      'wave3',
      'wave35',
      'v6',
      'wave4',
      'wave45',
      'wave5',
      'wave55',
      'v7',
    ]);
    expect(conv[0]?.evalFamily).toBe('cpu');
    expect(conv[1]?.evalFamily).toBe('neural');
    expect(getSoloFingerprint([dir])).toContain('rules:');

    // Pure Pareto frontier test: non-dominated vs dominated vs control
    const fakeConfigs = [
      {
        ...res.configs[0]!,
        configId: 'p1',
        label: 'usurpers-wake/a',
        isControl: false,
        score: { ...res.configs[0]!.score, total: 80 },
      },
      {
        ...res.configs[0]!,
        configId: 'p2',
        label: 'usurpers-wake/b',
        isControl: false,
        score: { ...res.configs[0]!.score, total: 85 },
      },
      {
        ...res.configs[0]!,
        configId: 'dom',
        label: 'usurpers-wake/dom',
        isControl: false,
        score: { ...res.configs[0]!.score, total: 78 },
      },
      {
        ...res.configs[0]!,
        configId: 'ctrl',
        label: 'usurpers-wake/ctrl',
        isControl: true,
        score: { ...res.configs[0]!.score, total: 76 },
      },
    ];
    const audMap = {
      'usurpers-wake/a': {
        archetype: 'usurpers-wake',
        variantId: 'usurpers-wake/a',
        unifiedSoloBgg: 7.85,
        quantSoloCqrBgg: 7.85,
        quantCqr80: null,
        unified1PApprovalPct: 84,
        topChoiceSharePct: 22,
        byCohort: {},
      },
      'usurpers-wake/b': {
        archetype: 'usurpers-wake',
        variantId: 'usurpers-wake/b',
        unifiedSoloBgg: 7.75,
        quantSoloCqrBgg: 7.75,
        quantCqr80: null,
        unified1PApprovalPct: 81,
        topChoiceSharePct: 19,
        byCohort: {},
      },
      'usurpers-wake/dom': {
        archetype: 'usurpers-wake',
        variantId: 'usurpers-wake/dom',
        unifiedSoloBgg: 7.7,
        quantSoloCqrBgg: 7.7,
        quantCqr80: null,
        unified1PApprovalPct: 78,
        topChoiceSharePct: 17,
        byCohort: {},
      },
      'usurpers-wake/ctrl': {
        archetype: 'usurpers-wake',
        variantId: 'usurpers-wake/ctrl',
        unifiedSoloBgg: 7.4,
        quantSoloCqrBgg: 7.4,
        quantCqr80: null,
        unified1PApprovalPct: 75,
        topChoiceSharePct: 15,
        byCohort: {},
      },
    };
    const frontier = computeSoloParetoFrontier(fakeConfigs, audMap);
    expect(frontier.yMode).toBe('bgg');
    expect(frontier.frontierLine.map((p) => p.configId)).toEqual(['p1', 'p2']);
    expect(frontier.points.find((p) => p.configId === 'dom')?.isPareto).toBe(false);
    expect(frontier.points.find((p) => p.configId === 'ctrl')?.isPareto).toBe(false);
  });
});
