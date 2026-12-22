import 'server-only';
import { readFileSync, statSync } from 'node:fs';
import * as v from 'valibot';
import type { AiMetrics, AudienceMetrics, ConfigAxes, JointRecord } from '~/lib/domain/schemas';
import { getAudienceDataDir, getDataDir, safeResolve } from './dataRoot';

export const BGG_CQR_RUNTIME_FILENAME = 'bgg-cqr-runtime-model.json';

const clamp = (val: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, val));
const clamp01 = (val: number): number => Math.max(0, Math.min(1, val));
const round3 = (val: number): number => Math.round(val * 1_000) / 1_000;
const round4 = (val: number): number => Math.round(val * 10_000) / 10_000;

const SerializedRidgeWeightsSchema = v.object({
  intercept: v.number(),
  means: v.array(v.number()),
  sds: v.array(v.number()),
  betaStd: v.array(v.number()),
});

type SerializedRidgeWeights = v.InferOutput<typeof SerializedRidgeWeightsSchema>;

export type SerializedTreeNode =
  | { readonly kind: 'leaf'; readonly value: number }
  | {
      readonly kind: 'split';
      readonly featureIdx: number;
      readonly threshold: number;
      readonly left: SerializedTreeNode;
      readonly right: SerializedTreeNode;
    };

const SerializedTreeNodeSchema: v.GenericSchema<SerializedTreeNode> = v.lazy(() =>
  v.union([
    v.object({
      kind: v.literal('leaf'),
      value: v.number(),
    }),
    v.object({
      kind: v.literal('split'),
      featureIdx: v.number(),
      threshold: v.number(),
      left: SerializedTreeNodeSchema,
      right: SerializedTreeNodeSchema,
    }),
  ]),
);

const SerializedGbdtTreeBagSchema = v.object({
  baseValue: v.number(),
  learningRate: v.number(),
  trees: v.array(SerializedTreeNodeSchema),
});

type SerializedGbdtTreeBag = v.InferOutput<typeof SerializedGbdtTreeBagSchema>;

const SerializedQuantileHeadSchema = v.object({
  irlsRidge: SerializedRidgeWeightsSchema,
  gbdtEnsemble: v.array(SerializedGbdtTreeBagSchema),
});

type SerializedQuantileHead = v.InferOutput<typeof SerializedQuantileHeadSchema>;

const WithinGameReviewModelSchema = v.object({
  totalRatingsDemeaned: v.number(),
  totalSubstantiveComments: v.number(),
  apDowntimeBeta: v.number(),
  chaosRandomBeta: v.number(),
  ruleClutterBeta: v.number(),
  flatToothlessBeta: v.number(),
  takeThatMeanBeta: v.number(),
  visualPraiseBeta: v.number(),
  agencyComboBeta: v.number(),
  goodChaosFunBeta: v.number(),
});

type WithinGameReviewModel = v.InferOutput<typeof WithinGameReviewModelSchema>;

export const SerializedBggCqrRuntimeModelSchema = v.variant('version', [
  v.object({
    version: v.literal(1),
    generatedAt: v.string(),
    corpusSize: v.number(),
    standaloneCompetitiveCount: v.number(),
    cvPearsonR: v.number(),
    cvRSquared: v.number(),
    oofCoverage80Pct: v.number(),
    oofCoverage90Pct: v.number(),
    stackAlphaSpline: v.number(),
    cqrPad80Pts: v.number(),
    cqrPad90Pts: v.number(),
    withinGameReviewModel: WithinGameReviewModelSchema,
    fullMultRidge: SerializedRidgeWeightsSchema,
    fullGbdtEnsemble: v.array(SerializedGbdtTreeBagSchema),
    fullQ05Head: SerializedQuantileHeadSchema,
    fullQ10Head: SerializedQuantileHeadSchema,
    fullQ90Head: SerializedQuantileHeadSchema,
    fullQ95Head: SerializedQuantileHeadSchema,
  }),
  v.object({
    version: v.literal(2),
    generatedAt: v.string(),
    corpusSize: v.number(),
    transferCatalogSize: v.number(),
    standaloneCompetitiveCount: v.number(),
    cvPearsonR: v.number(),
    cvRSquared: v.number(),
    oofCoverage80Pct: v.number(),
    oofCoverage90Pct: v.number(),
    stackAlphaSpline: v.number(),
    residualGbdtWeight: v.number(),
    cqrPad80Pts: v.number(),
    cqrPad90Pts: v.number(),
    selectedTags: v.array(v.string()),
    voterArrivalHeads: v.array(SerializedRidgeWeightsSchema),
    withinGameReviewModel: WithinGameReviewModelSchema,
    fullMultRidge: SerializedRidgeWeightsSchema,
    fullGbdtEnsemble: v.array(SerializedGbdtTreeBagSchema),
    fullQ05Head: SerializedQuantileHeadSchema,
    fullQ10Head: SerializedQuantileHeadSchema,
    fullQ90Head: SerializedQuantileHeadSchema,
    fullQ95Head: SerializedQuantileHeadSchema,
  }),
]);

export type SerializedBggCqrRuntimeModel = v.InferOutput<typeof SerializedBggCqrRuntimeModelSchema>;

export interface CqrRecordEvaluation {
  readonly cqrBgg: number;
  readonly cqrCatalogBgg: number;
  readonly cqrExecDelta: number;
  readonly cqr80: [number, number];
  readonly cqr90: [number, number];
  readonly probBgg750: number;
  readonly probBgg785: number;
}

