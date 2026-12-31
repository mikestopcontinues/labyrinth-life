import { DatabaseSync } from 'node:sqlite';
import { DEFAULT_SWEEP_CONFIG } from '../src/lib/domain/sweep';
import { FIXTURE_CONFIGS, FIXTURE_KEYS, SURROGATE_METRICS } from './mpFixtureData';

function packF32(values: readonly number[]): Uint8Array {
  const f32 = new Float32Array(values);
  return new Uint8Array(f32.buffer.slice(0));
}

export function buildFixtureSqlite(dbPath: string): void {
  const db = new DatabaseSync(dbPath);
  db.exec(`
    PRAGMA journal_mode = WAL;
    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
    CREATE TABLE configs (
      key                   TEXT PRIMARY KEY,
      id                    TEXT NOT NULL,
      label                 TEXT NOT NULL,
      board                 TEXT NOT NULL,
      hazard_move           TEXT NOT NULL,
      fresh_hex             TEXT NOT NULL,
      goal_swap             TEXT NOT NULL,
      sanctuary_slot        TEXT NOT NULL,
      sanctuary_mode        TEXT NOT NULL,
      luck                  TEXT NOT NULL,
      philosophy_mode       TEXT NOT NULL,
      command               TEXT NOT NULL,
      stealth_mode          TEXT NOT NULL,
      charm_mode            TEXT NOT NULL,
      chapters_mode         TEXT NOT NULL,
      side_hustle_mode      TEXT NOT NULL,
      greed_reinvention     TEXT NOT NULL,
      target_seg            TEXT NOT NULL,
      source                TEXT NOT NULL,
      coherent              INTEGER NOT NULL,
      ok_all                INTEGER NOT NULL,
      joint_pareto_std      INTEGER NOT NULL,
      avg_n                 INTEGER NOT NULL,
      eb246                 REAL NOT NULL,
      eb5                   REAL NOT NULL,
      raw_ai                REAL NOT NULL,
      coalition             REAL NOT NULL,
      joint_score           REAL NOT NULL,
      joint_score_5p        REAL NOT NULL,
      loss_pct              REAL NOT NULL,
      ded                   REAL NOT NULL,
      teach_min             REAL NOT NULL,
      acq_score             REAL NOT NULL,
      batch_seq             INTEGER NOT NULL,
      tags_json             TEXT NOT NULL,
      axes_json             TEXT NOT NULL,
      ai_json               TEXT NOT NULL,
      audience_summary_json TEXT NOT NULL,
      bayes_json            TEXT NOT NULL,
      detail_json           TEXT NOT NULL
    ) STRICT;
    CREATE TABLE target_curves (
      config_key TEXT NOT NULL,
      players    INTEGER NOT NULL,
      target     INTEGER NOT NULL,
      n          INTEGER NOT NULL,
      is_opt     INTEGER NOT NULL,
      pm         REAL NOT NULL,
      se         REAL NOT NULL,
      ci90_lo    REAL NOT NULL,
      ci90_hi    REAL NOT NULL,
      turns      REAL NOT NULL,
      p95        REAL NOT NULL,
      sd_pct     REAL NOT NULL,
      skill      REAL NOT NULL,
      pacing     REAL NOT NULL,
      arc        REAL NOT NULL,
      fairness   REAL NOT NULL,
      loss_pct   REAL NOT NULL,
      p_ok       REAL NOT NULL,
      bgg_delta  REAL NOT NULL,
      joint_p    REAL NOT NULL,
      PRIMARY KEY (config_key, players, target)
    ) WITHOUT ROWID, STRICT;
    CREATE TABLE surrogate_models (
      players INTEGER NOT NULL,
      metric TEXT NOT NULL,
      dim INTEGER NOT NULL,
      n_obs INTEGER NOT NULL,
      tau2 REAL NOT NULL,
      grand_mean REAL NOT NULL,
      beta_f32 BLOB NOT NULL,
      cov_upper_f32 BLOB,
      PRIMARY KEY (players, metric)
    ) STRICT;
  `);

  const nowIso = '2026-12-31T08:00:00.000Z';
  const featurePlan = {
    version: 2,
    dim: 4,
    mainEnd: 4,
    boards: ['pm18'],
    hmoves: [],
    freshHexes: [],
    goalSwaps: [],
    lucks: [],
    philosophies: [],
    sks: [],
    cmds: [],
    stealthModes: [],
    charmModes: [],
    chaptersModes: [],
    sideHustleModes: [],
    greedReinventions: [],
    useContTarget: true,
    contTargetCenter: 22.0,
    contTargetScale: 6.0,
    targetMin: 10,
    targetMax: 34,
    targetRbfKnots: [],
    targetRbfLengthScale: 5.0,
    targetRbfInZSpace: false,
    interactions: [],
    targetSlopeInteractions: [],
  };

  const bayesianRun = {
    status: 'running',
    iteration: 42,
    activeGridSize: 2_958_336,
    measuredConfigs: FIXTURE_CONFIGS.length,
    totalGames: 48200,
    totalLeaves: 92000000,
    throughputEvalsPerSec: 84200,
    paretoHypervolume: 512.4,
    paretoFrontierCount: 6,
    topJoint5: 91.75,
    topJoint5Ci90: [90.2, 92.8],
    topConfigKey: FIXTURE_KEYS.globalBest,
    acquisitionMix: { lucbFrac: 0.75, coverageFrac: 0.25 },
    updatedAt: nowIso,
  };

  const insertMeta = db.prepare('INSERT INTO meta (key, value) VALUES (?, ?)');
  insertMeta.run('publishSeq', '42');
  insertMeta.run('schemaVersion', '4');
  insertMeta.run('epoch', 'mp-bayesian');
  insertMeta.run('model', 'alphazero-generalist-v13.llnn');
  insertMeta.run('generatedAt', nowIso);
  insertMeta.run('totalCartesianConfigs', '2958336');
  insertMeta.run('standardPlayCoherentPassing', String(FIXTURE_CONFIGS.length));
  insertMeta.run('bayesianRunJson', JSON.stringify(bayesianRun));
  insertMeta.run('activeSweepConfigJson', JSON.stringify(DEFAULT_SWEEP_CONFIG));
  insertMeta.run('featurePlanJson', JSON.stringify(featurePlan));
  insertMeta.run('cohortIdsJson', JSON.stringify(['C1', 'C2', 'C3', 'C4', 'C5', 'C6']));
  insertMeta.run('bggGradByPJson', JSON.stringify({}));

  const insertConfig = db.prepare(`
    INSERT INTO configs (
      key, id, label, board, hazard_move, fresh_hex, goal_swap,
      sanctuary_slot, sanctuary_mode, luck, philosophy_mode,
      command, stealth_mode, charm_mode, chapters_mode,
      side_hustle_mode, greed_reinvention, target_seg,
      source, coherent, ok_all, joint_pareto_std, avg_n,
      eb246, eb5, raw_ai, coalition, joint_score, joint_score_5p,
      loss_pct, ded, teach_min, acq_score, batch_seq,
      tags_json, axes_json, ai_json, audience_summary_json, bayes_json, detail_json
    ) VALUES (
      ?, ?, ?, ?, ?, ?, ?,
      ?, ?, ?, ?,
      ?, ?, ?, ?,
      ?, ?, ?,
      ?, ?, ?, ?, ?,
      ?, ?, ?, ?, ?, ?,
      ?, ?, ?, ?, ?,
      ?, ?, ?, ?, ?, ?
    )
  `);

  const insertCurve = db.prepare(`
    INSERT INTO target_curves (
      config_key, players, target, n, is_opt, pm, se, ci90_lo, ci90_hi,
      turns, p95, sd_pct, skill, pacing, arc, fairness, loss_pct, p_ok, bgg_delta, joint_p
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
  `);

  for (const cfg of FIXTURE_CONFIGS) {
    const axes = {
      board: cfg.board,
      hazard_move: cfg.hazardMove,
      fresh_hex: cfg.freshHex,
      goal_swap: cfg.goalSwap,
      sanctuary_slot: cfg.sanctuarySlot,
      sanctuary_mode: cfg.sanctuaryMode,
      luck: cfg.luck,
      philosophy_mode: cfg.philosophyMode,
      command: cfg.command,
      stealth_mode: cfg.stealthMode,
      charm_mode: cfg.charmMode,
      chapters_mode: cfg.chaptersMode,
      side_hustle_mode: cfg.sideHustleMode,
      greed_reinvention: cfg.greedReinvention,
      rules_weight: cfg.rulesWeight,
    };

    const targetOpt = {
      optimal: [
        cfg.optimalTargets[0],
        cfg.optimalTargets[1],
        cfg.optimalTargets[2],
        cfg.optimalTargets[3],
        cfg.optimalTargets[3],
      ],
      monotonic: [
        cfg.optimalTargets[0],
        cfg.optimalTargets[1],
        cfg.optimalTargets[2],
        cfg.optimalTargets[3],
        cfg.optimalTargets[3],
      ],
      atBounds: [false, false, false, false, false],
      range: [10, 34],
    };

    const ai = {
      raw: cfg.rawAi,
      raw246: cfg.eb246,
      eb246: cfg.eb246,
      eb5: cfg.eb5,
      se: 1.4,
      ci90Lo: cfg.eb5 - 2.2,
      ci90Hi: cfg.eb5 + 2.2,
      pGatePass: 0.96,
      avgN: cfg.avgN,
      skill: cfg.skill ?? 78.4,
      pacing: 91.2,
      arc: cfg.arc ?? 83.5,
      fairness: cfg.fairness ?? 86.1,
      turns: 38.4,
      p95: 50,
      sdPct: 0.8,
      lossPct: cfg.lossPct ?? 9.4,
      ded: cfg.ded ?? 0.04,
      vl: 0.15,
    };

    const audienceSummary = {
      coalition: cfg.coalition,
      bggNorm100: Number(((cfg.coalition - 3.0) * 20).toFixed(2)),
      coreBgg: Number((cfg.coalition + 0.14).toFixed(3)),
      addrBgg: Number((cfg.coalition - 0.05).toFixed(3)),
      buyerBgg: Number((cfg.coalition - 0.12).toFixed(3)),
      churnPct: 1.4,
      strategy24p: Number((cfg.coalition - 0.1).toFixed(3)),
      social46p: Number((cfg.coalition - 0.18).toFixed(3)),
      lossAversion: 0.06,
      teachMin: cfg.teachMin ?? 5.4,
      weight: 2.15,
      playTimeMin: 34,
      sweetMaxP: 5,
      bestAt: 'Best: 3P/4P',
      paretoAudience: cfg.pareto,
    };

    const bayes = {
      source: 'measured',
      joint5Mean: cfg.jointScore5p,
      joint5Sd: 0.72,
      joint5Ci90: [cfg.jointScore5p - 1.2, cfg.jointScore5p + 1.2],
      joint5Ci95: [cfg.jointScore5p - 1.4, cfg.jointScore5p + 1.4],
      bggCi90: [cfg.coalition - 0.09, cfg.coalition + 0.09],
      pGatePass: 0.96,
      pPareto: cfg.pareto ? 0.72 : 0.18,
      pTopK: cfg.pareto ? 0.64 : 0.11,
      acquisitionScore: 0.85,
      acquisitionBucket: cfg.pareto ? 'lucb' : 'coverage',
      nextTargetP: 2,
      minCellN: cfg.avgN,
      maxCellN: cfg.avgN,
      totalGames: cfg.avgN * 4,
      targetOpt,
    };

    const players = [2, 3, 4, 5] as const;
    const cells = players.map((p, idx) => ({
      p,
      t: cfg.optimalTargets[idx] ?? 20,
      n: cfg.avgN,
      pm: Number((cfg.eb5 - idx * 0.4).toFixed(2)),
      sk: 78.4,
      pc: 91.2,
      ar: 83.5,
      fr: 86.1,
      tr: Number((34 + idx * 3.1).toFixed(1)),
      p95: 44 + idx * 4,
      sd: 0.8,
      ls: 9.4,
      vl: 0.15,
      de: 0.04,
      ok: true,
    }));

    const detail = {
      cells,
      cohorts: [
        { id: 'C1', bgg: Number((cfg.coalition + 0.18).toFixed(2)), churn: 1.0 },
        { id: 'C2', bgg: Number((cfg.coalition + 0.06).toFixed(2)), churn: 1.2 },
        { id: 'C3', bgg: Number((cfg.coalition - 0.04).toFixed(2)), churn: 1.5 },
        { id: 'C4', bgg: Number((cfg.coalition - 0.09).toFixed(2)), churn: 1.6 },
        { id: 'C5', bgg: Number((cfg.coalition - 0.16).toFixed(2)), churn: 1.9 },
        { id: 'C6', bgg: Number((cfg.coalition - 0.28).toFixed(2)), churn: 2.3 },
      ],
      poll: players.map((p, idx) => ({
        p,
        min: 28 + idx * 4,
        waitSec: 25 + idx * 18,
        best: p === 3 || p === 4 ? 46 : 30,
        rec: 45,
        notRec: 10,
        verdict: p === 3 || p === 4 ? 'best' : 'recommended',
      })),
      frictions: [],
      targetOpt,
    };

    insertConfig.run(
      cfg.key,
      cfg.id,
      cfg.label,
      cfg.board,
      cfg.hazardMove,
      cfg.freshHex,
      cfg.goalSwap,
      cfg.sanctuarySlot,
      cfg.sanctuaryMode,
      cfg.luck,
      cfg.philosophyMode,
      cfg.command,
      cfg.stealthMode,
      cfg.charmMode,
      cfg.chaptersMode,
      cfg.sideHustleMode,
      cfg.greedReinvention,
      'opt',
      'measured',
      1,
      1,
      cfg.pareto ? 1 : 0,
      cfg.avgN,
      cfg.eb246,
      cfg.eb5,
      cfg.rawAi,
      cfg.coalition,
      cfg.jointScore,
      cfg.jointScore5p,
      9.4,
      0.04,
      5.4,
      0.85,
      42,
      JSON.stringify(cfg.tags),
      JSON.stringify(axes),
      JSON.stringify(ai),
      JSON.stringify(audienceSummary),
      JSON.stringify(bayes),
      JSON.stringify(detail),
    );

    for (let pIdx = 0; pIdx < players.length; pIdx++) {
      const p = players[pIdx] ?? 2;
      const tOpt = cfg.optimalTargets[pIdx] ?? 20;
      for (let dt = -4; dt <= 4; dt += 2) {
        const t = tOpt + dt;
        const isOpt = dt === 0 ? 1 : 0;
        const pm = Number((cfg.eb5 - Math.abs(dt) * 0.9 - pIdx * 0.3).toFixed(2));
        const n = isOpt ? cfg.avgN : 0;
        const se = isOpt ? 1.8 : 4.2;
        const bggDelta = Number((-Math.abs(dt) * 0.012).toFixed(4));
        const jointP = Number(
          (0.55 * pm + 0.45 * ((cfg.coalition + bggDelta - 3.0) * 20)).toFixed(2),
        );
        insertCurve.run(
          cfg.key,
          p,
          t,
          n,
          isOpt,
          pm,
          se,
          Number((pm - 1.645 * se).toFixed(2)),
          Number((pm + 1.645 * se).toFixed(2)),
          Number((34 + pIdx * 3 + dt * 1.1).toFixed(1)),
          46 + pIdx * 4 + dt,
          0.9,
          78.4,
          91.2,
          83.5,
          86.1,
          9.4,
          0.95,
          bggDelta,
          jointP,
        );
      }
    }
  }

  const insertSurrogate = db.prepare(`
    INSERT INTO surrogate_models (players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32)
    VALUES (?, ?, ?, ?, ?, ?, ?, ?)
  `);
  const dim = featurePlan.dim;
  const zeroBeta = packF32(Array.from({ length: dim }, () => 0));
  const upperLen = (dim * (dim + 1)) / 2;
  const diagCov: number[] = [];
  for (let r = 0; r < dim; r++) {
    for (let c = r; c < dim; c++) {
      diagCov.push(r === c ? 0.05 : 0);
    }
  }
  const covBlob = packF32(diagCov.slice(0, upperLen));
  for (const p of [2, 3, 4, 5]) {
    for (const m of SURROGATE_METRICS) {
      insertSurrogate.run(p, m.metric, dim, 120, m.tau2, m.grandMean, zeroBeta, covBlob);
    }
  }

  db.close();
}
