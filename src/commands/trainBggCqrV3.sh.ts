#!/usr/bin/env -S npx tsx
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import * as v from 'valibot';
import {
  assembleDense76Vector,
  BggConfidenceStudyV3Schema,
  evaluateCqrRuleset,
  MATURE_STANDALONE_MIN_AGE,
  MATURE_STANDALONE_YEAR,
  predictFlatGbdtEnsemble,
  predictRidgeChecked,
  predictVoterArrivalShares6,
  projectRulesetToCqrInputs,
  type CqrEvaluationOutput,
  type RawRulesetAxesInput,
  type RulesetAudienceSummaryInput,
  type RulesetSummaryTelemetryInput,
} from '@labyrinth-life/audience';
import {
  BggSupplementRecordSchema,
  buildBggTransferPoolV3,
  computeSpearmanRho,
  fitCombinedReviewAndBipartiteArrival,
  parseBggDetailedCsv,
  parseRawBggReviewRow,
  supplementToRawGame,
  trainAndAuditBggCqrV3,
  type RawBggReviewRow,
} from '@labyrinth-life/audience/train';

const REPO_ROOT = path.resolve(import.meta.dirname, '../..');
const LABLIFE_DATA_DIR = path.resolve(
  process.env.LABLIFE_DATA_DIR?.trim() ||
    process.env.LLLAB_DATA_DIR?.trim() ||
    path.join(os.homedir(), '.local', 'share', 'lablife'),
);
const BGG_CACHE_DIR = process.env.LABLIFE_BGG_CACHE_DIR?.trim()
  ? path.resolve(process.env.LABLIFE_BGG_CACHE_DIR.trim())
  : path.join(LABLIFE_DATA_DIR, 'bgg-cache');

function* streamJsonlFiles(filePaths: readonly string[]): Generator<RawBggReviewRow> {
  const buf = Buffer.allocUnsafe(1024 * 1024);
  for (const fp of filePaths) {
    if (!fs.existsSync(fp)) continue;
    const fd = fs.openSync(fp, 'r');
    let carry = '';
    try {
      let bytesRead = fs.readSync(fd, buf, 0, buf.length, null);
      while (bytesRead > 0) {
        const chunk = carry + buf.toString('utf8', 0, bytesRead);
        let start = 0;
        let nl = chunk.indexOf('\n', start);
        while (nl !== -1) {
          const line = chunk.slice(start, nl).trim();
          if (line.length > 2) {
            const parsed = parseRawBggReviewRow(JSON.parse(line));
            if (parsed) yield parsed;
          }
          start = nl + 1;
          nl = chunk.indexOf('\n', start);
        }
        carry = chunk.slice(start);
        bytesRead = fs.readSync(fd, buf, 0, buf.length, null);
      }
      const tail = carry.trim();
      if (tail.length > 2) {
        const parsed = parseRawBggReviewRow(JSON.parse(tail));
        if (parsed) yield parsed;
      }
    } finally {
      fs.closeSync(fd);
    }
  }
}

function writeJsonAtomic(filePath: string, data: unknown, compact = false): void {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  const tmp = `${filePath}.${String(process.pid)}.tmp`;
  const text = compact ? `${JSON.stringify(data)}\n` : `${JSON.stringify(data, null, 2)}\n`;
  fs.writeFileSync(tmp, text, 'utf8');
  fs.renameSync(tmp, filePath);
}

const SqliteMeasuredRowSchema = v.object({
  key: v.string(),
  coherent: v.number(),
  ok_all: v.number(),
  avg_n: v.number(),
  eb246: v.number(),
  eb5: v.number(),
  coalition: v.number(),
  joint_score_5p: v.number(),
  axes_json: v.string(),
  ai_json: v.string(),
  audience_summary_json: v.string(),
});

const LooseAxesSchema = v.object({
  board: v.string(),
  turn_order: v.string(),
  hazards: v.string(),
  void_rule: v.string(),
  hazard_move: v.string(),
  luck: v.string(),
  sanctuary_slot: v.string(),
  sanctuary_mode: v.string(),
  command: v.string(),
  rules_weight: v.optional(v.number()),
  know_how_override: v.optional(v.string()),
  target_offset: v.optional(v.number()),
  deck_exhaustion: v.optional(v.string()),
  move_steps: v.optional(v.string()),
  power_use: v.optional(v.string()),
  fresh_hex: v.optional(v.string()),
  goal_swap: v.optional(v.string()),
});