interface DesignVectorInput {
  readonly weight: number;
  readonly playTimeMinutes: number;
  readonly briskPacing: number;
  readonly minPlayers: number;
  readonly maxPlayers: number;
  readonly community2to4Approval: number;
  readonly community5to6Approval: number;
  readonly scaleOverclaim: number;
  readonly livingSpatialMap: number;
  readonly multiUseCardCombo: number;
  readonly directConflictTeeth: number;
  readonly peacefulCozySignal: number;
  readonly agencyControl: number;
  readonly curatedLightTacticalSpark: number;
  readonly arbitraryChaosRisk: number;
  readonly stallApLockoutRisk: number;
  readonly craftVisualPresence: number;
  readonly ergonomicLegibility: number;
  readonly characterSatireWarmth: number;
  readonly sterileNamelessAbstract: number;
  readonly fomoWithheldRisk: number;
  readonly honestExpectationFraming: number;
}

interface ExecutionInput {
  readonly apTurnDragIncidence: number;
  readonly arbitraryChaosIncidence: number;
  readonly ruleClutterIncidence: number;
  readonly flatToothlessIncidence: number;
  readonly meanTakeThatIncidence: number;
  readonly tacticalComboCrispnessCentered: number;
  readonly craftLoopCouplingAlpha: number;
}

function stdNormalCdf(z: number): number {
  const sign = z < 0 ? -1 : 1;
  const x = Math.abs(z) / Math.SQRT2;
  const t = 1 / (1 + 0.3275911 * x);
  const erf =
    1 -
    ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) *
      t *
      Math.exp(-x * x);
  return 0.5 * (1 + sign * erf);
}

function splitNormalExceedance(
  threshold: number,
  mean: number,
  lowerSd: number,
  upperSd: number,
): number {
  const sd = Math.max(0.12, threshold >= mean ? upperSd : lowerSd);
  return 1 - stdNormalCdf((threshold - mean) / sd);
}

function predictRidge(model: SerializedRidgeWeights, x: readonly number[]): number {
  let out = model.intercept;
  for (let j = 0; j < model.betaStd.length; j++) {
    out += model.betaStd[j]! * ((x[j]! - model.means[j]!) / model.sds[j]!);
  }
  return out;
}

function evalTree(node: SerializedTreeNode, x: readonly number[]): number {
  if (node.kind === 'leaf') return node.value;
  return x[node.featureIdx]! <= node.threshold ? evalTree(node.left, x) : evalTree(node.right, x);
}

function predictGbdtEnsemble(
  ensemble: readonly SerializedGbdtTreeBag[],
  x: readonly number[],
): { readonly mean: number; readonly sd: number } {
  let sum = 0;
  const preds = Array.from<number>({ length: ensemble.length });
  for (let b = 0; b < ensemble.length; b++) {
    const bag = ensemble[b]!;
    let acc = bag.baseValue;
    for (let t = 0; t < bag.trees.length; t++) {
      acc += bag.learningRate * evalTree(bag.trees[t]!, x);
    }
    preds[b] = acc;
    sum += acc;
  }
  const m = sum / Math.max(1, ensemble.length);
  let varSum = 0;
  for (let b = 0; b < preds.length; b++) {
    const d = preds[b]! - m;
    varSum += d * d;
  }
  const sd = preds.length > 1 ? Math.sqrt(varSum / (preds.length - 1)) : 0;
  return { mean: m, sd };
}

function predictQuantileHead(
  head: SerializedQuantileHead,
  xm: readonly number[],
  xt: readonly number[],
): number {
  return (
    0.55 * predictRidge(head.irlsRidge, xm) + 0.45 * predictGbdtEnsemble(head.gbdtEnsemble, xt).mean
  );
}

const STANDALONE_2026_GRAPH_AND_TIME: readonly number[] = [0, 0, 0, 0.45, 0.12, 0.25];

function encodeStandaloneV2BaseSpline(d: DesignVectorInput): number[] {
  const coreLoopQuality = clamp(
    0.36 * d.agencyControl +
      0.2 * d.briskPacing +
      0.18 * d.multiUseCardCombo +
      0.16 * d.livingSpatialMap +
      0.18 * d.curatedLightTacticalSpark +
      0.18 * d.community2to4Approval -
      0.38 * d.stallApLockoutRisk -
      0.36 * d.arbitraryChaosRisk,
    -0.4,
    1.2,
  );
  const wCentered = (d.weight - 1.95) / 0.55;
  const conflictCentered = d.directConflictTeeth - 0.35;
  const bigGroupFlag = d.maxPlayers >= 5 ? 1 : 0;
  // Standalone 2026 release era knots (year=2026, minAge=12)
  const k2010 = 1.6;
  const k2017 = 1.125;
  const k2021 = 1.0;
  const ageNorm = 0.5;

  return [
    wCentered,
    (d.playTimeMinutes - 36) / 18,
    Math.log(Math.max(10, d.playTimeMinutes) / 35),
    d.briskPacing,
    bigGroupFlag,
    d.community2to4Approval,
    d.community5to6Approval,
    d.scaleOverclaim,
    d.livingSpatialMap,
    d.multiUseCardCombo,
    d.directConflictTeeth,
    d.peacefulCozySignal,
    d.agencyControl,
    d.curatedLightTacticalSpark,
    d.arbitraryChaosRisk,
    d.stallApLockoutRisk,
    d.craftVisualPresence,
    d.ergonomicLegibility,
    d.characterSatireWarmth,
    d.sterileNamelessAbstract,
    d.fomoWithheldRisk,
    d.honestExpectationFraming,
    coreLoopQuality * d.craftVisualPresence,
    coreLoopQuality * d.characterSatireWarmth,
    d.agencyControl * (1 - d.arbitraryChaosRisk),
    d.briskPacing * (1 - d.stallApLockoutRisk),
    d.directConflictTeeth * bigGroupFlag * (1 - d.community5to6Approval),
    d.directConflictTeeth * d.peacefulCozySignal,
    wCentered * wCentered,
    Math.max(0, d.weight - 2.15),
    Math.max(0, 1.55 - d.weight),
    conflictCentered * conflictCentered,
    d.multiUseCardCombo * d.agencyControl,
    d.sterileNamelessAbstract * (1 - d.agencyControl),
    1.0,
    k2010,
    k2017,
    k2021,
    k2017 * wCentered,
    k2017 * d.directConflictTeeth,
    ageNorm,
    0,
    0,
    0,
    0,
    0,
    0,
  ];
}

