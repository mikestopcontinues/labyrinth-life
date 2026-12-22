import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { afterEach, describe, expect, it } from 'vitest';
import { DEFAULT_SWEEP_CONFIG } from '~/lib/domain/sweep';
import { selectUiSummaryRecords } from './jointLoader';
import {
  fetchV9SqliteConfigDetails,
  fetchV9SqliteTunerNeighborhood,
  loadV9SqliteSnapshot,
} from './v9SqliteLoader';

function packF32(values: number[]): Uint8Array {
  const f32 = new Float32Array(values);
  return new Uint8Array(f32.buffer.slice(0));
}

function createFixtureDb(dbPath: string) {
  const db = new DatabaseSync(dbPath);
  db.exec(`
    PRAGMA journal_mode = WAL;
    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
    CREATE TABLE configs (
      key TEXT PRIMARY KEY,
      id TEXT NOT NULL,
      label TEXT NOT NULL,
      board TEXT NOT NULL,
      turn_order TEXT NOT NULL,
      hazards TEXT NOT NULL,
      void_rule TEXT NOT NULL,
      hazard_move TEXT NOT NULL,
      luck TEXT NOT NULL,
      sanctuary_slot TEXT NOT NULL,
      sanctuary_mode TEXT NOT NULL,
      know_how_override TEXT NOT NULL,
      command TEXT NOT NULL,
      deck_exhaustion TEXT NOT NULL,
      target_seg TEXT NOT NULL,
      source TEXT NOT NULL,
      coherent INTEGER NOT NULL,
      ok_all INTEGER NOT NULL,
      joint_pareto_std INTEGER NOT NULL,
      avg_n INTEGER NOT NULL,
      eb246 REAL NOT NULL,
      eb5 REAL NOT NULL,
      raw_ai REAL NOT NULL,
      coalition REAL NOT NULL,
      joint_score REAL NOT NULL,
      joint_score_5p REAL NOT NULL,
      loss_pct REAL NOT NULL,
      ded REAL NOT NULL,
      teach_min REAL NOT NULL,
      acq_score REAL NOT NULL,
      batch_seq INTEGER NOT NULL,
      tags_json TEXT NOT NULL,
      axes_json TEXT NOT NULL,
      ai_json TEXT NOT NULL,
      audience_summary_json TEXT NOT NULL,
      bayes_json TEXT NOT NULL,
      detail_json TEXT NOT NULL
    ) STRICT;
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

  const sweepCfg = DEFAULT_SWEEP_CONFIG;
  const featurePlan = {
    version: 1,
    dim: 2,
    mainEnd: 2,
    boards: ['ring-radius3'],
    turns: [],
    hazards: [],
    voids: [],
    hmoves: [],
    lucks: [],
    sks: [],
    cmds: [],
    decks: [],
    ladders: [],
    useContTarget: false,
    contTargetCenter: 18.6,
    contTargetScale: 4.0,
    interactions: [],
  };

  const insertMeta = db.prepare('INSERT INTO meta (key, value) VALUES (?, ?)');
  insertMeta.run('publishSeq', '1');
  insertMeta.run('schemaVersion', '3');
  insertMeta.run('epoch', 'v9-bayesian');
  insertMeta.run('model', 'alphazero-generalist-v9.laz');
  insertMeta.run('generatedAt', '2026-12-22T01:00:00.000Z');
  insertMeta.run('totalCartesianConfigs', '15552');
  insertMeta.run('standardPlayCoherentPassing', '100');
  insertMeta.run('activeSweepConfigJson', JSON.stringify(sweepCfg));
  insertMeta.run('featurePlanJson', JSON.stringify(featurePlan));
  insertMeta.run('cohortIdsJson', JSON.stringify(['C1', 'C2']));
  insertMeta.run('bggGradByPJson', JSON.stringify({}));

  const key =
    'open|choice|physical-only|auto-replace|ricochet|draw2-keep3|deviance|perim-inhab|canon5|remove-only||0-to-2p24-3p20-4p18-5p16-6p15';
  const axes = {
    board: 'open',
    turn_order: 'choice',
    hazards: 'physical-only',
    void_rule: 'auto-replace',
    hazard_move: 'ricochet',
    luck: 'draw2-keep3',
    sanctuary_slot: 'deviance',
    sanctuary_mode: 'perim-inhab',
    command: 'canon5',
    rules_weight: 5,
    know_how_override: 'remove-only',
    target_offset: 0,
  };
  const ai = {
    raw: 84,
    raw246: 83,
    eb246: 83,
    eb5: 84,
    se: 1.1,
    avgN: 40,
    skill: 72,
    pacing: 95,
    arc: 80,
    fairness: 85,
    turns: 35,
    p95: 55,
    sdPct: 1,
    lossPct: 10,
    ded: 0,
    vl: 0.3,
  };
  const aud = {
    coalition: 7.8,
    bggNorm100: 96,
    coreBgg: 8.0,
    addrBgg: 7.7,
    buyerBgg: 7.6,
    churnPct: 1.2,
    strategy24p: 7.4,
    social46p: 7.2,
    lossAversion: 0.05,
    teachMin: 6.1,
    weight: 2.15,
    playTimeMin: 26,
    sweetMaxP: 5,
    bestAt: 'Best: 3P/4P',
    paretoAudience: true,
  };
  const bayes = {
    source: 'measured',
    joint5Mean: 89.4,
    joint5Sd: 0.6,
    joint5Ci90: [88.4, 90.4],
    joint5Ci95: [88.2, 90.6],
    bggCi90: [7.7, 7.9],
    pGatePass: 1,
    pPareto: 0.9,
    pTopK: 0.95,
    acquisitionScore: 2.0,
    acquisitionBucket: 'lucb',
    minCellN: 20,
    maxCellN: 60,
    totalGames: 200,
  };
  const detail = {
    cells: [
      {
        p: 2,
        t: 24,
        n: 40,
        pm: 82,
        sk: 70,
        pc: 95,
        ar: 80,
        fr: 85,
        tr: 34,
        p95: 50,
        sd: 0,
        ls: 10,
        vl: 0.2,
        de: 0,
        ok: true,
      },
    ],
    cohorts: [{ id: 'C1', bgg: 8.1, churn: 1.1 }],
    poll: [{ p: 2, min: 22, waitSec: 30, best: 30, rec: 60, notRec: 10, verdict: 'recommended' }],
    frictions: [],
  };

  db.prepare(
    `INSERT INTO configs VALUES (
      ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
      ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
      ?, ?, ?, ?, ?, ?
    )`,
  ).run(
    key,
    'v9-fixture-1',
    'Open · choice · fixture',
    'open',
    'choice',
    'physical-only',
    'auto-replace',
    'ricochet',
    'draw2-keep3',
    'deviance',
    'perim-inhab',
    'remove-only',
    'canon5',
    'reshuffle',
    '0-to-2p24-3p20-4p18-5p16-6p15',
    'measured',
    1,
    1,
    1,
    40,
    83,
    84,
    84,
    7.8,
    88.85,
    89.4,
    10,
    0,
    6.1,
    2.0,
    1,
    JSON.stringify(['v9']),
    JSON.stringify(axes),
    JSON.stringify(ai),
    JSON.stringify(aud),
    JSON.stringify(bayes),
    JSON.stringify(detail),
  );

  const insertSurr = db.prepare(
    'INSERT INTO surrogate_models (players, metric, dim, n_obs, tau2, grand_mean, beta_f32, cov_upper_f32) VALUES (?, ?, ?, ?, ?, ?, ?, ?)',
  );
  insertSurr.run(0, 'aud:coalition', 2, 10, 0.09, 7.6, packF32([7.6, 0.1]), null);
  for (const p of [2, 3, 4, 5, 6]) {
    insertSurr.run(p, 'turns', 2, 10, 4.0, 36.0, packF32([36.0, 1.5]), packF32([0.2, 0, 0.2]));
  }

  return { db, key };
}

describe('v9SqliteLoader (WAL reader + on-demand neighborhood)', () => {
  const tempDirs: string[] = [];

  afterEach(() => {
    for (const d of tempDirs.splice(0)) {
      rmSync(d, { recursive: true, force: true });
    }
  });

  it('reads WAL snapshots, invalidates on publishSeq bump, and synthesizes unmaterialized 1-edit neighbors', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'lllab-v9-sqlite-'));
    tempDirs.push(dir);
    const dbPath = path.join(dir, 'v9-sweep.sqlite');
    const { db: writer, key } = createFixtureDb(dbPath);

    try {
      const snap1 = loadV9SqliteSnapshot(dbPath);
      expect(snap1).not.toBeNull();
      expect(snap1!.publishSeq).toBe('1');
      expect(snap1!.dataset.totalConfigs).toBe(15552);
      expect(snap1!.summaryRecords).toHaveLength(1);
      expect(snap1!.surrogateCtx).not.toBeNull();

      // Re-reading with same publishSeq returns cached snapshot reference
      const snap1Cached = loadV9SqliteSnapshot(dbPath);
      expect(snap1Cached).toBe(snap1);

      // Live WAL commit bumps publishSeq while reader stays open
      writer.prepare(`UPDATE meta SET value = '2' WHERE key = 'publishSeq'`).run();
      writer.prepare(`UPDATE meta SET value = '42000' WHERE key = 'totalCartesianConfigs'`).run();

      const snap2 = loadV9SqliteSnapshot(dbPath);
      expect(snap2).not.toBeNull();
      expect(snap2!.publishSeq).toBe('2');
      expect(snap2!.dataset.totalConfigs).toBe(42000);

      // Materialized detail fetch reads detail_json; unmaterialized key synthesizes on demand
      const unmaterializedKey =
        'open|move-first|canonical|auto-replace|ricochet|draw2-keep3|deviance|perim-inhab|pos5|remove-only||0-to-2p24-3p20-4p18-5p16-6p15';
      const details = fetchV9SqliteConfigDetails([key, unmaterializedKey], dbPath);
      expect(details[key]?.cells).toHaveLength(1);
      expect(details[unmaterializedKey]?.cells).toHaveLength(5);
      expect(details[unmaterializedKey]?.cohorts).toHaveLength(2);

      // Neighborhood fetch returns both materialized focus and synthesized 1-edit neighbors
      const hood = fetchV9SqliteTunerNeighborhood([key], dbPath);
      expect(hood.records.length).toBeGreaterThan(5);
      expect(hood.records.some((r) => r.key === key && r.bayes?.source === 'measured')).toBe(true);
      expect(hood.records.some((r) => r.key !== key && r.bayes?.source === 'surrogate')).toBe(true);
      expect(hood.details[key]?.cells).toHaveLength(1);
    } finally {
      writer.close();
    }
  });

  it('bounds client summary records while preserving pinned keys, Pareto entries, and every board', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'lllab-v9-select-'));
    tempDirs.push(dir);
    const dbPath = path.join(dir, 'v9-sweep.sqlite');
    const { db: writer } = createFixtureDb(dbPath);
    try {
      const snap = loadV9SqliteSnapshot(dbPath)!;
      const base = snap.summaryRecords[0]!;
      const boards = ['open', 'pm18', 'pm9', 'pm0'] as const;
      const many = Array.from({ length: 4_000 }, (_, i) => ({
        ...base,
        key: `k-${i}`,
        id: `id-${i}`,
        axes: { ...base.axes, board: boards[i % boards.length]! },
        coherent: i % 5 !== 0,
        okAll: i % 3 !== 0,
        jointParetoStd: i < 12,
      }));
      const pinned = new Set(['k-3999', 'k-2500']);
      const selected = selectUiSummaryRecords(many, pinned, 1_500);
      expect(selected).toHaveLength(1_500);
      const keySet = new Set(selected.map((r) => r.key));
      expect(keySet.has('k-3999')).toBe(true);
      expect(keySet.has('k-2500')).toBe(true);
      for (let i = 0; i < 12; i++) {
        expect(keySet.has(`k-${i}`)).toBe(true);
      }
      for (const b of boards) {
        expect(selected.filter((r) => r.axes.board === b).length).toBeGreaterThanOrEqual(80);
      }
    } finally {
      writer.close();
    }
  });
});