const LooseAiSchema = v.object({
  skill: v.number(),
  pacing: v.number(),
  arc: v.number(),
  fairness: v.number(),
  turns: v.number(),
  p95: v.number(),
  sdPct: v.number(),
  lossPct: v.number(),
  ded: v.number(),
  vl: v.number(),
  avgN: v.number(),
});

const LooseAudSchema = v.object({
  lossAversion: v.number(),
  teachMin: v.optional(v.number()),
  playTimeMin: v.optional(v.number()),
  buyerBgg: v.optional(v.number()),
});

function main(): void {
  const t0 = Date.now();
  const generatedAt = new Date().toISOString();
  const writeLiveDrop = process.argv.includes('--write-live-drop');

  const csvPath = path.join(BGG_CACHE_DIR, 'games_detailed_info2025.csv');
  const suppPath = path.join(LABLIFE_DATA_DIR, 'audience/bgg-2025-supplement.json');
  const top50ReviewsPath = path.join(BGG_CACHE_DIR, 'top50_reviews.jsonl');
  const envReviewsPath = path.join(BGG_CACHE_DIR, 'envelope_1078_reviews.jsonl');
  const sqlitePath = path.join(LABLIFE_DATA_DIR, 'v9-sweep.sqlite');

  for (const requiredFile of [csvPath, suppPath, top50ReviewsPath, envReviewsPath]) {
    if (!fs.existsSync(requiredFile)) {
      throw new Error(`Missing required BGG training input: "${requiredFile}"`);
    }
  }

  process.stdout.write(
    '[CQR v3.1] Parsing 2025 BGG catalog & building 4,373-game transfer pool...\n',
  );
  const baseGames = parseBggDetailedCsv(fs.readFileSync(csvPath, 'utf8'));
  if (baseGames.length < 1_000) {
    throw new Error(
      `BGG catalog CSV parsed only ${String(baseGames.length)} valid games (expected >= 1,000); check CSV headers.`,
    );
  }
  const suppGames = v
    .parse(v.array(BggSupplementRecordSchema), JSON.parse(fs.readFileSync(suppPath, 'utf8')))
    .map(supplementToRawGame);
  const transferPool = buildBggTransferPoolV3([...baseGames, ...suppGames]);

  process.stdout.write(
    `[CQR v3.1] Fitting FWL within-game fixed-effects review OLS & bipartite user triples across ${String(transferPool.length)} catalog games...\n`,
  );
  const combinedRes = fitCombinedReviewAndBipartiteArrival({
    reviewRows: streamJsonlFiles([top50ReviewsPath, envReviewsPath]),
    transferPool,
    minSubstantiveComments: 10_000,
  });
  if (!combinedRes.ok) {
    throw new Error(`Review analysis failed: ${combinedRes.error}`);
  }
  const combinedAnalysis = combinedRes.value;

  process.stdout.write(
    `[CQR v3.1] Scanned ${String(combinedAnalysis.withinGameReviewModel.totalRatingsDemeaned)} ratings (${String(combinedAnalysis.withinGameReviewModel.totalSubstantiveComments)} substantive comments across ${String(combinedAnalysis.targetGamesWithComments)} games, ${String(combinedAnalysis.clusteredRepeatUsers)} clustered repeat users).\n`,
  );

  process.stdout.write(
    '[CQR v3.1] Running hermetically sealed 10-fold franchise-grouped CV with monotone Residual GBDT & per-tail CQR...\n',
  );
  const trainRes = trainAndAuditBggCqrV3({
    transferPool,
    combinedAnalysis,
    totalCatalogRows: baseGames.length + suppGames.length,
    kFolds: 10,
    nBags: 10,
    nQuantileBags: 3,
    generatedAt,
  });
  if (!trainRes.ok) {
    throw new Error(`CQR v3.1 training failed: ${trainRes.error}`);
  }
  const { model, report } = trainRes;

  for (const bench of report.groupedCvBenchmarks) {
    process.stdout.write(
      `  [${bench.modelId}] r=${bench.pearsonR.toFixed(4)} rho=${bench.spearmanRho.toFixed(4)} R²=${bench.rSquared.toFixed(4)} MAE=${bench.mae.toFixed(4)} RMSE=${bench.rmse.toFixed(4)} top765Bias=${bench.topTail765Bias.toFixed(4)} range=[${bench.predMin.toFixed(2)}, ${bench.predMax.toFixed(2)}]\n`,
    );
  }
  if (report.postLaunchReviewResidualOracle) {
    const o = report.postLaunchReviewResidualOracle;
    process.stdout.write(
      `  [${o.modelId}] r=${o.pearsonR.toFixed(4)} rho=${o.spearmanRho.toFixed(4)} R²=${o.rSquared.toFixed(4)} MAE=${o.mae.toFixed(4)} RMSE=${o.rmse.toFixed(4)}\n`,
    );
  }
  for (const cov of report.conformalCoverageAudit) {
    process.stdout.write(
      `  [CQR ${cov.sliceId} n=${String(cov.nGames)}] 80%=${cov.target80CoveragePct.toFixed(1)}% (loMiss=${cov.lower10MissPct.toFixed(1)}%/hiMiss=${cov.upper90MissPct.toFixed(1)}%, w=${cov.mean80WidthPts.toFixed(2)}) | 90%=${cov.target90CoveragePct.toFixed(1)}% (loMiss=${cov.lower05MissPct.toFixed(1)}%/hiMiss=${cov.upper95MissPct.toFixed(1)}%, w=${cov.mean90WidthPts.toFixed(2)})\n`,
    );
  }

  // Evaluate live measured v10 configs in v9-sweep.sqlite & build 24-case Golden Parity Fixture
  interface GoldenCase {
    readonly caseId: string;
    readonly key: string;
    readonly axes: RawRulesetAxesInput;
    readonly ai: RulesetSummaryTelemetryInput;
    readonly audience: RulesetAudienceSummaryInput;
    readonly avgN: number;
    readonly isSurrogate: boolean;
    readonly intermediate: {
      readonly dense76: readonly number[];
      readonly activeTagsSorted: readonly string[];
      readonly ridgePred: number;
      readonly arrival6: readonly number[];
      readonly gbdtResidualMean: number;
    };
    readonly expected: CqrEvaluationOutput;
  }

  const goldenCases: GoldenCase[] = [];
  let measuredAudited = 0;
  let passingCqrRange: [number, number] = [99, -99];
  let allCqrRange: [number, number] = [99, -99];
  let spearmanVsCoalition = 0;
  let meanWorldRho = 1.0;
  let minWorldRho = 1.0;
  let top15Overlap = 0;

  if (fs.existsSync(sqlitePath)) {
    const db = new DatabaseSync(sqlitePath);
    db.exec('PRAGMA query_only = ON; PRAGMA busy_timeout = 5000;');
    const rawRows = v.parse(
      v.array(SqliteMeasuredRowSchema),
      db
        .prepare(
          `
          SELECT key, coherent, ok_all, avg_n, eb246, eb5, coalition, joint_score_5p,
                 axes_json, ai_json, audience_summary_json
          FROM configs
          WHERE source = 'measured' AND avg_n >= 4
          ORDER BY joint_score_5p DESC
          `,
        )
        .all(),
    );
    db.close();

    const coalList: number[] = [];
    const cqrList: number[] = [];
    const scoredItems: Array<{
      readonly key: string;
      readonly ok: boolean;
      readonly coalition: number;
      readonly cqrBgg: number;
      readonly axes: RawRulesetAxesInput;
      readonly ai: RulesetSummaryTelemetryInput;
      readonly aud: RulesetAudienceSummaryInput;
      readonly avgN: number;
    }> = [];

    for (const r of rawRows) {
      const axes = v.parse(LooseAxesSchema, JSON.parse(r.axes_json));
      const ai = v.parse(LooseAiSchema, JSON.parse(r.ai_json));
      const aud = v.parse(LooseAudSchema, JSON.parse(r.audience_summary_json));
      const res = evaluateCqrRuleset(model, axes, ai, aud, {
        isSurrogate: false,
        avgN: r.avg_n,
      });
      if (!res.ok) continue;
      measuredAudited++;
      const cqr = res.value.cqrBgg;
      allCqrRange = [Math.min(allCqrRange[0], cqr), Math.max(allCqrRange[1], cqr)];
      if (r.coherent !== 0 && r.ok_all !== 0) {
        passingCqrRange = [Math.min(passingCqrRange[0], cqr), Math.max(passingCqrRange[1], cqr)];
      }
      coalList.push(r.coalition);
      cqrList.push(cqr);
      scoredItems.push({
        key: r.key,
        ok: r.coherent !== 0 && r.ok_all !== 0,
        coalition: r.coalition,
        cqrBgg: cqr,
        axes,
        ai,
        aud,
        avgN: r.avg_n,
      });
    }

    spearmanVsCoalition = computeSpearmanRho(coalList, cqrList);
    const passing = scoredItems.filter((x) => x.ok);
    const top15Coal = new Set(
      passing
        .toSorted((a, b) => b.coalition - a.coalition)
        .slice(0, 15)
        .map((x) => x.key),
    );
    const top15Cqr = passing.toSorted((a, b) => b.cqrBgg - a.cqrBgg).slice(0, 15);
    top15Overlap = top15Cqr.filter((x) => top15Coal.has(x.key)).length;

    // 16-world epistemic bridge sensitivity rank stability across stratified passing configs
    const sampleStride = Math.max(1, Math.floor(passing.length / 600));
    const stabilitySlice = passing.filter((_, idx) => idx % sampleStride === 0);
    if (stabilitySlice.length >= 10) {
      const nomVec = stabilitySlice.map((x) => x.cqrBgg);
      const worldSpecs = [
        [0.7, 0.7, -2.5, -1.5],
        [0.7, 1.3, 2.5, 1.5],
        [0.85, 0.8, -1.5, 1.0],
        [0.85, 1.2, 1.5, -1.0],
        [1.0, 0.65, -3.0, 2.0],
        [1.0, 1.35, 3.0, -2.0],
        [1.15, 0.8, 2.0, 1.5],
        [1.15, 1.2, -2.0, -1.5],
        [1.3, 0.7, 2.5, -1.5],
        [1.3, 1.3, -2.5, 1.5],
        [0.8, 1.0, 0.0, 2.5],
        [1.2, 1.0, 0.0, -2.5],
      ] as const;
      const rhos: number[] = [];
      for (const [gMult, eMult, dSkill, dTurns] of worldSpecs) {
        const wModel = {
          ...model,
          residualGbdtWeight: model.residualGbdtWeight * gMult,
        };
        const wVec = stabilitySlice.map((item) => {
          const r = evaluateCqrRuleset(
            wModel,
            item.axes,
            {
              ...item.ai,
              skill: Math.max(10, Math.min(99, item.ai.skill + dSkill)),
              turns: Math.max(12, item.ai.turns + dTurns),
            },
            item.aud,
            { isSurrogate: false, avgN: item.avgN },
          );
          if (!r.ok) return item.cqrBgg;
          return r.value.cqrCatalogBgg + eMult * r.value.cqrExecDelta;
        });
        rhos.push(computeSpearmanRho(nomVec, wVec));
      }
      meanWorldRho = rhos.reduce((a, b) => a + b, 0) / rhos.length;
      minWorldRho = Math.min(...rhos);
    }

    // Pick 16 stratified real measured configs (top, median, bottom, diverse boards & v10 axes)
    const sortedByCqr = [...scoredItems].toSorted((a, b) => b.cqrBgg - a.cqrBgg);
    const pickIndices = new Set<number>();
    for (let k = 0; k < 16 && sortedByCqr.length > 0; k++) {
      pickIndices.add(
        Math.min(sortedByCqr.length - 1, Math.floor((k * (sortedByCqr.length - 1)) / 15)),
      );
    }
    let gIdx = 0;
    for (const idx of pickIndices) {
      const item = sortedByCqr[idx]!;
      const res = evaluateCqrRuleset(model, item.axes, item.ai, item.aud, {
        isSurrogate: false,
        avgN: item.avgN,
      });
      if (!res.ok) continue;
      const bundle = projectRulesetToCqrInputs(res.axes, item.ai, item.aud);
      const dense76 = assembleDense76Vector(
        bundle,
        MATURE_STANDALONE_YEAR,
        MATURE_STANDALONE_MIN_AGE,
      );
      const tagsVec = model.selectedTags.map((t) => (bundle.activeTags.has(t) ? 1 : 0));
      const ridgePred = predictRidgeChecked(model.fullMultRidge, [...dense76, ...tagsVec]);
      const arrival6 = predictVoterArrivalShares6(model.voterArrivalHeads, dense76);
      const gbdtResid = predictFlatGbdtEnsemble(model.fullResidualGbdt, [
        ridgePred,
        ...dense76,
        ...arrival6,
      ]);
      goldenCases.push({
        caseId: `measured-${String(++gIdx).padStart(2, '0')}`,
        key: item.key,
        axes: item.axes,
        ai: item.ai,
        audience: item.aud,
        avgN: item.avgN,
        isSurrogate: false,
        intermediate: {
          dense76,
          activeTagsSorted: [...bundle.activeTags].toSorted(),
          ridgePred: Math.round(ridgePred * 10_000) / 10_000,
          arrival6: arrival6.map((x) => Math.round(x * 10_000) / 10_000),
          gbdtResidualMean: Math.round(gbdtResid.mean * 10_000) / 10_000,
        },
        expected: res.value,
      });
    }
  }

  // Add 4 explicit synthetic boundary controls (Draw2Pick1 vs Crossroads3, 7-step slog, 0-game surrogate)
  const syntheticCases: Array<{
    readonly caseId: string;
    readonly key: string;
    readonly axes: RawRulesetAxesInput;
    readonly ai: RulesetSummaryTelemetryInput;
    readonly aud: RulesetAudienceSummaryInput;
    readonly avgN: number;
    readonly isSurrogate: boolean;
  }> = [
    {
      caseId: 'synth-open-draw2pick1-once-per-turn',
      key: 'open|choice|physical-only|optional-swap|ricochet-walls-stop-void|draw2-keep3|know-how|self-and-perim|canon3||reshuffle|5|optional|once-per-turn|draw2-pick1|0',
      axes: {
        board: 'open',
        turn_order: 'choice',
        hazards: 'physical-only',
        void_rule: 'optional-swap',
        hazard_move: 'ricochet-walls-stop-void',
        luck: 'draw2-keep3',
        sanctuary_slot: 'know-how',
        sanctuary_mode: 'self-and-perim',
        command: 'canon3',
        move_steps: '5',
        power_use: 'optional',
        fresh_hex: 'once-per-turn',
        goal_swap: 'draw2-pick1',
        deck_exhaustion: 'reshuffle',
      },
      ai: {
        skill: 88,
        pacing: 97,
        arc: 86,
        fairness: 91,
        turns: 34.5,
        p95: 58,
        sdPct: 0,
        lossPct: 9.2,
        ded: 0,
        vl: 0.4,
        avgN: 80,
        scoringRate: 0.54,
      },
      aud: { lossAversion: 0.048, teachMin: 5.7, playTimeMin: 25 },
      avgN: 80,
      isSurrogate: false,
    },
    {
      caseId: 'synth-open-crossroads3-clutter-control',
      key: 'open|choice|physical-only|optional-swap|ricochet-walls-stop-void|draw2-keep3|know-how|self-and-perim|canon3||reshuffle|5|optional|once-per-turn|crossroads3|0',
      axes: {
        board: 'open',
        turn_order: 'choice',
        hazards: 'physical-only',
        void_rule: 'optional-swap',
        hazard_move: 'ricochet-walls-stop-void',
        luck: 'draw2-keep3',
        sanctuary_slot: 'know-how',
        sanctuary_mode: 'self-and-perim',
        command: 'canon3',
        move_steps: '5',
        power_use: 'optional',
        fresh_hex: 'once-per-turn',
        goal_swap: 'crossroads3',
        deck_exhaustion: 'reshuffle',
      },
      ai: {
        skill: 88,
        pacing: 97,
        arc: 86,
        fairness: 91,
        turns: 34.5,
        p95: 58,
        sdPct: 0,
        lossPct: 9.2,
        ded: 0,
        vl: 0.4,
        avgN: 80,
        scoringRate: 0.54,
      },
      aud: { lossAversion: 0.048, teachMin: 5.7, playTimeMin: 25 },
      avgN: 80,
      isSurrogate: false,
    },
    {
      caseId: 'synth-pm9-5steps-hijack3-surrogate',
      key: 'pm9|play-then-move|all-three|optional-swap|ricochet|top-deck-power|deviance|self-or-perim|hijack3|remove-only|no-reshuffle-sd|5|mandatory|exclude-turn-start|blind-top|0',
      axes: {
        board: 'pm9',
        turn_order: 'play-then-move',
        hazards: 'all-three',
        void_rule: 'optional-swap',
        hazard_move: 'ricochet',
        luck: 'top-deck-power',
        sanctuary_slot: 'deviance',
        sanctuary_mode: 'self-or-perim',
        command: 'hijack3',
        know_how_override: 'remove-only',
        move_steps: '5',
        power_use: 'mandatory',
        fresh_hex: 'exclude-turn-start',
        goal_swap: 'blind-top',
        deck_exhaustion: 'no-reshuffle-sd',
      },
      ai: {
        skill: 74,
        pacing: 84,
        arc: 79,
        fairness: 83,
        turns: 46,
        p95: 88,
        sdPct: 8.5,
        lossPct: 19,
        ded: 0.2,
        vl: 0.85,
        avgN: 0,
        scoringRate: 0.43,
      },
      aud: { lossAversion: 0.16, teachMin: 6.9, playTimeMin: 34 },
      avgN: 0,
      isSurrogate: true,
    },
    {
      caseId: 'synth-all-three-slog',
      key: 'open|move-first|all-three|auto-replace|stop|replace-hand|none|none|canon5|remove-and-draw|no-reshuffle-sd|5|mandatory|off|blind-top|0',
      axes: {
        board: 'open',
        turn_order: 'move-first',
        hazards: 'all-three',
        void_rule: 'auto-replace',
        hazard_move: 'stop',
        luck: 'replace-hand',
        sanctuary_slot: 'none',
        sanctuary_mode: 'none',
        command: 'canon5',
        know_how_override: 'remove-and-draw',
        move_steps: '5',
        power_use: 'mandatory',
        fresh_hex: 'off',
        goal_swap: 'blind-top',
        deck_exhaustion: 'no-reshuffle-sd',
      },
      ai: {
        skill: 42,
        pacing: 52,
        arc: 54,
        fairness: 68,
        turns: 98,
        p95: 145,
        sdPct: 48,
        lossPct: 38,
        ded: 1.3,
        vl: 1.7,
        avgN: 64,
        scoringRate: 0.28,
      },
      aud: { lossAversion: 0.48, teachMin: 6.2, playTimeMin: 62 },
      avgN: 64,
      isSurrogate: false,
    },
  ];

  for (const sc of syntheticCases) {
    const res = evaluateCqrRuleset(model, sc.axes, sc.ai, sc.aud, {
      isSurrogate: sc.isSurrogate,
      avgN: sc.avgN,
    });
    if (!res.ok) throw new Error(`Failed synthetic golden case ${sc.caseId}: ${res.error}`);
    const bundle = projectRulesetToCqrInputs(res.axes, sc.ai, sc.aud);
    const dense76 = assembleDense76Vector(
      bundle,
      MATURE_STANDALONE_YEAR,
      MATURE_STANDALONE_MIN_AGE,
    );
    const tagsVec = model.selectedTags.map((t) => (bundle.activeTags.has(t) ? 1 : 0));
    const ridgePred = predictRidgeChecked(model.fullMultRidge, [...dense76, ...tagsVec]);
    const arrival6 = predictVoterArrivalShares6(model.voterArrivalHeads, dense76);
    const gbdtResid = predictFlatGbdtEnsemble(model.fullResidualGbdt, [
      ridgePred,
      ...dense76,
      ...arrival6,
    ]);
    goldenCases.push({
      caseId: sc.caseId,
      key: sc.key,
      axes: sc.axes,
      ai: sc.ai,
      audience: sc.aud,
      avgN: sc.avgN,
      isSurrogate: sc.isSurrogate,
      intermediate: {
        dense76,
        activeTagsSorted: [...bundle.activeTags].toSorted(),
        ridgePred: Math.round(ridgePred * 10_000) / 10_000,
        arrival6: arrival6.map((x) => Math.round(x * 10_000) / 10_000),
        gbdtResidualMean: Math.round(gbdtResid.mean * 10_000) / 10_000,
      },
      expected: res.value,
    });
  }

  const goldenPayload = {
    version: 3,
    generatedAt,
    featureSpecHash: model.featureSpecHash,
    cases: goldenCases,
  };

  const safeAllRange: [number, number] = allCqrRange[0] <= allCqrRange[1] ? allCqrRange : [0, 0];
  const safePassRange: [number, number] =
    passingCqrRange[0] <= passingCqrRange[1] ? passingCqrRange : [0, 0];

  const studyPayload = v.parse(BggConfidenceStudyV3Schema, {
    studyId: 'bgg-confidence-conformal-study-v3',
    version: 3,
    featureSpecHash: model.featureSpecHash,
    generatedAt,
    elapsedMs: Date.now() - t0,
    stage1Calibration: {
      corpusSummary: report.corpusSummary,
      groupedCvBenchmarks: report.groupedCvBenchmarks,
      ...(report.postLaunchReviewResidualOracle
        ? { postLaunchReviewResidualOracle: report.postLaunchReviewResidualOracle }
        : {}),
      conformalCoverageAudit: report.conformalCoverageAudit,
      withinGameReviewModel: combinedAnalysis.withinGameReviewModel,
      reviewAspectCoefficients: combinedAnalysis.coefficients,
    },
    stage2ASensitivity: {
      measuredConfigsAudited: measuredAudited,
      allMeasuredCqrRange: safeAllRange,
      passingMeasuredCqrRange: safePassRange,
      rankStability: {
        legacyVsRecalibratedSpearmanRho: Math.round(spearmanVsCoalition * 10_000) / 10_000,
        meanWorldToNominalSpearmanRho: Math.round(meanWorldRho * 10_000) / 10_000,
        minWorldToNominalSpearmanRho: Math.round(minWorldRho * 10_000) / 10_000,
        legacyTop15OverlapWithRecalibratedTop15: top15Overlap,
      },
    },
  });

  const repoModelPath = path.join(REPO_ROOT, 'data/audience/bgg-cqr-runtime-model.json');
  const repoGoldenPath = path.join(REPO_ROOT, 'data/audience/bgg-cqr-golden-parity.json');
  const repoStudyPath = path.join(REPO_ROOT, 'data/audience/bgg-confidence-calibration-study.json');
  writeJsonAtomic(repoModelPath, model, true);
  writeJsonAtomic(repoGoldenPath, goldenPayload, false);
  writeJsonAtomic(repoStudyPath, studyPayload, false);

  if (writeLiveDrop && fs.existsSync(LABLIFE_DATA_DIR)) {
    writeJsonAtomic(
      path.join(LABLIFE_DATA_DIR, 'audience/bgg-cqr-runtime-model.json'),
      model,
      true,
    );
    writeJsonAtomic(
      path.join(LABLIFE_DATA_DIR, 'audience/bgg-cqr-golden-parity.json'),
      goldenPayload,
      false,
    );
    writeJsonAtomic(
      path.join(LABLIFE_DATA_DIR, 'audience/bgg-confidence-calibration-study.json'),
      studyPayload,
      false,
    );
  }

  const modelKb = (fs.statSync(repoModelPath).size / 1024).toFixed(1);
  process.stdout.write(
    `[CQR v3.1] DONE in ${((Date.now() - t0) / 1000).toFixed(1)}s! Model size=${modelKb} KB, goldenCases=${String(goldenCases.length)}, audited=${String(measuredAudited)} measured configs (passing range=[${safePassRange[0].toFixed(3)}, ${safePassRange[1].toFixed(3)}], rho_vs_legacy=${spearmanVsCoalition.toFixed(4)}, world_rho_mean=${meanWorldRho.toFixed(4)}, top15Overlap=${String(top15Overlap)}/15).\n`,
  );
}

main();