function predictVoterArrivalShares6(
  heads: readonly SerializedRidgeWeights[],
  arrivalInput: readonly number[],
): number[] {
  const raw6 = heads.map((h) => clamp(predictRidge(h, arrivalInput), 0.01, 0.85));
  const sum = raw6.reduce((a, b) => a + b, 0);
  return raw6.map((val) => val / Math.max(1e-9, sum));
}

function buildLabyrinthLifeTagSet(axes: ConfigAxes, knowHowMode: string): ReadonlySet<string> {
  const tags = new Set<string>([
    'm:Hexagon Grid',
    'm:Tile Placement',
    'm:Connections',
    'm:Map Addition',
    'm:Map Deformation',
    'm:Multi-Use Cards',
    'm:Hand Management',
    'm:Variable Player Powers',
    'm:Chaining',
    'm:Take That',
    'm:Race',
    'm:Grid Movement',
    'c:Abstract Strategy',
    'c:Card Game',
    'c:Maze',
    'c:Humor',
    'f:Components: Hexagonal Tiles',
    'f:Components: Multi-Use Cards',
  ]);
  if (axes.board === 'open') tags.add('m:Modular Board');
  if (knowHowMode !== 'sanctuary') tags.add('m:Map Reduction');
  return tags;
}

function encodeStandaloneMultSpline(d: DesignVectorInput): number[] {
  const coreLoopQuality = clamp(
    0.36 * d.agencyControl +
      0.2 * d.briskPacing +
      0.18 * d.multiUseCardCombo +
      0.16 * d.livingSpatialMap +
      0.18 * d.curatedLightTacticalSpark +
      0.18 * d.community2to4Approval -
      0.38 * d.stallApLockoutRisk -
      0.36 * d.arbitraryChaosRisk,
    -0.4,
    1.2,
  );
  const wCentered = (d.weight - 1.95) / 0.55;
  const conflictCentered = d.directConflictTeeth - 0.35;
  const bigGroupFlag = d.maxPlayers >= 5 ? 1 : 0;

  return [
    wCentered,
    (d.playTimeMinutes - 36) / 18,
    d.briskPacing,
    bigGroupFlag,
    d.community2to4Approval,
    d.community5to6Approval,
    d.scaleOverclaim,
    d.livingSpatialMap,
    d.multiUseCardCombo,
    d.directConflictTeeth,
    d.peacefulCozySignal,
    d.agencyControl,
    d.curatedLightTacticalSpark,
    d.arbitraryChaosRisk,
    d.stallApLockoutRisk,
    d.craftVisualPresence,
    d.ergonomicLegibility,
    d.characterSatireWarmth,
    d.sterileNamelessAbstract,
    d.fomoWithheldRisk,
    d.honestExpectationFraming,
    // 11 multiplicative & spline interactions
    coreLoopQuality * d.craftVisualPresence,
    coreLoopQuality * d.characterSatireWarmth,
    d.agencyControl * (1 - d.arbitraryChaosRisk),
    d.briskPacing * (1 - d.stallApLockoutRisk),
    d.directConflictTeeth * bigGroupFlag * (1 - d.community5to6Approval),
    d.directConflictTeeth * d.peacefulCozySignal,
    wCentered * wCentered,
    Math.max(0, d.weight - 2.15),
    conflictCentered * conflictCentered,
    d.multiUseCardCombo * d.agencyControl,
    d.sterileNamelessAbstract * (1 - d.agencyControl),
    // 7 standalone 2026 competitive covariates (releaseEra=1.0, all survivorship flags=0)
    1.0,
    0,
    0,
    0,
    0,
    0,
    0,
  ];
}

function encodeStandaloneTree(d: DesignVectorInput): number[] {
  const coreLoopQuality =
    0.36 * d.agencyControl +
    0.2 * d.briskPacing +
    0.18 * d.multiUseCardCombo +
    0.16 * d.livingSpatialMap +
    0.18 * d.curatedLightTacticalSpark +
    0.18 * d.community2to4Approval -
    0.38 * d.stallApLockoutRisk -
    0.36 * d.arbitraryChaosRisk;

  return [
    d.weight,
    d.playTimeMinutes,
    d.briskPacing,
    d.minPlayers,
    d.maxPlayers,
    d.community2to4Approval,
    d.community5to6Approval,
    d.scaleOverclaim,
    d.livingSpatialMap,
    d.multiUseCardCombo,
    d.directConflictTeeth,
    d.peacefulCozySignal,
    d.agencyControl,
    d.curatedLightTacticalSpark,
    d.arbitraryChaosRisk,
    d.stallApLockoutRisk,
    d.craftVisualPresence,
    d.ergonomicLegibility,
    d.characterSatireWarmth,
    d.sterileNamelessAbstract,
    d.fomoWithheldRisk,
    d.honestExpectationFraming,
    coreLoopQuality,
    coreLoopQuality * d.craftVisualPresence,
    d.agencyControl * (1 - d.arbitraryChaosRisk),
    1.0,
    0,
    0,
    0,
    0,
    0,
    0,
  ];
}

