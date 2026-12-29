import { existsSync, mkdirSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { fileURLToPath } from 'node:url';
import { DEFAULT_SWEEP_CONFIG } from '../src/lib/domain/sweep';
import { ensureSyntheticAudienceFixtures } from './audienceFixtures';

const e2eDir = path.dirname(fileURLToPath(import.meta.url));
export const E2E_APP_DIR = path.resolve(e2eDir, '..');
export const E2E_DATA_DIR = path.join(E2E_APP_DIR, '.e2e-data');
const REPO_AUDIENCE_DIR = path.resolve(E2E_APP_DIR, '../../data/audience');

function resolveFixtureAudienceSourceDir(): string {
  const configuredRoot =
    process.env.LABLIFE_DATA_DIR?.trim() ||
    process.env.LLLAB_DATA_DIR?.trim() ||
    path.join(os.homedir(), '.local', 'share', 'lablife');
  const candidate = path.join(path.resolve(configuredRoot), 'audience');
  return existsSync(candidate) ? candidate : REPO_AUDIENCE_DIR;
}

const REAL_AUDIENCE_DIR = resolveFixtureAudienceSourceDir();

const MUTABLE_USER_FILES = new Set([
  'human-role-ratings.json',
  'human-role-ratings.bak.json',
  'user-role-selections-live.json',
  'user-role-selections-live.bak.json',
  'lllab-jobs.sqlite',
  'lllab-jobs.sqlite-wal',
  'lllab-jobs.sqlite-shm',
]);

interface FixtureConfigSpec {
  readonly key: string;
  readonly id: string;
  readonly label: string;
  readonly tags: readonly string[];
  readonly board: string;
  readonly turnOrder: string;
  readonly hazards: string;
  readonly voidRule: string;
  readonly hazardMove: string;
  readonly luck: string;
  readonly sanctuarySlot: string;
  readonly sanctuaryMode: string;
  readonly command: string;
  readonly knowHowOverride: string;
  readonly deckExhaustion: string;
  readonly moveSteps: string;
  readonly powerUse: string;
  readonly freshHex: string;
  readonly goalSwap: string;
  readonly marketMode?: string;
  readonly chaptersMode?: string;
  readonly sideHustleMode?: string;
  readonly greedReinvention?: string;
  readonly lastLapFinale?: string;
  readonly midStridePlay?: string;
  readonly creativityMode?: string;
  readonly faithMode?: string;
  readonly twoPlayerMode?: string;
  readonly rulesWeight: number;
  readonly eb246: number;
  readonly eb5: number;
  readonly rawAi: number;
  readonly coalition: number;
  readonly jointScore: number;
  readonly jointScore5p: number;
  readonly avgN: number;
  readonly pareto: boolean;
  readonly optimalTargets: readonly [number, number, number, number, number];
  readonly lossPct?: number;
  readonly ded?: number;
  readonly teachMin?: number;
  readonly skill?: number;
  readonly arc?: number;
  readonly fairness?: number;
}

const WAVE_TAIL = 'blind-deck|off|off|off|off|off|board-only|own-goal-only|standard|opt';
const WAVE_B_TAIL =
  'open-3|three-act-33-66|luck-only|on|on|on|board-or-market|own-goal-only|twin-explorers-sum|opt';

export const FIXTURE_SOLO_CONFIG_IDS = {
  usurper: 'solo-e2e-usurper',
  thieves: 'solo-e2e-thieves',
} as const;

export const FIXTURE_KEYS = {
  globalBest: `open|choice|physical-only|optional-swap|ricochet|draw3-keep3|none|none|hijack3|remove-only||5|optional|once-per-turn|crossroads3|${WAVE_TAIL}`,
  bestAi: `pm18|play-then-move|physical-only|auto-replace|stop|top-deck-power|none|none|canon3|remove-only|no-reshuffle-sd|5|optional|once-per-turn|blind-top|${WAVE_TAIL}`,
  bestBgg: `pm9|choice|physical-only|optional-swap|stop|draw2-keep3|know-how|self-and-perim|canon3|||5|mandatory|off|draw2-pick1|${WAVE_B_TAIL}`,
  neighborMoveFirst: `open|move-first|physical-only|optional-swap|ricochet|draw3-keep3|none|none|hijack3|remove-only||5|optional|once-per-turn|crossroads3|${WAVE_TAIL}`,
  neighborPowerMandatory: `open|choice|physical-only|optional-swap|ricochet|draw3-keep3|none|none|hijack3|remove-only||5|mandatory|once-per-turn|crossroads3|${WAVE_TAIL}`,
  neighborStopHit: `open|choice|physical-only|optional-swap|stop|draw3-keep3|none|none|hijack3|remove-only||5|optional|once-per-turn|crossroads3|${WAVE_TAIL}`,
  pm9Secondary: `pm9|choice|physical-only|optional-swap|ricochet|draw3-keep3|none|none|hijack3|remove-only||5|mandatory|off|blind-top|${WAVE_TAIL}`,
  highSampleOpen: `open|choice|physical-only|optional-swap|ricochet|draw2-keep3|none|none|hijack3|remove-only||5|optional|once-per-turn|crossroads3|${WAVE_TAIL}`,
  unmeasuredV10: `pm18|play-then-move|all-three|optional-swap|ricochet|top-deck-power|none|none|hijack3|remove-only||5|optional|exclude-turn-start|crossroads3|${WAVE_TAIL}`,
} as const;

const FIXTURE_CONFIGS: readonly FixtureConfigSpec[] = [
  {
    key: FIXTURE_KEYS.globalBest,
    id: 'e2e-open-best',
    label: 'Open · choice · physical-only · optional-swap · hijack3 · T* 34/28/24/21/19',
    tags: ['v9', 'W3'],
    board: 'open',
    turnOrder: 'choice',
    hazards: 'physical-only',
    voidRule: 'optional-swap',
    hazardMove: 'ricochet',
    luck: 'draw3-keep3',
    sanctuarySlot: 'none',
    sanctuaryMode: 'none',
    command: 'hijack3',
    knowHowOverride: 'remove-only',
    deckExhaustion: '',
    moveSteps: '5',
    powerUse: 'optional',
    freshHex: 'once-per-turn',
    goalSwap: 'crossroads3',
    rulesWeight: 6,
    eb246: 88.8,
    eb5: 89.6,
    rawAi: 89.8,
    coalition: 7.72,
    jointScore: 91.1,
    jointScore5p: 91.75,
    avgN: 8,
    pareto: true,
    optimalTargets: [34, 28, 24, 21, 19],
    lossPct: 5.5,
    ded: 0.02,
    teachMin: 4.8,
    skill: 84.0,
    arc: 88.0,
    fairness: 91.0,
  },
  {
    key: FIXTURE_KEYS.bestAi,
    id: 'e2e-pm18-ai',
    label: 'PM18 · play-then-move · physical-only · auto-replace · canon3 · T* 32/26/22/20/18',
    tags: ['v9'],
    board: 'pm18',
    turnOrder: 'play-then-move',
    hazards: 'physical-only',
    voidRule: 'auto-replace',
    hazardMove: 'stop',
    luck: 'top-deck-power',
    sanctuarySlot: 'none',
    sanctuaryMode: 'none',
    command: 'canon3',
    knowHowOverride: 'remove-only',
    deckExhaustion: 'no-reshuffle-sd',
    moveSteps: '5',
    powerUse: 'optional',
    freshHex: 'once-per-turn',
    goalSwap: 'blind-top',
    rulesWeight: 5,
    eb246: 90.4,
    eb5: 90.1,
    rawAi: 90.8,
    coalition: 7.56,
    jointScore: 90.7,
    jointScore5p: 90.6,
    avgN: 24,
    pareto: true,
    optimalTargets: [32, 26, 22, 20, 18],
    lossPct: 19.5,
    ded: 0.55,
    teachMin: 7.6,
    skill: 72.0,
    arc: 74.0,
    fairness: 78.0,
  },
  {
    key: FIXTURE_KEYS.bestBgg,
    id: 'e2e-pm9-bgg',
    label: 'PM9 · choice · physical-only · optional-swap · canon3 · T* 28/24/21/18/16',
    tags: ['v9'],
    board: 'pm9',
    turnOrder: 'choice',
    hazards: 'physical-only',
    voidRule: 'optional-swap',
    hazardMove: 'stop',
    luck: 'draw2-keep3',
    sanctuarySlot: 'know-how',
    sanctuaryMode: 'self-and-perim',
    command: 'canon3',
    knowHowOverride: '',
    deckExhaustion: '',
    moveSteps: '5',
    powerUse: 'mandatory',
    freshHex: 'off',
    goalSwap: 'draw2-pick1',
    marketMode: 'open-3',
    chaptersMode: 'three-act-33-66',
    sideHustleMode: 'luck-only',
    greedReinvention: 'on',
    lastLapFinale: 'on',
    midStridePlay: 'on',
    creativityMode: 'board-or-market',
    faithMode: 'own-goal-only',
    twoPlayerMode: 'twin-explorers-sum',
    rulesWeight: 4,
    eb246: 83.2,
    eb5: 84.1,
    rawAi: 84.0,
    coalition: 7.82,
    jointScore: 88.9,
    jointScore5p: 89.6,
    avgN: 36,
    pareto: true,
    optimalTargets: [28, 24, 21, 18, 16],
    lossPct: 4.5,
    ded: 0.0,
    teachMin: 4.1,
    skill: 86.0,
    arc: 91.0,
    fairness: 94.0,
  },
  {
    key: FIXTURE_KEYS.neighborMoveFirst,
    id: 'e2e-open-mf',
    label: 'Open · move-first · physical-only · optional-swap · hijack3 · T* 32/26/22/20/18',
    tags: ['v9'],
    board: 'open',
    turnOrder: 'move-first',
    hazards: 'physical-only',
    voidRule: 'optional-swap',
    hazardMove: 'ricochet',
    luck: 'draw3-keep3',
    sanctuarySlot: 'none',
    sanctuaryMode: 'none',
    command: 'hijack3',
    knowHowOverride: 'remove-only',
    deckExhaustion: '',
    moveSteps: '5',
    powerUse: 'optional',
    freshHex: 'once-per-turn',
    goalSwap: 'crossroads3',
    rulesWeight: 5,
    eb246: 85.1,
    eb5: 85.6,
    rawAi: 86.0,
    coalition: 7.64,
    jointScore: 88.6,
    jointScore5p: 89.0,
    avgN: 12,
    pareto: false,
    optimalTargets: [32, 26, 22, 20, 18],
  },
  {
    key: FIXTURE_KEYS.neighborPowerMandatory,
    id: 'e2e-open-pow-mand',
    label: 'Open · choice · physical-only · optional-swap · mandatory power · T* 34/28/24/21/19',
    tags: ['v9'],
    board: 'open',
    turnOrder: 'choice',
    hazards: 'physical-only',
    voidRule: 'optional-swap',
    hazardMove: 'ricochet',
    luck: 'draw3-keep3',
    sanctuarySlot: 'none',
    sanctuaryMode: 'none',
    command: 'hijack3',
    knowHowOverride: 'remove-only',
    deckExhaustion: '',
    moveSteps: '5',
    powerUse: 'mandatory',
    freshHex: 'once-per-turn',
    goalSwap: 'crossroads3',
    rulesWeight: 5,
    eb246: 87.2,
    eb5: 87.8,
    rawAi: 88.1,
    coalition: 7.68,
    jointScore: 90.1,
    jointScore5p: 90.5,
    avgN: 12,
    pareto: false,
    optimalTargets: [34, 28, 24, 21, 19],
  },
  {
    key: FIXTURE_KEYS.neighborStopHit,
    id: 'e2e-open-stop',
    label: 'Open · choice · physical-only · optional-swap · stop · T* 33/27/23/20/18',
    tags: ['v9'],
    board: 'open',
    turnOrder: 'choice',
    hazards: 'physical-only',
    voidRule: 'optional-swap',
    hazardMove: 'stop',
    luck: 'draw3-keep3',
    sanctuarySlot: 'none',
    sanctuaryMode: 'none',
    command: 'hijack3',
    knowHowOverride: 'remove-only',
    deckExhaustion: '',
    moveSteps: '5',
    powerUse: 'optional',
    freshHex: 'once-per-turn',
    goalSwap: 'crossroads3',
    rulesWeight: 5,
    eb246: 86.4,
    eb5: 86.9,
    rawAi: 87.0,
    coalition: 7.75,
    jointScore: 90.3,
    jointScore5p: 90.7,
    avgN: 24,
    pareto: true,
    optimalTargets: [33, 27, 23, 20, 18],
  },
  {
    key: FIXTURE_KEYS.pm9Secondary,
    id: 'e2e-pm9-sec',
    label: 'PM9 · choice · physical-only · optional-swap · hijack3 · T* 26/22/19/17/15',
    tags: ['v9'],
    board: 'pm9',
    turnOrder: 'choice',
    hazards: 'physical-only',
    voidRule: 'optional-swap',
    hazardMove: 'ricochet',
    luck: 'draw3-keep3',
    sanctuarySlot: 'none',
    sanctuaryMode: 'none',
    command: 'hijack3',
    knowHowOverride: 'remove-only',
    deckExhaustion: '',
    moveSteps: '5',
    powerUse: 'mandatory',
    freshHex: 'off',
    goalSwap: 'blind-top',
    rulesWeight: 4,
    eb246: 82.0,
    eb5: 82.4,
    rawAi: 82.8,
    coalition: 7.51,
    jointScore: 85.7,
    jointScore5p: 86.0,
    avgN: 20,
    pareto: true,
    optimalTargets: [26, 22, 19, 17, 15],
  },
  {
    key: FIXTURE_KEYS.highSampleOpen,
    id: 'e2e-open-d2k3',
    label: 'Open · choice · physical-only · optional-swap · draw2-keep3 · T* 34/28/24/21/19',
    tags: ['v9'],
    board: 'open',
    turnOrder: 'choice',
    hazards: 'physical-only',
    voidRule: 'optional-swap',
    hazardMove: 'ricochet',
    luck: 'draw2-keep3',
    sanctuarySlot: 'none',
    sanctuaryMode: 'none',
    command: 'hijack3',
    knowHowOverride: 'remove-only',
    deckExhaustion: '',
    moveSteps: '5',
    powerUse: 'optional',
    freshHex: 'once-per-turn',
    goalSwap: 'crossroads3',
    rulesWeight: 6,
    eb246: 87.8,
    eb5: 88.2,
    rawAi: 88.4,
    coalition: 7.69,
    jointScore: 90.4,
    jointScore5p: 90.8,
    avgN: 48,
    pareto: true,
    optimalTargets: [34, 28, 24, 21, 19],
  },
];

const SURROGATE_METRICS: readonly { metric: string; grandMean: number; tau2: number }[] = [
  { metric: 'exp_minus_clb', grandMean: 0.24, tau2: 0.004 },
  { metric: 'clb_minus_pol', grandMean: 0.21, tau2: 0.004 },
  { metric: 'kl', grandMean: 0.35, tau2: 0.01 },
  { metric: 'q_spread', grandMean: 0.19, tau2: 0.005 },
  { metric: 'turns', grandMean: 39.5, tau2: 12.0 },
  { metric: 'p95', grandMean: 52.0, tau2: 18.0 },
  { metric: 'cv', grandMean: 0.16, tau2: 0.003 },
  { metric: 'sd_plus_draw', grandMean: 0.012, tau2: 0.0004 },
  { metric: 'late_lc', grandMean: 0.26, tau2: 0.004 },
  { metric: 'close_2nd', grandMean: 0.58, tau2: 0.01 },
  { metric: 'mid_lift', grandMean: 0.15, tau2: 0.004 },
  { metric: 'ru_margin', grandMean: 2.1, tau2: 0.4 },
  { metric: 'unclamp_loss', grandMean: 0.11, tau2: 0.002 },
  { metric: 'scoring_rate', grandMean: 0.42, tau2: 0.005 },
  { metric: 'seat_skew_excess', grandMean: 0.025, tau2: 0.0005 },
  { metric: 'min_hp', grandMean: 0.08, tau2: 0.001 },
  { metric: 'max_fizzle', grandMean: 0.04, tau2: 0.001 },
  { metric: 'bt_spread', grandMean: 0.55, tau2: 0.01 },
  { metric: 'void_live', grandMean: 0.18, tau2: 0.004 },
  { metric: 'ded', grandMean: 0.04, tau2: 0.001 },
  { metric: 'dead_ends', grandMean: 1.4, tau2: 0.2 },
  { metric: 'voids', grandMean: 1.8, tau2: 0.2 },
];

function packF32(values: readonly number[]): Uint8Array {
  const f32 = new Float32Array(values);
  return new Uint8Array(f32.buffer.slice(0));
}

function buildFixtureSqlite(dbPath: string): void {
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

  const nowIso = '2026-12-23T08:00:00.000Z';
  const featurePlan = {
    version: 2,
    dim: 4,
    mainEnd: 4,
    boards: ['pm18', 'pm9'],
    turns: [],
    hazards: [],
    voids: [],
    hmoves: [],
    lucks: [],
    sks: [],
    cmds: [],
    decks: [],
    ladders: [],
    moveSteps: [],
    powerUses: [],
    freshHexes: [],
    goalSwaps: [],
    marketModes: [],
    chaptersModes: [],
    sideHustleModes: [],
    greedReinventions: [],
    lastLapFinales: [],
    midStridePlays: [],
    creativityModes: [],
    faithModes: [],
    twoPlayerModes: [],
    useContTarget: true,
    contTargetCenter: 22.0,
    contTargetScale: 6.0,
    targetMin: 10,
    targetMax: 40,
    interactions: [],
    targetSlopeInteractions: [],
  };

  const bayesianRun = {
    status: 'running',
    iteration: 42,
    activeGridSize: 3965760,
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
  insertMeta.run('model', 'alphazero-generalist-v12.llnn');
  insertMeta.run('generatedAt', nowIso);
  insertMeta.run('totalCartesianConfigs', '3965760');
  insertMeta.run('standardPlayCoherentPassing', String(FIXTURE_CONFIGS.length));
  insertMeta.run('bayesianRunJson', JSON.stringify(bayesianRun));
  insertMeta.run('activeSweepConfigJson', JSON.stringify(DEFAULT_SWEEP_CONFIG));
  insertMeta.run('featurePlanJson', JSON.stringify(featurePlan));
  insertMeta.run('cohortIdsJson', JSON.stringify(['C1', 'C2', 'C3', 'C4', 'C5', 'C6']));
  insertMeta.run('bggGradByPJson', JSON.stringify({}));

  const insertConfig = db.prepare(`
    INSERT INTO configs (
      key, id, label, board, turn_order, hazards, void_rule, hazard_move, luck,
      sanctuary_slot, sanctuary_mode, know_how_override, command, deck_exhaustion,
      target_seg, source, coherent, ok_all, joint_pareto_std, avg_n,
      eb246, eb5, raw_ai, coalition, joint_score, joint_score_5p,
      loss_pct, ded, teach_min, acq_score, batch_seq,
      tags_json, axes_json, ai_json, audience_summary_json, bayes_json, detail_json
    ) VALUES (
      ?, ?, ?, ?, ?, ?, ?, ?, ?,
      ?, ?, ?, ?, ?,
      ?, ?, ?, ?, ?, ?,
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
      turn_order: cfg.turnOrder,
      hazards: cfg.hazards,
      void_rule: cfg.voidRule,
      hazard_move: cfg.hazardMove,
      luck: cfg.luck,
      sanctuary_slot: cfg.sanctuarySlot,
      sanctuary_mode: cfg.sanctuaryMode,
      command: cfg.command,
      rules_weight: cfg.rulesWeight,
      ...(cfg.knowHowOverride ? { know_how_override: cfg.knowHowOverride } : {}),
      ...(cfg.deckExhaustion ? { deck_exhaustion: cfg.deckExhaustion } : {}),
      move_steps: cfg.moveSteps,
      power_use: cfg.powerUse,
      fresh_hex: cfg.freshHex,
      goal_swap: cfg.goalSwap,
      market_mode: cfg.marketMode ?? 'blind-deck',
      chapters_mode: cfg.chaptersMode ?? 'off',
      side_hustle_mode: cfg.sideHustleMode ?? 'off',
      greed_reinvention: cfg.greedReinvention ?? 'off',
      last_lap_finale: cfg.lastLapFinale ?? 'off',
      mid_stride_play: cfg.midStridePlay ?? 'off',
      creativity_mode: cfg.creativityMode ?? 'board-only',
      faith_mode: cfg.faithMode ?? 'own-goal-only',
      two_player_mode: cfg.twoPlayerMode ?? 'standard',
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
      range: [10, 40],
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
      cfg.turnOrder,
      cfg.hazards,
      cfg.voidRule,
      cfg.hazardMove,
      cfg.luck,
      cfg.sanctuarySlot,
      cfg.sanctuaryMode,
      cfg.knowHowOverride,
      cfg.command,
      cfg.deckExhaustion,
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

function buildFixtureSoloSqlite(dbPath: string): void {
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

  const commonJson = JSON.stringify({
    common: {
      board: 'playmat-r3-pm9',
      turn_order: 'Choice',
      clock: { 'deck-as-clock': { deck_size: 40 } },
      defense_slot: 'sanctuary',
      erosion: 'wake-collapse',
      charm_command: 'mode-verb',
      luck_mode: 'draw2-keep3-return-bottom',
    },
  });

  const soloSpecs = [
    {
      configId: FIXTURE_SOLO_CONFIG_IDS.usurper,
      archetype: 'usurpers-wake',
      label: 'uw/e2e-champion',
      total: 86.4,
      winAz: 0.54,
    },
    {
      configId: FIXTURE_SOLO_CONFIG_IDS.thieves,
      archetype: 'no-honor-among-thieves',
      label: 'nhat/e2e-contender',
      total: 83.2,
      winAz: 0.49,
    },
  ] as const;

  for (const s of soloSpecs) {
    insertCfg.run(s.configId, s.archetype, s.label, 0, commonJson);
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

function linkAudienceReadOnlyFixtures(targetAudienceDir: string): void {
  mkdirSync(targetAudienceDir, { recursive: true });
  if (existsSync(REAL_AUDIENCE_DIR)) {
    for (const entry of readdirSync(REAL_AUDIENCE_DIR, { withFileTypes: true })) {
      if (MUTABLE_USER_FILES.has(entry.name)) continue;
      if (entry.name.startsWith('priority-') || entry.name.endsWith('.tmp')) continue;
      const src = path.join(REAL_AUDIENCE_DIR, entry.name);
      const dst = path.join(targetAudienceDir, entry.name);
      if (!existsSync(dst)) {
        symlinkSync(src, dst);
      }
    }
  }

  ensureSyntheticAudienceFixtures(targetAudienceDir, path.resolve(E2E_APP_DIR, '../..'));

  // Always write an isolated empty human-role-ratings.json inside .e2e-data/audience/
  writeFileSync(
    path.join(targetAudienceDir, 'human-role-ratings.json'),
    `${JSON.stringify(
      {
        version: 1,
        updatedAt: '2026-12-23T08:00:00.000Z',
        raters: {},
        ratings: [],
      },
      null,
      2,
    )}\n`,
    'utf8',
  );
}

export function buildE2eFixture(dataDir = E2E_DATA_DIR): string {
  rmSync(dataDir, { recursive: true, force: true });
  mkdirSync(dataDir, { recursive: true });

  buildFixtureSqlite(path.join(dataDir, 'mp-sweep.sqlite'));
  buildFixtureSoloSqlite(path.join(dataDir, 'solo-phase1.sqlite'));

  writeFileSync(
    path.join(dataDir, 'sweep-config.json'),
    `${JSON.stringify(DEFAULT_SWEEP_CONFIG, null, 2)}\n`,
    'utf8',
  );

  writeFileSync(
    path.join(dataDir, 'sweep-status.json'),
    `${JSON.stringify(
      {
        status: 'running',
        iteration: 42,
        activeGridSize: 110_592,
        measuredConfigs: FIXTURE_CONFIGS.length,
        measuredCells: FIXTURE_CONFIGS.length * 4,
        totalCells: 110_592 * 4,
        walCellCount: FIXTURE_CONFIGS.length * 4,
        totalGames: 48200,
        evalsPerSec: 84200,
        gamesPerSec: 52.4,
        lastBatchSummary: 'Batch #42: 64 cells (e2e fixture)',
        configUpdatedAt: DEFAULT_SWEEP_CONFIG.updatedAt,
        updatedAt: '2026-12-27T08:00:00.000Z',
        warning: null,
      },
      null,
      2,
    )}\n`,
    'utf8',
  );

  writeFileSync(
    path.join(dataDir, 'loops.json'),
    `${JSON.stringify(
      {
        schemaVersion: 2,
        updatedAt: '2026-12-27T08:00:00.000Z',
        loops: [
          {
            loop: 1,
            name: 'E2E Baseline Loop',
            completedAt: '2026-12-27T08:00:00.000Z',
            cumulativeGames: 48200,
            totalConfigs: FIXTURE_CONFIGS.length,
            summary: 'Isolated deterministic fixture loop for Playwright verification',
            keyDiscoveries: ['Open table choice leads 2P–5P combined score (91.75)'],
            nextOpportunities: ['Confirm Open Market + Twin Explorers frontier'],
          },
        ],
      },
      null,
      2,
    )}\n`,
    'utf8',
  );

  linkAudienceReadOnlyFixtures(path.join(dataDir, 'audience'));

  const pagesDir = path.join(dataDir, 'pages');
  mkdirSync(pagesDir, { recursive: true });
  const sampleReports = [
    {
      slug: 'rules-v10-calibration',
      title: 'v10 Self-Play Calibration Summary',
      section: 'rules',
      owner: 'rules',
      generatedAt: '2026-12-23T08:00:00.000Z',
      lead: 'Fixture rules report verifying Rules section dropdown.',
      blocks: [{ type: 'prose', title: 'Overview', body: 'Rules report body A.' }],
    },
    {
      slug: 'rules-target-curves',
      title: 'Decoupled Target Curve Audit',
      section: 'rules',
      owner: 'rules',
      generatedAt: '2026-12-23T08:05:00.000Z',
      lead: 'Second rules report for dropdown switching.',
      blocks: [{ type: 'prose', title: 'Findings', body: 'Rules report body B.' }],
    },
    {
      slug: 'audience-cqr-v2',
      title: 'CQR v2 Market Backtest Notes',
      section: 'audience',
      subsection: 'market',
      owner: 'sims',
      generatedAt: '2026-12-23T08:00:00.000Z',
      lead: 'Fixture audience report verifying Audience section dropdown.',
      blocks: [{ type: 'prose', title: 'Corpus', body: 'Audience report body A.' }],
    },
    {
      slug: 'audience-fatigue-5g',
      title: '5-Game Replay Fatigue Notes',
      section: 'audience',
      subsection: 'roles',
      owner: 'sims',
      generatedAt: '2026-12-23T08:05:00.000Z',
      lead: 'Second audience report for dropdown switching.',
      blocks: [{ type: 'prose', title: 'Regimes', body: 'Audience report body B.' }],
    },
    {
      slug: 'audience-old-superseded',
      title: 'Superseded Draft Report',
      section: 'audience',
      owner: 'sims',
      supersededBy: 'audience-cqr-v2',
      lead: 'Should stay hidden from dropdown.',
      blocks: [{ type: 'prose', body: 'Hidden.' }],
    },
  ];
  for (const report of sampleReports) {
    writeFileSync(
      path.join(pagesDir, `${report.slug}.json`),
      `${JSON.stringify(report, null, 2)}\n`,
      'utf8',
    );
  }

  const ablationsDir = path.join(dataDir, 'ablations');
  mkdirSync(ablationsDir, { recursive: true });
  writeFileSync(
    path.join(ablationsDir, 'index.json'),
    `${JSON.stringify(
      {
        schemaVersion: 1,
        updatedAt: '2026-12-27T08:00:00.000Z',
        experiments: [
          {
            id: 'e2e-wave-b-crn',
            kind: 'paired-crn-ablation',
            title: 'E2E Wave-B Mechanic Ablations',
            subtitle: 'Paired CRN comparison across Open & PM9',
            file: 'e2e-wave-b-crn.json',
            generatedAt: '2026-12-27T08:00:00.000Z',
            status: 'complete',
            totalGames: 480,
            headlineMetric: '+1.85 2–6P',
          },
          {
            id: 'e2e-cqr-framing',
            kind: 'cqr-counterfactual',
            title: 'E2E Box Framing CQR Counterfactuals',
            subtitle: 'CQR v3 sensitivity across play-count framing',
            file: 'e2e-cqr-framing.json',
            generatedAt: '2026-12-27T08:00:00.000Z',
            status: 'complete',
            totalGames: 0,
            headlineMetric: '7.78 CQR BGG',
          },
        ],
      },
      null,
      2,
    )}\n`,
    'utf8',
  );

  writeFileSync(
    path.join(ablationsDir, 'e2e-wave-b-crn.json'),
    `${JSON.stringify(
      {
        schemaVersion: 1,
        id: 'e2e-wave-b-crn',
        kind: 'paired-crn-ablation',
        title: 'E2E Wave-B Mechanic Ablations',
        subtitle: 'Paired CRN comparison across Open & PM9',
        generatedAt: '2026-12-27T08:00:00.000Z',
        model: 'alphazero-generalist-v12.laz',
        commit: 'e2efix0',
        branch: 'master',
        totalGames: 480,
        gamesPerMatch: 24,
        playerCounts: [2, 3, 4, 5, 6],
        baselineId: 'e2e-base-open',
        baselineLabel: 'Open · Choice · Blind Deck (Baseline)',
        keyTakeaways: [
          'Open Market (3) + Mid-Stride improves 2–6P Pareto by +1.85 with lower seat skew.',
          'PM9 companion preserves pacing while keeping hard gates passing across 2P–6P.',
        ],
        variants: [
          {
            id: 'e2e-base-open',
            name: 'Blind Deck Baseline',
            board: 'open',
            status: 'baseline',
            category: 'control',
            summary: 'Canonical blind-deck control on Open Table.',
            gamesPerMatch: 24,
            hardGatePassed: true,
            pareto2to6: 86.2,
            pareto2to5: 87.1,
            deltaPareto2to6: 0,
            deltaPareto2to5: 0,
            minPareto: 83.4,
            pillars: { skill: 82.0, arc: 84.5, fairness: 88.0, pacing: 90.0 },
            deltaSkill: 0,
            metrics: {
              expMinusClbRank: 0.24,
              maxSeatSkewPct: 3.8,
              minPowerHandPlayRatio: 0.08,
              powerBtSpread: 0.54,
              avgLateLeadChanges: 0.28,
              secondHalfClosePct: 58.2,
              avgRunnerUpMargin: 2.1,
              endowmentLossPct: 9.8,
              avgTurns: 38.4,
            },
            byPlayerCount: [
              {
                players: 2,
                target: 24,
                pareto: 87.5,
                skill: 83.2,
                arc: 85.0,
                fairness: 90.0,
                pacing: 91.0,
                maxSeatSkewPct: 2.1,
                physicalSeatWrsPct: [51.0, 49.0],
                avgTurns: 34.0,
                hardGatePassed: true,
              },
              {
                players: 4,
                target: 18,
                pareto: 86.8,
                skill: 81.5,
                arc: 84.2,
                fairness: 87.4,
                pacing: 89.8,
                maxSeatSkewPct: 3.8,
                physicalSeatWrsPct: [27.5, 25.0, 24.5, 23.0],
                avgTurns: 40.2,
                hardGatePassed: true,
              },
            ],
          },
          {
            id: 'e2e-open3-midstride',
            name: 'Open Market (3) + Mid-Stride',
            board: 'open',
            status: 'winner',
            category: 'combo',
            summary: 'Face-up 3-card market paired with mid-stride card play.',
            gamesPerMatch: 24,
            hardGatePassed: true,
            pareto2to6: 88.05,
            pareto2to5: 88.9,
            deltaPareto2to6: 1.85,
            deltaPareto2to5: 1.8,
            minPareto: 85.1,
            pillars: { skill: 85.4, arc: 87.2, fairness: 90.1, pacing: 91.2 },
            deltaSkill: 3.4,
            metrics: {
              expMinusClbRank: 0.29,
              maxSeatSkewPct: 2.4,
              minPowerHandPlayRatio: 0.1,
              powerBtSpread: 0.46,
              avgLateLeadChanges: 0.34,
              secondHalfClosePct: 62.5,
              avgRunnerUpMargin: 1.85,
              endowmentLossPct: 8.2,
              avgTurns: 36.8,
            },
            byPlayerCount: [
              {
                players: 2,
                target: 24,
                pareto: 89.2,
                skill: 86.1,
                arc: 87.5,
                fairness: 91.5,
                pacing: 92.0,
                maxSeatSkewPct: 1.6,
                physicalSeatWrsPct: [50.8, 49.2],
                avgTurns: 32.5,
                hardGatePassed: true,
              },
              {
                players: 4,
                target: 18,
                pareto: 88.4,
                skill: 84.9,
                arc: 86.9,
                fairness: 89.6,
                pacing: 90.8,
                maxSeatSkewPct: 2.4,
                physicalSeatWrsPct: [26.2, 25.4, 24.6, 23.8],
                avgTurns: 38.6,
                hardGatePassed: true,
              },
            ],
          },
          {
            id: 'e2e-pm9-lastlap',
            name: 'PM9 · Last Lap Finale',
            board: 'pm9',
            status: 'tested',
            category: 'isolated',
            summary: 'Equal-turns final round on the 37-hex PM9 Play Mat.',
            gamesPerMatch: 24,
            hardGatePassed: true,
            pareto2to6: 86.9,
            pareto2to5: 87.6,
            deltaPareto2to6: 0.7,
            deltaPareto2to5: 0.5,
            minPareto: 84.2,
            pillars: { skill: 83.1, arc: 86.8, fairness: 89.2, pacing: 90.5 },
            deltaSkill: 1.1,
            metrics: {
              expMinusClbRank: 0.26,
              maxSeatSkewPct: 2.9,
              minPowerHandPlayRatio: 0.09,
              powerBtSpread: 0.49,
              avgLateLeadChanges: 0.31,
              secondHalfClosePct: 60.4,
              avgRunnerUpMargin: 1.95,
              endowmentLossPct: 8.9,
              avgTurns: 37.5,
            },
            byPlayerCount: [
              {
                players: 2,
                target: 24,
                pareto: 87.8,
                skill: 83.5,
                arc: 87.0,
                fairness: 90.1,
                pacing: 90.9,
                maxSeatSkewPct: 1.9,
                physicalSeatWrsPct: [50.9, 49.1],
                avgTurns: 33.2,
                hardGatePassed: true,
              },
            ],
          },
        ],
      },
      null,
      2,
    )}\n`,
    'utf8',
  );

  writeFileSync(
    path.join(ablationsDir, 'e2e-cqr-framing.json'),
    `${JSON.stringify(
      {
        schemaVersion: 1,
        id: 'e2e-cqr-framing',
        kind: 'cqr-counterfactual',
        title: 'E2E Box Framing CQR Counterfactuals',
        subtitle: 'CQR v3 sensitivity across play-count framing',
        generatedAt: '2026-12-27T08:00:00.000Z',
        championId: 'e2e-open-best',
        championEb5: 89.6,
        caveat: 'Synthetic fixture counterfactuals for E2E verification.',
        scenarios: [
          {
            id: 'base-2to6',
            name: '2–6P Standard Box',
            note: 'Reference framing without solo mode.',
            cqrBgg: 7.72,
            deltaBgg: 0,
            cqrRidgeBgg: 7.69,
            probBgg750Pct: 81.2,
            probBgg785Pct: 33.4,
            cqr80: [7.42, 8.01],
            cqr90: [7.28, 8.15],
            bggNorm100: 94.4,
          },
          {
            id: 'box-1to6-twin',
            name: '1–6P + Twin Explorers 2P',
            note: 'Adds Twin Explorers 2P & solo mode.',
            cqrBgg: 7.78,
            deltaBgg: 0.06,
            cqrRidgeBgg: 7.75,
            probBgg750Pct: 85.4,
            probBgg785Pct: 40.2,
            cqr80: [7.48, 8.08],
            cqr90: [7.34, 8.21],
            bggNorm100: 95.6,
          },
        ],
      },
      null,
      2,
    )}\n`,
    'utf8',
  );

  return dataDir;
}