function computeExecutionDeltaPts(exec: ExecutionInput, rm: WithinGameReviewModel): number {
  const dAp = clamp(exec.apTurnDragIncidence, 0, 1) - 0.08;
  const dChaos = clamp(exec.arbitraryChaosIncidence, 0, 1) - 0.12;
  const dClutter = clamp(exec.ruleClutterIncidence, 0, 1) - 0.08;
  const dFlat = clamp(exec.flatToothlessIncidence, 0, 1) - 0.03;
  const dMean = Math.max(0, clamp(exec.meanTakeThatIncidence, 0, 1) - 0.18);
  const crisp = clamp(exec.tacticalComboCrispnessCentered, -0.5, 0.5);
  const alpha = clamp01(exec.craftLoopCouplingAlpha);

  const direct =
    rm.apDowntimeBeta * dAp +
    rm.chaosRandomBeta * dChaos +
    rm.ruleClutterBeta * dClutter +
    rm.flatToothlessBeta * dFlat +
    rm.takeThatMeanBeta * dMean +
    (rm.agencyComboBeta + 0.25 * rm.goodChaosFunBeta) * crisp;

  const excessDefectLoad = clamp01(
    0.32 * Math.max(0, dChaos) +
      0.28 * Math.max(0, dAp) +
      0.22 * Math.max(0, dFlat) +
      0.18 * Math.max(0, dClutter),
  );
  const craftCancel = -alpha * (1.25 * Math.max(0, rm.visualPraiseBeta)) * excessDefectLoad;
  const compoundCollapse = -0.55 * Math.max(0, excessDefectLoad - 0.24) ** 1.35;

  return round4(direct + craftCancel + compoundCollapse);
}

function resolveHazardChannels(hazards: string): {
  readonly negMismatch: number;
  readonly negDeadEnd: number;
  readonly negVoid: number;
} {
  switch (hazards) {
    case 'canonical':
      return { negMismatch: 1, negDeadEnd: 1, negVoid: 0 };
    case 'all-three':
      return { negMismatch: 1, negDeadEnd: 1, negVoid: 1 };
    case 'mismatch-only':
      return { negMismatch: 1, negDeadEnd: 0, negVoid: 0 };
    case 'physical-only':
      return { negMismatch: 0, negDeadEnd: 1, negVoid: 1 };
    case 'dead-end-only':
      return { negMismatch: 0, negDeadEnd: 1, negVoid: 0 };
    case 'mismatch-void':
      return { negMismatch: 1, negDeadEnd: 0, negVoid: 1 };
    case 'void-only':
      return { negMismatch: 0, negDeadEnd: 0, negVoid: 1 };
    case 'zero-stakes':
      return { negMismatch: 0, negDeadEnd: 0, negVoid: 0 };
    default:
      return { negMismatch: 0, negDeadEnd: 1, negVoid: 1 };
  }
}

function estimatePollApprovals(
  axes: ConfigAxes,
  ai: AiMetrics,
  skillLift: number,
  audiencePoll: AudienceMetrics['poll'],
): {
  readonly approval2to4: number;
  readonly approval5to6: number;
  readonly sweetMax: number;
  readonly fineSeatCurve: readonly number[];
} {
  const isChoice = axes.turn_order === 'choice';
  const isPlaymat = axes.board !== 'open';
  const isActiveCmd =
    axes.command.startsWith('canon') ||
    axes.command.startsWith('pos') ||
    axes.command.startsWith('hijack');
  const baseSec = (isChoice ? 31 : 26) + (isPlaymat ? -1.5 : 0);
  const sdFrac = clamp01(ai.sdPct / 100);

  let sum24 = 0;
  let sum56 = 0;
  let sweetMax = 2;
  const bestShares: number[] = [0];
  const notRecShares: number[] = [0.98];

  const pollMap = new Map<number, AudienceMetrics['poll'][number]>();
  for (const row of audiencePoll) pollMap.set(row.p, row);

  for (const pCount of [2, 3, 4, 5, 6] as const) {
    const existing = pollMap.get(pCount);
    let best = 0;
    let rec = 0;
    let notRec = 0;
    if (existing) {
      best = existing.best;
      rec = existing.rec;
      notRec = existing.notRec;
    } else {
      const secPerTurn = baseSec + Math.max(0, pCount - 3) * 1.8;
      const min = Math.round(clamp((ai.turns * secPerTurn * 1.25) / 60, 10, 120));
      const waitSec = Math.round((pCount - 1) * secPerTurn);
      const downtimePen = clamp((waitSec - 125) / 110, 0, 1);
      const durationPen = clamp((min - 45) / 40, 0, 1);
      const sdPen = clamp(1.8 * sdFrac, 0, 1);
      const twoPSolitaire = pCount === 2 ? 0.11 : 0;
      const crowdChaos = pCount >= 5 ? 0.12 * (pCount - 4) * (isActiveCmd ? 1.25 : 0.85) : 0;

      const quality = clamp(
        0.78 +
          0.22 * skillLift -
          0.34 * downtimePen -
          0.24 * durationPen -
          0.48 * sdPen -
          twoPSolitaire -
          crowdChaos,
        0.04,
        0.96,
      );
      notRec = clamp((1 - quality) * 100 * 0.92, 2, 92);
      const remaining = 100 - notRec;
      const bestShare = clamp(
        (quality - 0.42) * 1.35 * (pCount === 3 || pCount === 4 ? 1.12 : 0.85),
        0.05,
        0.76,
      );
      best = remaining * bestShare;
      rec = Math.max(0, 100 - notRec - best);
    }
    if (best + rec >= 68) sweetMax = Math.max(sweetMax, pCount);
    const score = clamp01((best + 0.8 * rec) / 100);
    if (pCount <= 4) sum24 += score;
    else sum56 += score;
    bestShares.push(round4(clamp01(best / 100)));
    notRecShares.push(round4(clamp01(notRec / 100)));
  }

  return {
    approval2to4: sum24 / 3,
    approval5to6: sum56 / 2,
    sweetMax,
    fineSeatCurve: [...bestShares, ...notRecShares, 0],
  };
}

function projectRecordToCqrInputs(
  axes: ConfigAxes,
  ai: AiMetrics,
  audience: AudienceMetrics,
): {
  readonly design: DesignVectorInput;
  readonly execution: ExecutionInput;
  readonly fineSeatCurve: readonly number[];
  readonly cohortSummary4: readonly number[];
  readonly activeTags: ReadonlySet<string>;
} {
  const isChoiceTurn = axes.turn_order === 'choice';
  const hasSanctuary = axes.sanctuary_slot === 'know-how' || axes.sanctuary_slot === 'deviance';
  const infinitePlaymat = axes.board !== 'open';
  const haz = resolveHazardChannels(axes.hazards);
  const negChannels =
    (haz.negMismatch > 0 ? 1 : 0) + (haz.negDeadEnd > 0 ? 1 : 0) + (haz.negVoid > 0 ? 1 : 0);
  const deductionMagSum = haz.negMismatch + haz.negDeadEnd + haz.negVoid;

  const knowHowMode =
    axes.sanctuary_slot === 'know-how'
      ? 'sanctuary'
      : axes.sanctuary_slot === 'deviance'
        ? axes.know_how_override === 'remove-only'
          ? 'remove-only'
          : 'remove-and-draw'
        : axes.know_how_override === 'remove-and-draw'
          ? 'remove-and-draw'
          : 'remove-only';

  const sdFrac = clamp01(ai.sdPct / 100);
  const meanSuddenDeath = 0.9 * sdFrac;
  const meanDeadlock = 0.1 * sdFrac;
  const meanFizzle = clamp(0.1 - 0.075 * (ai.fairness / 100), 0.015, 0.14);
  const empiricalSkillSignal = clamp(0.16 + 0.62 * (ai.skill / 100), 0.08, 0.88);
  const lossFrac = clamp01(ai.lossPct / 100);
  const meanHazards = Math.max(0.4, lossFrac * ai.turns);

  const baseSecPerTurn = (isChoiceTurn ? 43 : 36) + (infinitePlaymat ? -2 : 0);
  const playTimeMinutes = Math.round(clamp((ai.turns * baseSecPerTurn) / 60, 10, 120));
  const briskPacingProfile = clamp01(1 - Math.max(0, playTimeMinutes - 24) / 65);
  const briskPacingDeconf = round4(clamp01(1 - Math.max(0, playTimeMinutes - 22) / 68));

  const excessLiveVoidPer100t = Math.max(0, ai.vl - 0.58);
  const wallDodgeTerm = 0.16 * clamp(ai.ded / 1.1, 0, 1.6);
  const liveVoidExploitTerm = 0.22 * clamp(excessLiveVoidPer100t / 1.0, 0, 1.6);
  const scaledExploitPenalty = clamp(wallDodgeTerm + liveVoidExploitTerm, 0, 0.45);

  const scaledFlatnessPenalty =
    haz.negDeadEnd === 0 && haz.negMismatch === 0 && haz.negVoid === 0
      ? 0.36
      : haz.negDeadEnd === 0 && haz.negMismatch === 0
        ? 0.25
        : haz.negDeadEnd === 0
          ? 0.12
          : haz.negVoid === 0 && haz.negMismatch === 0
            ? 0.03
            : 0;

  const scaledLossPenalty = clamp(audience.lossAversion, 0, 0.95);
  const { approval2to4, approval5to6, sweetMax, fineSeatCurve } = estimatePollApprovals(
    axes,
    ai,
    empiricalSkillSignal,
    audience.poll,
  );
  const scaleOverclaim = round4(clamp01(Math.max(0, 6 - sweetMax) / 4));

  const weight = round4(
    clamp(
      1.5 +
        0.025 * 16 +
        (isChoiceTurn ? 0.13 : 0) +
        (hasSanctuary ? 0.04 : 0) +
        0.03 * Math.min(2, negChannels) +
        (infinitePlaymat ? 0.02 : 0),
      1.2,
      3.2,
    ),
  );

  const luckFilterBonus =
    axes.luck === 'draw2-keep3' || axes.luck === 'draw3-keep3'
      ? 0.05
      : axes.luck === 'top-deck-power'
        ? 0.02
        : 0;
  const basePlaymatSpatial = axes.board === 'open' ? 0.94 : axes.board === 'pm9' ? 0.93 : 0.9;
  const freshHexSpatialBonus = axes.fresh_hex === 'once-per-turn' ? 0.015 : 0;
  const livingSpatialMap = round4(
    clamp(
      basePlaymatSpatial +
        freshHexSpatialBonus -
        0.34 * scaledExploitPenalty -
        0.42 * scaledFlatnessPenalty,
      0.35,
      0.96,
    ),
  );

  const fullRicochetBlindVoidPenalty =
    axes.hazard_move === 'ricochet' && (haz.negVoid > 0 || axes.void_rule !== 'keep-goal')
      ? -0.018
      : 0;
  const zeroPointWallBounceSoftness =
    (axes.hazard_move === 'ricochet-walls-stop-void' || axes.hazard_move === 'ricochet') &&
    haz.negDeadEnd === 0
      ? -0.025
      : 0;
  const optionalPowerBonus = axes.power_use === 'optional' ? 0.02 : 0;
  const freshHexAgencyBonus =
    axes.fresh_hex === 'once-per-turn' ? 0.02 : axes.fresh_hex === 'exclude-turn-start' ? 0.01 : 0;
  const goalSwapAgencyBonus =
    axes.void_rule === 'optional-swap'
      ? axes.goal_swap === 'draw2-pick1'
        ? 0.03
        : axes.goal_swap === 'crossroads3'
          ? 0.035
          : 0
      : 0;

  const agencyControl = round4(
    clamp(
      0.42 +
        0.38 * empiricalSkillSignal +
        (isChoiceTurn ? 0.07 : 0) +
        (hasSanctuary ? 0.08 : 0) +
        optionalPowerBonus +
        freshHexAgencyBonus +
        goalSwapAgencyBonus +
        luckFilterBonus +
        fullRicochetBlindVoidPenalty +
        zeroPointWallBounceSoftness -
        0.35 * meanSuddenDeath -
        0.25 * meanFizzle -
        0.16 * scaledLossPenalty -
        0.36 * scaledExploitPenalty -
        0.38 * scaledFlatnessPenalty,
      0.08,
      0.98,
    ),
  );

  const excessLiveVoidRatio = clamp(excessLiveVoidPer100t / 1.0, 0, 1.8);
  const teachExtra = Math.max(0, audience.teachMin - 4.64);
  const unprintedExceptionLegibilityTax =
    (knowHowMode === 'remove-and-draw' ? 0.032 : 0) +
    (axes.hazard_move === 'ricochet-walls-stop-void' ? 0.014 : 0);
  const unprintedExceptionHesitationTax =
    (knowHowMode === 'remove-and-draw' ? 0.016 : 0) + (negChannels >= 3 ? 0.024 : 0);
  const goalSwapApTax =
    axes.void_rule === 'optional-swap' && axes.goal_swap === 'crossroads3' ? 0.04 : 0;

  const stallApLockoutRisk = round4(
    clamp(
      0.04 +
        0.55 * meanDeadlock +
        0.38 * meanSuddenDeath +
        0.28 * clamp((ai.turns - 38) / 26, 0, 1) +
        0.32 * scaledLossPenalty +
        0.05 * Math.max(0, deductionMagSum - 1) * clamp(meanHazards / 6, 0, 1) +
        0.07 * Math.max(0, 5 - sweetMax) +
        0.14 * excessLiveVoidRatio +
        goalSwapApTax +
        unprintedExceptionHesitationTax,
      0.02,
      0.95,
    ),
  );

  const isPosCmd = axes.command.includes('pos');
  const isTargetCmd = axes.command.startsWith('target');
  const isHijackCmd = axes.command.startsWith('hijack');
  const commandSharpness = isPosCmd ? 0.14 : isHijackCmd ? 0.22 : isTargetCmd ? 0.2 : 0.28;
  const theftSharpness = 0.12 + 0.08 + (axes.sanctuary_slot === 'deviance' ? 0 : 0.08);
  const wallTrapTeethFactor =
    scaledFlatnessPenalty >= 0.3
      ? 0.56
      : scaledFlatnessPenalty >= 0.2
        ? 0.68
        : scaledFlatnessPenalty >= 0.1
          ? 0.86
          : 1;
  const directConflictTeeth = round4(
    clamp((0.24 + commandSharpness + theftSharpness) * wallTrapTeethFactor, 0.08, 0.95),
  );
  const peacefulCozySignal = round4(clamp(0.08 + 1.55 * scaledFlatnessPenalty, 0.08, 0.72));

  const isCmd5Active = !isTargetCmd && !isHijackCmd && axes.command.endsWith('5');
  const topDeckChaosTax = axes.luck === 'top-deck-power' ? 0.025 : 0;
  const hijackChaosTax = isHijackCmd ? 0.015 : 0;
  const goalSwapChaosDelta =
    axes.void_rule === 'optional-swap'
      ? axes.goal_swap === 'draw2-pick1'
        ? -0.015
        : axes.goal_swap === 'crossroads3'
          ? -0.02
          : 0
      : 0;
  const arbitraryChaosRisk = round4(
    clamp(
      0.08 +
        0.32 * meanSuddenDeath +
        0.22 * scaledLossPenalty +
        0.32 * scaledExploitPenalty +
        (hasSanctuary ? 0 : 0.09) +
        (isCmd5Active ? 0.07 : 0) +
        hijackChaosTax +
        topDeckChaosTax +
        goalSwapChaosDelta -
        luckFilterBonus,
      0.03,
      0.88,
    ),
  );

  const coreLoopHealth = clamp01(
    0.45 * agencyControl +
      0.25 * briskPacingProfile +
      0.3 * livingSpatialMap -
      0.35 * stallApLockoutRisk -
      0.28 * arbitraryChaosRisk,
  );
  const craftLoopCouplingAlpha = 0.5;
  const couplingMultiplier =
    1 - craftLoopCouplingAlpha * (1 - clamp(0.35 + 0.72 * coreLoopHealth, 0.35, 1.05));
  const playmatTableBonus = infinitePlaymat ? 0.03 : 0;
  const effectiveCraft = clamp((0.9 + playmatTableBonus) * couplingMultiplier, 0.15, 0.98);
  const alignedCraft = round4(clamp(0.12 + 0.84 * effectiveCraft, 0.12, 0.92));
  const characterSatireWarmth = round4(clamp(0.84 * (0.5 + 0.5 * couplingMultiplier), 0.15, 0.96));
  const multiUseCardCombo = round4(clamp(0.72 + 0.012 * 16, 0.4, 0.95));

  const curatedLightTacticalSpark = round4(
    clamp01(
      briskPacingDeconf *
        (0.32 * multiUseCardCombo +
          0.26 * agencyControl +
          0.22 * alignedCraft +
          0.16 * characterSatireWarmth),
    ),
  );

  const ergonomicLegibility = round4(
    clamp(0.91 + playmatTableBonus * 0.5 - unprintedExceptionLegibilityTax, 0.2, 0.98),
  );

  const ruleClutterIncidence = round4(
    clamp01(
      0.03 +
        0.11 * teachExtra +
        2.2 * unprintedExceptionLegibilityTax +
        (negChannels >= 3 ? 0.14 : 0),
    ),
  );
  const flatToothlessIncidence = round4(
    clamp01(1.15 * scaledFlatnessPenalty + (haz.negDeadEnd === 0 && haz.negVoid === 0 ? 0.12 : 0)),
  );
  const tacticalComboCrispnessCentered = round4(
    clamp(
      empiricalSkillSignal -
        0.58 +
        1.1 * luckFilterBonus +
        (isChoiceTurn ? 0.06 : -0.06) +
        (hasSanctuary ? 0.05 : -0.05) -
        0.4 * meanFizzle -
        0.3 * meanSuddenDeath,
      -0.45,
      0.45,
    ),
  );

  const cohortSummary4 = [
    round4((audience.coreBgg - 7.0) / 0.8),
    round4((audience.addrBgg - 7.0) / 0.8),
    round4((audience.buyerBgg - 7.0) / 0.8),
    round4(clamp(audience.churnPct / 100 / 0.1, 0, 1.5)),
  ];

  return {
    design: {
      weight,
      playTimeMinutes,
      briskPacing: briskPacingDeconf,
      minPlayers: 2,
      maxPlayers: 6,
      community2to4Approval: round4(approval2to4),
      community5to6Approval: round4(approval5to6),
      scaleOverclaim,
      livingSpatialMap,
      multiUseCardCombo,
      directConflictTeeth,
      peacefulCozySignal,
      agencyControl,
      curatedLightTacticalSpark,
      arbitraryChaosRisk,
      stallApLockoutRisk,
      craftVisualPresence: alignedCraft,
      ergonomicLegibility,
      characterSatireWarmth,
      sterileNamelessAbstract: 0,
      fomoWithheldRisk: 0,
      honestExpectationFraming: 0.94,
    },
    execution: {
      apTurnDragIncidence: stallApLockoutRisk,
      arbitraryChaosIncidence: round4(
        clamp01(
          arbitraryChaosRisk +
            0.12 * excessLiveVoidRatio +
            (fullRicochetBlindVoidPenalty < 0 ? 0.035 : 0),
        ),
      ),
      ruleClutterIncidence,
      flatToothlessIncidence,
      meanTakeThatIncidence: round4(clamp01(directConflictTeeth * (hasSanctuary ? 0.42 : 0.78))),
      tacticalComboCrispnessCentered,
      craftLoopCouplingAlpha,
    },
    fineSeatCurve,
    cohortSummary4,
    activeTags: buildLabyrinthLifeTagSet(axes, knowHowMode),
  };
}

export function scoreJointRecordCqr(
  rec: JointRecord,
  model: SerializedBggCqrRuntimeModel,
): CqrRecordEvaluation {
  const { design, execution, fineSeatCurve, cohortSummary4, activeTags } = projectRecordToCqrInputs(
    rec.axes,
    rec.ai,
    rec.audience,
  );

  let catalogBgg = 0;
  let rawQ10 = 0;
  let rawQ90 = 0;
  let rawQ05 = 0;
  let rawQ95 = 0;
  let modelDisagreementPad = 0;

  switch (model.version) {
    case 1: {
      const xm = encodeStandaloneMultSpline(design);
      const xt = encodeStandaloneTree(design);
      const splinePred = predictRidge(model.fullMultRidge, xm);
      const gbdtPred = predictGbdtEnsemble(model.fullGbdtEnsemble, xt);
      catalogBgg =
        model.stackAlphaSpline * splinePred + (1 - model.stackAlphaSpline) * gbdtPred.mean;
      rawQ10 = Math.min(predictQuantileHead(model.fullQ10Head, xm, xt), catalogBgg - 0.08);
      rawQ90 = Math.max(predictQuantileHead(model.fullQ90Head, xm, xt), catalogBgg + 0.08);
      rawQ05 = Math.min(predictQuantileHead(model.fullQ05Head, xm, xt), rawQ10 - 0.04);
      rawQ95 = Math.max(predictQuantileHead(model.fullQ95Head, xm, xt), rawQ90 + 0.04);
      modelDisagreementPad = 0.22 * Math.abs(splinePred - gbdtPred.mean) + 0.5 * gbdtPred.sd;
      break;
    }
    case 2: {
      const baseSpline47 = encodeStandaloneV2BaseSpline(design);
      const arrival6 = predictVoterArrivalShares6(model.voterArrivalHeads, [
        ...baseSpline47,
        ...cohortSummary4,
      ]);
      const tagsVec = model.selectedTags.map((t) => (activeTags.has(t) ? 1 : 0));
      const halo6 = [0, 0, 0, 0, 0, 0];
      const xm = [
        ...baseSpline47,
        ...fineSeatCurve,
        ...STANDALONE_2026_GRAPH_AND_TIME,
        ...cohortSummary4,
        ...tagsVec,
        ...arrival6,
        ...halo6,
      ];
      const splinePred = predictRidge(model.fullMultRidge, xm);
      const xt = [
        splinePred,
        ...baseSpline47,
        ...fineSeatCurve,
        ...STANDALONE_2026_GRAPH_AND_TIME,
        ...cohortSummary4,
        ...arrival6,
        ...halo6,
      ];
      const gbdtResid = predictGbdtEnsemble(model.fullGbdtEnsemble, xt);
      catalogBgg = splinePred + model.residualGbdtWeight * gbdtResid.mean;
      rawQ10 = Math.min(predictQuantileHead(model.fullQ10Head, xt, xt), catalogBgg - 0.08);
      rawQ90 = Math.max(predictQuantileHead(model.fullQ90Head, xt, xt), catalogBgg + 0.08);
      rawQ05 = Math.min(predictQuantileHead(model.fullQ05Head, xt, xt), rawQ10 - 0.04);
      rawQ95 = Math.max(predictQuantileHead(model.fullQ95Head, xt, xt), rawQ90 + 0.04);
      modelDisagreementPad =
        0.22 * Math.abs(model.residualGbdtWeight * gbdtResid.mean) + 0.5 * gbdtResid.sd;
      break;
    }
    default: {
      const exhaustive: never = model;
      throw new Error(`Unsupported CQR runtime model: ${String(exhaustive)}`);
    }
  }
  const execDelta = computeExecutionDeltaPts(execution, model.withinGameReviewModel);
  const meanBgg = catalogBgg + execDelta;

  const epLo80 = rawQ10 - model.cqrPad80Pts - 0.75 * modelDisagreementPad + execDelta;
  const epHi80 = rawQ90 + model.cqrPad80Pts + 0.75 * modelDisagreementPad + execDelta;
  const epLo90 = rawQ05 - model.cqrPad90Pts - modelDisagreementPad + execDelta;
  const epHi90 = rawQ95 + model.cqrPad90Pts + modelDisagreementPad + execDelta;

  // Combine Stage-1 CQR epistemic intervals with Stage-2A bridge + finite-sample sim uncertainty in quadrature
  const bridgeSd = 0.052 + 0.075 * Math.abs(execDelta);
  const isSurrogate = rec.bayes?.source === 'surrogate' || rec.ai.avgN === 0;
  const simBggSd = isSurrogate
    ? Math.max(
        0.09,
        rec.bayes ? (0.5 * (rec.bayes.bggCi90[1] - rec.bayes.bggCi90[0])) / 1.64485 : 0.12,
      )
    : 0.09 / Math.sqrt(Math.max(4, rec.ai.avgN));

  const extraVar = bridgeSd * bridgeSd + simBggSd * simBggSd;
  const lowerSd80 = Math.sqrt((Math.max(0.1, meanBgg - epLo80) / 1.28155) ** 2 + extraVar);
  const upperSd80 = Math.sqrt((Math.max(0.1, epHi80 - meanBgg) / 1.28155) ** 2 + extraVar);
  const lowerSd90 = Math.sqrt((Math.max(0.12, meanBgg - epLo90) / 1.64485) ** 2 + extraVar);
  const upperSd90 = Math.sqrt((Math.max(0.12, epHi90 - meanBgg) / 1.64485) ** 2 + extraVar);

  const cqr80: [number, number] = [
    round3(meanBgg - 1.28155 * lowerSd80),
    round3(meanBgg + 1.28155 * upperSd80),
  ];
  const cqr90: [number, number] = [
    round3(meanBgg - 1.64485 * lowerSd90),
    round3(meanBgg + 1.64485 * upperSd90),
  ];

  const probBgg750 = round4(splitNormalExceedance(7.5, meanBgg, lowerSd90, upperSd90));
  const probBgg785 = round4(splitNormalExceedance(7.85, meanBgg, lowerSd90, upperSd90));

  return {
    cqrBgg: round3(meanBgg),
    cqrCatalogBgg: round3(catalogBgg),
    cqrExecDelta: round3(execDelta),
    cqr80,
    cqr90,
    probBgg750,
    probBgg785,
  };
}

let cachedModelEntry: {
  readonly path: string;
  readonly mtimeMs: number;
  readonly model: SerializedBggCqrRuntimeModel;
} | null = null;

export function getLoadedCqrRuntimeModel(
  overridePath?: string,
): SerializedBggCqrRuntimeModel | null {
  const candidates = overridePath
    ? [overridePath]
    : [
        safeResolve(getDataDir(), `audience/${BGG_CQR_RUNTIME_FILENAME}`),
        safeResolve(getDataDir(), BGG_CQR_RUNTIME_FILENAME),
        safeResolve(getAudienceDataDir(), BGG_CQR_RUNTIME_FILENAME),
      ].filter((p): p is string => p !== null);

  for (const fullPath of candidates) {
    try {
      const st = statSync(fullPath);
      if (
        cachedModelEntry &&
        cachedModelEntry.path === fullPath &&
        cachedModelEntry.mtimeMs === st.mtimeMs
      ) {
        return cachedModelEntry.model;
      }
      const parsed = v.safeParse(
        SerializedBggCqrRuntimeModelSchema,
        JSON.parse(readFileSync(fullPath, 'utf8')),
      );
      if (parsed.success) {
        cachedModelEntry = {
          path: fullPath,
          mtimeMs: st.mtimeMs,
          model: parsed.output,
        };
        return parsed.output;
      }
    } catch {
      // try next candidate path
    }
  }
  return null;
}

export function enrichRecordWithCqr(
  rec: JointRecord,
  model: SerializedBggCqrRuntimeModel | null = getLoadedCqrRuntimeModel(),
): JointRecord {
  if (!model) return rec;
  const cqr = scoreJointRecordCqr(rec, model);
  return {
    ...rec,
    audience: {
      ...rec.audience,
      ...cqr,
    },
  };
}
