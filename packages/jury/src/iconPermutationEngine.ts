import * as v from 'valibot';
import { HEX_ROTATION_DEGREES } from './iconSystemAudit';

export const ICON_AUTHOR_MODELS = ['astra', 'fable', 'carbon', 'carbon_baseline'] as const;
export type IconAuthorModel = (typeof ICON_AUTHOR_MODELS)[number];

/**
 * Canonical 8 OKLCH Bold + Pastel Hue Pairs (`canonical.json`), ordered sequentially around
 * the color wheel so matching hues always sit adjacent in the 16-pentagon explorer grid.
 */
export const HUE_PAIRED_POWER_ORDER = [
  'lust',
  'deviance',
  'charm',
  'philosophy',
  'brawn',
  'logic',
  'creativity',
  'wit',
  'greed',
  'luck',
  'gusto',
  'know-how',
  'command',
  'stealth',
  'faith',
  'curiosity',
] as const;

export type CanonicalPowerName = (typeof HUE_PAIRED_POWER_ORDER)[number];

export const IconPrintPhysicsSchema = v.object({
  inkCoverageRatio: v.number(),
  aspectRatio: v.number(),
  erosionSurvival: v.number(),
  counterSurvival: v.number(),
  enclosedCounterCount: v.number(),
  pentagonTipClearance: v.number(),
  inkDensityScore: v.number(),
  printSurvivabilityScore: v.number(),
});

export type IconPrintPhysics = v.InferOutput<typeof IconPrintPhysicsSchema>;

export const IconModelJuryScoreSchema = v.object({
  semanticFit: v.number(),
  bauhausCraft: v.number(),
  tabletopLegibility: v.number(),
  compositeRaw10: v.number(),
  zScore: v.number(),
});

export type IconModelJuryScore = v.InferOutput<typeof IconModelJuryScoreSchema>;

export const DecisionModelEvalSchema = v.object({
  probTruePower120: v.number(),
  probTruePower240: v.number(),
  meanTruePowerPosterior: v.number(),
  top1Power120: v.string(),
  top1Power240: v.string(),
  worstConfuserPower: v.string(),
  worstConfuserProb: v.number(),
  shannonClarity: v.number(),
  stampCraftScore01: v.number(),
  compositeDecision01: v.number(),
});

export type DecisionModelEval = v.InferOutput<typeof DecisionModelEvalSchema>;

export const SOLIDITY_DIAGNOSIS_VALUES = ['too_hollow', 'articulated_solid', 'too_solid'] as const;
export type SolidityDiagnosis = (typeof SOLIDITY_DIAGNOSIS_VALUES)[number];

export const IconOpticalBalanceSchema = v.object({
  boxWidth: v.number(),
  boxHeight: v.number(),
  longToShortRatio: v.number(),
  boxCoverage: v.number(),
  maxInscribedRadius: v.number(),
  p90InkDepth: v.number(),
  meanInkDepth: v.number(),
  solidityDiagnosis: v.picklist(SOLIDITY_DIAGNOSIS_VALUES),
  scaleMultiplier: v.number(),
  dx: v.number(),
  dy: v.number(),
  rawOpticalMass: v.number(),
  balancedOpticalMass: v.number(),
  perceptualWeight: v.optional(v.number()),
  topBlurbClearance: v.number(),
  vWallClearance: v.number(),
});

export type IconOpticalBalance = v.InferOutput<typeof IconOpticalBalanceSchema>;

export const EmpiricalPlayerIconScoreSchema = v.object({
  squintLegibility01: v.number(),
  visualSimplicity01: v.number(),
  semanticTransparency01: v.number(),
  distinctiveness01: v.number(),
  forsythePerimeterComplexity: v.number(),
  connectedPartCount: v.number(),
  empiricalPlayerScore100: v.number(),
});

export type EmpiricalPlayerIconScore = v.InferOutput<typeof EmpiricalPlayerIconScoreSchema>;

export const EvaluatedIconCandidateSchema = v.object({
  id: v.string(),
  power: v.picklist(HUE_PAIRED_POWER_ORDER),
  authorModel: v.picklist(ICON_AUTHOR_MODELS),
  slot: v.number(),
  register: v.string(),
  title: v.string(),
  metaphor: v.string(),
  svgPathD: v.string(),
  balancedSvgPathD: v.optional(v.string()),
  revisionRound: v.number(),
  printPhysics: IconPrintPhysicsSchema,
  opticalBalance: v.optional(IconOpticalBalanceSchema),
  empiricalPlayerModel: v.optional(EmpiricalPlayerIconScoreSchema),
  meanCrossPowerSeparation: v.number(),
  meanCvdNeighborSeparation: v.number(),
  decisionEval: DecisionModelEvalSchema,
  astraJury: IconModelJuryScoreSchema,
  fableJury: IconModelJuryScoreSchema,
  carbonJury: IconModelJuryScoreSchema,
  juryMean01: v.number(),
  interModelAgreement01: v.number(),
  totalScore100: v.number(),
  rankWithinPower: v.number(),
});

export type EvaluatedIconCandidate = v.InferOutput<typeof EvaluatedIconCandidateSchema>;

export const RankedIconSetSchema = v.object({
  setId: v.string(),
  name: v.string(),
  strategyTag: v.string(),
  description: v.string(),
  rank: v.number(),
  iconsByPower: v.record(v.string(), v.string()),
  meanIconScore100: v.number(),
  minIconScore100: v.number(),
  maxPairwiseRotationalIou: v.number(),
  worstCollidingPair: v.string(),
  maxCvdPairRotationalIou: v.number(),
  worstCvdPair: v.string(),
  inkCoverageMean: v.number(),
  inkUniformity01: v.number(),
  meanDecisionPosterior: v.number(),
  top1BlindAccuracyPct: v.number(),
  setJuryCohesion01: v.number(),
  meanEmpiricalPlayerScore100: v.optional(v.number()),
  balancedOpticalMassCv: v.optional(v.number()),
  totalSetScore100: v.number(),
});

export type RankedIconSet = v.InferOutput<typeof RankedIconSetSchema>;

const round4 = (x: number): number => Math.round(x * 10_000) / 10_000;
const round2 = (x: number): number => Math.round(x * 100) / 100;
const clamp01 = (x: number): number => Math.max(0, Math.min(1, x));

type SvgCommandLetter =
  | 'M'
  | 'm'
  | 'L'
  | 'l'
  | 'H'
  | 'h'
  | 'V'
  | 'v'
  | 'C'
  | 'c'
  | 'S'
  | 's'
  | 'Q'
  | 'q'
  | 'T'
  | 't'
  | 'A'
  | 'a'
  | 'Z'
  | 'z';

const COMMAND_SET = new Set<string>([
  'M',
  'm',
  'L',
  'l',
  'H',
  'h',
  'V',
  'v',
  'C',
  'c',
  'S',
  's',
  'Q',
  'q',
  'T',
  't',
  'A',
  'a',
  'Z',
  'z',
]);

const isCommandLetter = (ch: string): ch is SvgCommandLetter => COMMAND_SET.has(ch);

interface ParsedSvgSegment {
  readonly cmd: SvgCommandLetter;
  readonly args: readonly number[];
}

const skipSeparators = (src: string, idx: number): number => {
  let i = idx;
  while (i < src.length) {
    const ch = src[i]!;
    if (ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r' || ch === ',') {
      i++;
    } else {
      break;
    }
  }
  return i;
};

const readSvgNumber = (
  src: string,
  idx: number,
): { readonly value: number; readonly next: number } | null => {
  const start = skipSeparators(src, idx);
  if (start >= src.length) return null;
  const sub = src.slice(start);
  const match = sub.match(/^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/);
  if (!match || match[0].length === 0) return null;
  const val = Number.parseFloat(match[0]);
  if (!Number.isFinite(val)) return null;
  return { value: val, next: start + match[0].length };
};

const readSvgFlag = (
  src: string,
  idx: number,
): { readonly value: 0 | 1; readonly next: number } | null => {
  const start = skipSeparators(src, idx);
  if (start >= src.length) return null;
  const ch = src[start];
  if (ch === '0') return { value: 0, next: start + 1 };
  if (ch === '1') return { value: 1, next: start + 1 };
  return null;
};

const ARG_ARITY: Readonly<Record<SvgCommandLetter, number>> = {
  M: 2,
  m: 2,
  L: 2,
  l: 2,
  H: 1,
  h: 1,
  V: 1,
  v: 1,
  C: 6,
  c: 6,
  S: 4,
  s: 4,
  Q: 4,
  q: 4,
  T: 2,
  t: 2,
  A: 7,
  a: 7,
  Z: 0,
  z: 0,
};

/**
 * Spec-compliant SVG `d` parser supporting compact number signs (`0.5-0.3`) and compact elliptical
 * arc flag pairs (`A 0.4 0.4 0 10 0.2 0.2`). Returns `null` if the path syntax is malformed.
 */
export const parseSvgPathSegments = (d: string): readonly ParsedSvgSegment[] | null => {
  const trimmed = d.trim();
  if (trimmed.length === 0) return null;

  const segments: ParsedSvgSegment[] = [];
  let i = skipSeparators(trimmed, 0);
  if (i >= trimmed.length) return null;
  const firstCh = trimmed[i]!;
  if (firstCh !== 'M' && firstCh !== 'm') return null;

  while (i < trimmed.length) {
    i = skipSeparators(trimmed, i);
    if (i >= trimmed.length) break;
    const ch = trimmed[i]!;
    if (!isCommandLetter(ch)) return null;
    const cmd = ch;
    i++;

    const arity = ARG_ARITY[cmd];
    if (arity === 0) {
      segments.push({ cmd, args: [] });
      continue;
    }

    const args: number[] = [];
    while (true) {
      const checkPos = skipSeparators(trimmed, i);
      if (checkPos >= trimmed.length || isCommandLetter(trimmed[checkPos]!)) {
        break;
      }
      if (cmd === 'A' || cmd === 'a') {
        const rx = readSvgNumber(trimmed, i);
        if (!rx) return null;
        const ry = readSvgNumber(trimmed, rx.next);
        if (!ry) return null;
        const rot = readSvgNumber(trimmed, ry.next);
        if (!rot) return null;
        const laf = readSvgFlag(trimmed, rot.next);
        if (!laf) return null;
        const sf = readSvgFlag(trimmed, laf.next);
        if (!sf) return null;
        const x = readSvgNumber(trimmed, sf.next);
        if (!x) return null;
        const y = readSvgNumber(trimmed, x.next);
        if (!y) return null;
        args.push(rx.value, ry.value, rot.value, laf.value, sf.value, x.value, y.value);
        i = y.next;
      } else {
        for (let k = 0; k < arity; k++) {
          const num = readSvgNumber(trimmed, i);
          if (!num) return null;
          args.push(num.value);
          i = num.next;
        }
      }
    }

    if (args.length === 0 || args.length % arity !== 0) {
      return null;
    }
    segments.push({ cmd, args });
  }

  return segments.length > 0 ? segments : null;
};

const fmtCoord = (n: number): string => {
  const rounded = Math.round(n * 1000) / 1000;
  return Object.is(rounded, -0) ? '0' : String(rounded);
};

/**
 * Applies an isotropic positive uniform scale `scale > 0` followed by translation `(tx, ty)`:
 *   `(x', y') = (x * scale + tx, y * scale + ty)`
 * Preserves elliptical arc flags & rotation angles exactly.
 */
export const transformSvgPathUniform = (
  d: string,
  scale: number,
  tx: number,
  ty: number,
): string | null => {
  if (!(scale > 0) || !Number.isFinite(scale) || !Number.isFinite(tx) || !Number.isFinite(ty)) {
    return null;
  }
  const segments = parseSvgPathSegments(d);
  if (!segments) return null;

  const outParts: string[] = [];
  for (const [segIdx, seg] of segments.entries()) {
    const { cmd, args } = seg;
    if (cmd === 'Z' || cmd === 'z') {
      outParts.push('Z');
      continue;
    }

    if (cmd === 'M') {
      const mapped: string[] = [];
      for (let k = 0; k < args.length; k += 2) {
        mapped.push(fmtCoord(args[k]! * scale + tx), fmtCoord(args[k + 1]! * scale + ty));
      }
      outParts.push(`M ${mapped.join(' ')}`);
    } else if (cmd === 'm') {
      const mapped: string[] = [];
      for (let k = 0; k < args.length; k += 2) {
        if (segIdx === 0 && k === 0) {
          mapped.push(fmtCoord(args[0]! * scale + tx), fmtCoord(args[1]! * scale + ty));
        } else {
          mapped.push(fmtCoord(args[k]! * scale), fmtCoord(args[k + 1]! * scale));
        }
      }
      outParts.push(`${segIdx === 0 ? 'm' : 'm'} ${mapped.join(' ')}`);
    } else if (cmd === 'L' || cmd === 'T') {
      const mapped: string[] = [];
      for (let k = 0; k < args.length; k += 2) {
        mapped.push(fmtCoord(args[k]! * scale + tx), fmtCoord(args[k + 1]! * scale + ty));
      }
      outParts.push(`${cmd} ${mapped.join(' ')}`);
    } else if (cmd === 'l' || cmd === 't') {
      const mapped = args.map((coord) => fmtCoord(coord * scale));
      outParts.push(`${cmd} ${mapped.join(' ')}`);
    } else if (cmd === 'H') {
      outParts.push(`H ${args.map((x) => fmtCoord(x * scale + tx)).join(' ')}`);
    } else if (cmd === 'h') {
      outParts.push(`h ${args.map((dx) => fmtCoord(dx * scale)).join(' ')}`);
    } else if (cmd === 'V') {
      outParts.push(`V ${args.map((y) => fmtCoord(y * scale + ty)).join(' ')}`);
    } else if (cmd === 'v') {
      outParts.push(`v ${args.map((dy) => fmtCoord(dy * scale)).join(' ')}`);
    } else if (cmd === 'C') {
      const mapped: string[] = [];
      for (let k = 0; k < args.length; k += 6) {
        mapped.push(
          fmtCoord(args[k]! * scale + tx),
          fmtCoord(args[k + 1]! * scale + ty),
          fmtCoord(args[k + 2]! * scale + tx),
          fmtCoord(args[k + 3]! * scale + ty),
          fmtCoord(args[k + 4]! * scale + tx),
          fmtCoord(args[k + 5]! * scale + ty),
        );
      }
      outParts.push(`C ${mapped.join(' ')}`);
    } else if (cmd === 'c' || cmd === 's' || cmd === 'q') {
      outParts.push(`${cmd} ${args.map((coord) => fmtCoord(coord * scale)).join(' ')}`);
    } else if (cmd === 'S' || cmd === 'Q') {
      const mapped: string[] = [];
      for (let k = 0; k < args.length; k += 4) {
        mapped.push(
          fmtCoord(args[k]! * scale + tx),
          fmtCoord(args[k + 1]! * scale + ty),
          fmtCoord(args[k + 2]! * scale + tx),
          fmtCoord(args[k + 3]! * scale + ty),
        );
      }
      outParts.push(`${cmd} ${mapped.join(' ')}`);
    } else if (cmd === 'A') {
      const mapped: string[] = [];
      for (let k = 0; k < args.length; k += 7) {
        mapped.push(
          fmtCoord(Math.abs(args[k]!) * scale),
          fmtCoord(Math.abs(args[k + 1]!) * scale),
          fmtCoord(args[k + 2]!),
          String(args[k + 3]!),
          String(args[k + 4]!),
          fmtCoord(args[k + 5]! * scale + tx),
          fmtCoord(args[k + 6]! * scale + ty),
        );
      }
      outParts.push(`A ${mapped.join(' ')}`);
    } else if (cmd === 'a') {
      const mapped: string[] = [];
      for (let k = 0; k < args.length; k += 7) {
        mapped.push(
          fmtCoord(Math.abs(args[k]!) * scale),
          fmtCoord(Math.abs(args[k + 1]!) * scale),
          fmtCoord(args[k + 2]!),
          String(args[k + 3]!),
          String(args[k + 4]!),
          fmtCoord(args[k + 5]! * scale),
          fmtCoord(args[k + 6]! * scale),
        );
      }
      outParts.push(`a ${mapped.join(' ')}`);
    }
  }

  const joined = outParts.join(' ');
  return /[Zz]\s*$/.test(joined) ? joined : `${joined} Z`;
};

/**
 * Counts enclosed interior negative-space counters (holes not connected to the outer border)
 * on a binary `[0, 1]` ink mask of width `size x size`.
 */
export const countEnclosedCounters = (
  inkMask: Float32Array,
  size: number,
  inkThreshold = 0.5,
): { readonly holeCount: number; readonly holePixels: number } => {
  const total = size * size;
  const visited = new Uint8Array(total);
  const queue = new Int32Array(total);

  const enqueueIfBg = (idx: number, tail: number): number => {
    if (visited[idx] === 0 && (inkMask[idx] ?? 0) < inkThreshold) {
      visited[idx] = 1;
      queue[tail] = idx;
      return tail + 1;
    }
    return tail;
  };

  // 1. Flood-fill exterior white background from all 4 borders
  let head = 0;
  let tail = 0;
  for (let x = 0; x < size; x++) {
    tail = enqueueIfBg(x, tail);
    tail = enqueueIfBg((size - 1) * size + x, tail);
  }
  for (let y = 0; y < size; y++) {
    tail = enqueueIfBg(y * size, tail);
    tail = enqueueIfBg(y * size + (size - 1), tail);
  }

  while (head < tail) {
    const curr = queue[head]!;
    head++;
    const cx = curr % size;
    const cy = (curr - cx) / size;
    if (cx > 0) tail = enqueueIfBg(curr - 1, tail);
    if (cx + 1 < size) tail = enqueueIfBg(curr + 1, tail);
    if (cy > 0) tail = enqueueIfBg(curr - size, tail);
    if (cy + 1 < size) tail = enqueueIfBg(curr + size, tail);
  }

  // 2. Count distinct interior negative-space components with >= 6 pixels (real counters, not 1px antialias noise)
  let holeCount = 0;
  let holePixels = 0;
  for (let startIdx = 0; startIdx < total; startIdx++) {
    if (visited[startIdx] !== 0 || (inkMask[startIdx] ?? 0) >= inkThreshold) {
      continue;
    }
    let hHead = 0;
    let hTail = 0;
    visited[startIdx] = 2;
    queue[hTail] = startIdx;
    hTail++;
    while (hHead < hTail) {
      const curr = queue[hHead]!;
      hHead++;
      const cx = curr % size;
      const cy = (curr - cx) / size;
      const neighbors = [
        cx > 0 ? curr - 1 : -1,
        cx + 1 < size ? curr + 1 : -1,
        cy > 0 ? curr - size : -1,
        cy + 1 < size ? curr + size : -1,
      ];
      for (const nb of neighbors) {
        if (nb >= 0 && visited[nb] === 0 && (inkMask[nb] ?? 0) < inkThreshold) {
          visited[nb] = 2;
          queue[hTail] = nb;
          hTail++;
        }
      }
    }
    if (hTail >= 6) {
      holeCount++;
      holePixels += hTail;
    }
  }

  return { holeCount, holePixels };
};

/**
 * Evaluates print physics & 4.6 mm cardstock survivability from sharp (`96x96` on `[-1.05, 1.05]`)
 * and `0.18 mm`-spread blurred ink masks.
 */
export const computePrintPhysicsFromMasks = (
  sharpMask: Float32Array,
  spreadBlurredMask: Float32Array,
  size: number,
  viewHalfSpan = 1.05,
): IconPrintPhysics => {
  let inkSum = 0;
  let minX = size;
  let maxX = -1;
  let minY = size;
  let maxY = -1;
  let sharpSolidCount = 0;
  let erodedSurvivingCount = 0;
  let pentagonViolationSum = 0;

  for (let y = 0; y < size; y++) {
    const wy = ((y + 0.5) / size) * (2 * viewHalfSpan) - viewHalfSpan;
    for (let x = 0; x < size; x++) {
      const wx = ((x + 0.5) / size) * (2 * viewHalfSpan) - viewHalfSpan;
      const idx = y * size + x;
      const val = sharpMask[idx] ?? 0;
      const bVal = spreadBlurredMask[idx] ?? 0;
      inkSum += val;

      if (val >= 0.5) {
        sharpSolidCount++;
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
        if (bVal >= 0.66) {
          erodedSurvivingCount++;
        }
        // Check Card_N bottom 120° V-tip envelope (`wy + 0.577 * |wx| <= 1.38` in local glyph space)
        const tipDepth = wy + 0.57735 * Math.abs(wx);
        if (tipDepth > 1.24) {
          pentagonViolationSum += tipDepth - 1.24;
        }
      }
    }
  }

  // Coverage relative to [-1, 1] unit square (4.0 area out of (2*viewHalfSpan)^2)
  const unitSquarePixels = (size * size * 4) / (4 * viewHalfSpan * viewHalfSpan);
  const inkCoverageRatio = clamp01(inkSum / unitSquarePixels);

  const bw = maxX >= minX ? maxX - minX + 1 : 0;
  const bh = maxY >= minY ? maxY - minY + 1 : 0;
  const aspectRatio = bw > 0 && bh > 0 ? Math.min(bw, bh) / Math.max(bw, bh) : 0;

  const erosionSurvival = sharpSolidCount > 0 ? clamp01(erodedSurvivingCount / sharpSolidCount) : 0;

  const sharpHoles = countEnclosedCounters(sharpMask, size, 0.5);
  // Dilated mask under ink spread (`bVal >= 0.34` acts as +0.18 mm ink gain)
  const dilatedHoles = countEnclosedCounters(spreadBlurredMask, size, 0.34);

  const counterSurvival =
    sharpHoles.holeCount === 0
      ? 1
      : clamp01(
          0.55 * (dilatedHoles.holeCount / sharpHoles.holeCount) +
            0.45 *
              (sharpHoles.holePixels > 0 ? dilatedHoles.holePixels / sharpHoles.holePixels : 1),
        );

  const pentagonTipClearance = clamp01(
    1 - pentagonViolationSum / Math.max(1, sharpSolidCount * 0.08),
  );

  // Ideal Bauhaus stamp ink coverage centers around 0.32 (full score in [0.24, 0.41], smooth drop outside)
  const distFromSweet =
    inkCoverageRatio < 0.24
      ? (0.24 - inkCoverageRatio) / 0.16
      : inkCoverageRatio > 0.41
        ? (inkCoverageRatio - 0.41) / 0.22
        : 0;
  const inkDensityScore = clamp01(1 - distFromSweet);

  const aspectFactor = aspectRatio >= 0.48 ? 1 : clamp01(aspectRatio / 0.48);
  const printSurvivabilityScore = clamp01(
    0.34 * inkDensityScore +
      0.28 * erosionSurvival +
      0.22 * counterSurvival +
      0.1 * pentagonTipClearance +
      0.06 * aspectFactor,
  );

  return {
    inkCoverageRatio: round4(inkCoverageRatio),
    aspectRatio: round4(aspectRatio),
    erosionSurvival: round4(erosionSurvival),
    counterSurvival: round4(counterSurvival),
    enclosedCounterCount: sharpHoles.holeCount,
    pentagonTipClearance: round4(pentagonTipClearance),
    inkDensityScore: round4(inkDensityScore),
    printSurvivabilityScore: round4(printSurvivabilityScore),
  };
};

export const computeFastFuzzyIou32 = (a: Float32Array, b: Float32Array): number => {
  const len = Math.min(a.length, b.length);
  let inter = 0;
  let union = 0;
  for (let i = 0; i < len; i++) {
    const va = a[i] ?? 0;
    const vb = b[i] ?? 0;
    inter += va < vb ? va : vb;
    union += va > vb ? va : vb;
  }
  return union > 0 ? inter / union : 0;
};

export interface CandidateRotationMasks {
  readonly id: string;
  readonly power: CanonicalPowerName;
  readonly masks6: readonly [
    Float32Array,
    Float32Array,
    Float32Array,
    Float32Array,
    Float32Array,
    Float32Array,
  ];
}

/**
 * Precomputes the symmetric `N x N` maximum `6`-rotation fuzzy IoU matrix (`[0, 1]`) and worst
 * relative rotation index (`0..5` -> `0°..300°`) across all candidates.
 */
export const buildPairwiseMaxRotationalIouMatrix = (
  items: readonly CandidateRotationMasks[],
): {
  readonly n: number;
  readonly maxIouMatrix: Float32Array;
  readonly worstRotDegMatrix: Uint16Array;
} => {
  const n = items.length;
  const maxIouMatrix = new Float32Array(n * n);
  const worstRotDegMatrix = new Uint16Array(n * n);

  for (let i = 0; i < n; i++) {
    maxIouMatrix[i * n + i] = 1;
    const maskI0 = items[i]!.masks6[0];
    for (let j = i + 1; j < n; j++) {
      const masksJ = items[j]!.masks6;
      let bestIou = 0;
      let worstDeg = 0;
      for (let r = 0; r < HEX_ROTATION_DEGREES.length; r++) {
        const iou = computeFastFuzzyIou32(maskI0, masksJ[r]!);
        if (iou > bestIou) {
          bestIou = iou;
          worstDeg = HEX_ROTATION_DEGREES[r]!;
        }
      }
      maxIouMatrix[i * n + j] = bestIou;
      maxIouMatrix[j * n + i] = bestIou;
      worstRotDegMatrix[i * n + j] = worstDeg;
      worstRotDegMatrix[j * n + i] = (360 - worstDeg) % 360;
    }
  }

  return { n, maxIouMatrix, worstRotDegMatrix };
};

export interface SetScoringContext {
  readonly candidates: readonly EvaluatedIconCandidate[];
  readonly candidateIndexById: ReadonlyMap<string, number>;
  readonly maxIouMatrix: Float32Array;
  readonly redGreenCvdPairs: ReadonlySet<string>;
}

export interface EvaluatedSetMetrics {
  readonly meanIconScore100: number;
  readonly minIconScore100: number;
  readonly maxPairwiseRotationalIou: number;
  readonly worstCollidingPair: string;
  readonly maxCvdPairRotationalIou: number;
  readonly worstCvdPair: string;
  readonly inkCoverageMean: number;
  readonly inkUniformity01: number;
  readonly meanDecisionPosterior: number;
  readonly top1BlindAccuracyPct: number;
  readonly preJurySetScore100: number;
}

/**
 * Evaluates any 16-icon selection (`iconsByPower`) across individual icon quality, worst-case
 * 6-rotation shape orthogonality, Red-Green CVD pair separation, set-wide optical ink-weight
 * uniformity (`1 - CV(inkCoverage)`), and blind `gemini-decision-2` recognition accuracy.
 */
export const evaluateIconSetSelection = (
  iconsByPower: Readonly<Record<string, string>>,
  ctx: SetScoringContext,
): EvaluatedSetMetrics => {
  const n = ctx.candidates.length;
  const chosen: EvaluatedIconCandidate[] = [];
  const chosenIndices: number[] = [];

  for (const pw of HUE_PAIRED_POWER_ORDER) {
    const cid = iconsByPower[pw];
    const idx = cid !== undefined ? ctx.candidateIndexById.get(cid) : undefined;
    if (idx === undefined) {
      throw new Error(`Missing candidate index for power ${pw} (id=${String(cid)})`);
    }
    chosen.push(ctx.candidates[idx]!);
    chosenIndices.push(idx);
  }

  let scoreSum = 0;
  let minScore = 100;
  let inkSum = 0;
  let posteriorSum = 0;
  let top1Hits = 0;

  for (const c of chosen) {
    scoreSum += c.totalScore100;
    if (c.totalScore100 < minScore) minScore = c.totalScore100;
    inkSum += c.printPhysics.inkCoverageRatio;
    posteriorSum += c.decisionEval.meanTruePowerPosterior;
    if (c.decisionEval.top1Power120 === c.power) top1Hits += 0.5;
    if (c.decisionEval.top1Power240 === c.power) top1Hits += 0.5;
  }

  const meanIconScore100 = scoreSum / 16;
  const inkMean = inkSum / 16;
  let inkVar = 0;
  for (const c of chosen) {
    const d = c.printPhysics.inkCoverageRatio - inkMean;
    inkVar += d * d;
  }
  const inkCv = inkMean > 0 ? Math.sqrt(inkVar / 16) / inkMean : 1;
  const inkUniformity01 = clamp01(1 - inkCv * 2.2);

  let maxRotIou = 0;
  let worstPair = '';
  let maxCvdIou = 0;
  let worstCvdPair = '';
  let softCollisionPenalty = 0;

  for (let a = 0; a < 16; a++) {
    const idxA = chosenIndices[a]!;
    const pwA = chosen[a]!.power;
    for (let b = a + 1; b < 16; b++) {
      const idxB = chosenIndices[b]!;
      const pwB = chosen[b]!.power;
      const iou = ctx.maxIouMatrix[idxA * n + idxB] ?? 0;
      const isCvd =
        ctx.redGreenCvdPairs.has(`${pwA}|${pwB}`) || ctx.redGreenCvdPairs.has(`${pwB}|${pwA}`);

      if (iou > maxRotIou) {
        maxRotIou = iou;
        worstPair = `${pwA} vs ${pwB}`;
      }
      if (isCvd && iou > maxCvdIou) {
        maxCvdIou = iou;
        worstCvdPair = `${pwA} vs ${pwB}`;
      }
      if (iou > 0.46) {
        softCollisionPenalty += (iou - 0.46) * (isCvd ? 2.4 : 1.0);
      }
    }
  }

  // Orthogonality sub-scores in [0, 100]: MaxRotIoU <= 0.48 is ideal, steep penalty above 0.58
  const orthScore100 =
    clamp01(1 - Math.max(0, maxRotIou - 0.36) / 0.42 - softCollisionPenalty * 0.14) * 100;
  const cvdOrthScore100 = clamp01(1 - Math.max(0, maxCvdIou - 0.32) / 0.4) * 100;
  const meanDecisionPosterior = posteriorSum / 16;
  const top1BlindAccuracyPct = (top1Hits / 16) * 100;

  const preJurySetScore100 =
    0.36 * meanIconScore100 +
    0.1 * minScore +
    0.22 * orthScore100 +
    0.14 * cvdOrthScore100 +
    0.1 * (inkUniformity01 * 100) +
    0.08 * (meanDecisionPosterior * 100);

  return {
    meanIconScore100: round2(meanIconScore100),
    minIconScore100: round2(minScore),
    maxPairwiseRotationalIou: round4(maxRotIou),
    worstCollidingPair: worstPair,
    maxCvdPairRotationalIou: round4(maxCvdIou),
    worstCvdPair,
    inkCoverageMean: round4(inkMean),
    inkUniformity01: round4(inkUniformity01),
    meanDecisionPosterior: round4(meanDecisionPosterior),
    top1BlindAccuracyPct: round2(top1BlindAccuracyPct),
    preJurySetScore100: round2(preJurySetScore100),
  };
};

export interface SetOptimizerWeights {
  readonly iconQualityWeight: number;
  readonly minQualityWeight: number;
  readonly orthogonalityWeight: number;
  readonly cvdOrthogonalityWeight: number;
  readonly inkHarmonyWeight: number;
  readonly recognitionWeight: number;
}

/**
 * Deterministic multi-pass coordinate-ascent + pairwise swap optimizer over `28^16` space
 * restricted to an allowed candidate pool per power (with optional disallowed candidate IDs
 * to discover genuinely diverse runner-up sets).
 */
export const optimizeIconSetDeterministic = (
  ctx: SetScoringContext,
  weights: SetOptimizerWeights,
  options?: {
    readonly filterCandidate?: (c: EvaluatedIconCandidate) => boolean;
    readonly bannedIds?: ReadonlySet<string>;
    readonly seedOffset?: number;
  },
): Record<CanonicalPowerName, string> => {
  const poolByPower = new Map<CanonicalPowerName, EvaluatedIconCandidate[]>();
  for (const pw of HUE_PAIRED_POWER_ORDER) {
    const allForPw = ctx.candidates.filter((c) => c.power === pw);
    let filtered = options?.filterCandidate ? allForPw.filter(options.filterCandidate) : allForPw;
    if (options?.bannedIds && options.bannedIds.size > 0) {
      const nonBanned = filtered.filter((c) => !options.bannedIds!.has(c.id));
      if (nonBanned.length > 0) {
        filtered = nonBanned;
      }
    }
    if (filtered.length === 0) {
      filtered = allForPw;
    }
    poolByPower.set(
      pw,
      filtered.toSorted((a, b) => b.totalScore100 - a.totalScore100),
    );
  }

  const customScore = (sel: Record<CanonicalPowerName, string>): number => {
    const m = evaluateIconSetSelection(sel, ctx);
    // Include pairwise mean IoU tie-breaker so coordinate ascent smoothly descends off multi-pair max-IoU plateaus!
    const n = ctx.candidates.length;
    let pairIouSum = 0;
    let cvdIouSum = 0;
    for (let a = 0; a < HUE_PAIRED_POWER_ORDER.length; a++) {
      const pwA = HUE_PAIRED_POWER_ORDER[a]!;
      const idxA = ctx.candidateIndexById.get(sel[pwA]) ?? 0;
      for (let b = a + 1; b < HUE_PAIRED_POWER_ORDER.length; b++) {
        const pwB = HUE_PAIRED_POWER_ORDER[b]!;
        const idxB = ctx.candidateIndexById.get(sel[pwB]) ?? 0;
        const iou = ctx.maxIouMatrix[idxA * n + idxB] ?? 0;
        pairIouSum += iou;
        if (
          ctx.redGreenCvdPairs.has(`${pwA}|${pwB}`) ||
          ctx.redGreenCvdPairs.has(`${pwB}|${pwA}`)
        ) {
          cvdIouSum += iou;
        }
      }
    }
    const meanPairSep100 = (1 - pairIouSum / 120) * 100;
    const meanCvdSep100 = (1 - cvdIouSum / Math.max(1, ctx.redGreenCvdPairs.size)) * 100;
    const orth100 =
      0.65 * (clamp01(1 - Math.max(0, m.maxPairwiseRotationalIou - 0.34) / 0.42) * 100) +
      0.35 * meanPairSep100;
    const cvd100 =
      0.65 * (clamp01(1 - Math.max(0, m.maxCvdPairRotationalIou - 0.3) / 0.4) * 100) +
      0.35 * meanCvdSep100;
    return (
      weights.iconQualityWeight * m.meanIconScore100 +
      weights.minQualityWeight * m.minIconScore100 +
      weights.orthogonalityWeight * orth100 +
      weights.cvdOrthogonalityWeight * cvd100 +
      weights.inkHarmonyWeight * (m.inkUniformity01 * 100) +
      weights.recognitionWeight * (m.meanDecisionPosterior * 100)
    );
  };

  let bestSel: Record<CanonicalPowerName, string> | null = null;
  let bestVal = Number.NEGATIVE_INFINITY;
  const startCount = 6;
  const offset = options?.seedOffset ?? 0;

  for (let start = 0; start < startCount; start++) {
    const current: Record<CanonicalPowerName, string> = {
      lust: '',
      deviance: '',
      charm: '',
      philosophy: '',
      brawn: '',
      logic: '',
      creativity: '',
      wit: '',
      greed: '',
      luck: '',
      gusto: '',
      'know-how': '',
      command: '',
      stealth: '',
      faith: '',
      curiosity: '',
    };
    for (const [pIdx, pw] of HUE_PAIRED_POWER_ORDER.entries()) {
      const pool = poolByPower.get(pw)!;
      const pickIdx = start === 0 ? 0 : (start * 3 + pIdx * 5 + offset) % Math.min(pool.length, 10);
      current[pw] = pool[pickIdx]!.id;
    }

    for (let pass = 0; pass < 10; pass++) {
      let improved = false;
      for (let pIdx = 0; pIdx < HUE_PAIRED_POWER_ORDER.length; pIdx++) {
        const pw = HUE_PAIRED_POWER_ORDER[(pIdx + pass * 3) % HUE_PAIRED_POWER_ORDER.length]!;
        const pool = poolByPower.get(pw)!;
        let localBestId = current[pw];
        let localBestScore = customScore(current);

        for (const cand of pool) {
          if (cand.id === current[pw]) continue;
          current[pw] = cand.id;
          const sc = customScore(current);
          if (sc > localBestScore + 1e-6) {
            localBestScore = sc;
            localBestId = cand.id;
            improved = true;
          }
        }
        current[pw] = localBestId;
      }
      if (!improved) break;
    }

    const finalVal = customScore(current);
    if (finalVal > bestVal) {
      bestVal = finalVal;
      bestSel = { ...current };
    }
  }

  return bestSel!;
};

export interface OpticalGlyphFitConfig {
  readonly baseSquareShare: number;
  readonly aspectPower: number;
  readonly maxLongestShare: number;
  readonly apertureSide: number;
  readonly targetBoxCoverage: number;
  readonly targetP90InkDepth: number;
  readonly coveragePower: number;
  readonly coverageLimits: readonly [number, number];
  readonly scaleLimits: readonly [number, number];
  readonly hullCenteringWeight: number;
  readonly vPocketCenteringWeight: number;
  readonly maxVerticalShift: number;
}

/**
 * Perceptual optical icon normalization config modeled on `starfield-tv/shared/launcher/glyph-fit.ts`
 * (Dan Paquette / Logo Soup proportional sizing + 35% convex-hull outline centering) extended with
 * morphological interior ink depth (`p90InkDepth`) and `Card_N` `120°` V-pocket clearance centering.
 */
export const DEFAULT_CARD_N_OPTICAL_FIT_CONFIG: OpticalGlyphFitConfig = {
  baseSquareShare: 0.55,
  aspectPower: 0.24,
  maxLongestShare: 0.8,
  apertureSide: 3.1,
  targetBoxCoverage: 0.505,
  targetP90InkDepth: 0.22,
  coveragePower: 0.16,
  coverageLimits: [0.72, 1.35],
  scaleLimits: [0.78, 1.12],
  hullCenteringWeight: 0.35,
  vPocketCenteringWeight: 0.65,
  maxVerticalShift: 0.16,
};

const crossProduct2D = (
  origin: readonly [number, number],
  a: readonly [number, number],
  b: readonly [number, number],
): number => (a[0] - origin[0]) * (b[1] - origin[1]) - (a[1] - origin[1]) * (b[0] - origin[0]);

const buildMonotoneHullChain = (
  list: readonly (readonly [number, number])[],
): (readonly [number, number])[] => {
  const hull: (readonly [number, number])[] = [];
  for (const pt of list) {
    while (
      hull.length >= 2 &&
      crossProduct2D(hull[hull.length - 2]!, hull[hull.length - 1]!, pt) <= 0
    ) {
      hull.pop();
    }
    hull.push(pt);
  }
  hull.pop();
  return hull;
};

/**
 * Computes the area centroid of the convex hull around `points` (Andrew's monotone chain, matching
 * `hullCentroid` in `starfield-tv/shared/launcher/glyph-fit.ts`).
 */
export const computeConvexHullCentroid = (
  points: readonly (readonly [number, number])[],
): { readonly x: number; readonly y: number } => {
  if (points.length === 0) return { x: 0, y: 0 };
  const sorted = points.toSorted((a, b) => a[0] - b[0] || a[1] - b[1]);
  const hull = [...buildMonotoneHullChain(sorted), ...buildMonotoneHullChain(sorted.toReversed())];
  if (hull.length < 3) {
    return { x: sorted[0]![0], y: sorted[0]![1] };
  }

  let area2 = 0;
  let cxAcc = 0;
  let cyAcc = 0;
  for (let i = 0; i < hull.length; i++) {
    const a = hull[i]!;
    const b = hull[(i + 1) % hull.length]!;
    const term = a[0] * b[1] - b[0] * a[1];
    area2 += term;
    cxAcc += (a[0] + b[0]) * term;
    cyAcc += (a[1] + b[1]) * term;
  }
  if (Math.abs(area2) < 1e-9) {
    return { x: hull[0]![0], y: hull[0]![1] };
  }
  return { x: cxAcc / (3 * area2), y: cyAcc / (3 * area2) };
};

/**
 * Measures Euclidean interior ink depth (2-pass Chamfer distance transform), tight ink coverage,
 * convex-hull outline centroid (`starfield-tv`), and `Card_N` `120°` V-pocket clearances on an
 * `[0, 1]` antialiased ink mask spanning `[-viewHalfSpan, +viewHalfSpan]²`, returning both full
 * telemetry and the optically balanced SVG path (`balancedSvgPathD`).
 */
export const computeOpticalGlyphBalance = (
  svgPathD: string,
  inkMask: Float32Array,
  size: number,
  viewHalfSpan = 1.3,
  cfg: OpticalGlyphFitConfig = DEFAULT_CARD_N_OPTICAL_FIT_CONFIG,
): {
  readonly balance: IconOpticalBalance;
  readonly balancedSvgPathD: string;
} | null => {
  const inkDistance = 0.1;
  const pxToWorld = (2 * viewHalfSpan) / size;

  const inkedSamples: number[] = [];
  for (let i = 0; i < inkMask.length; i++) {
    const val = inkMask[i] ?? 0;
    if (val > inkDistance) inkedSamples.push(val);
  }
  if (inkedSamples.length === 0) return null;
  const sortedInked = inkedSamples.toSorted((a, b) => a - b);
  const fullContrast = sortedInked[Math.floor(sortedInked.length * 0.9)] ?? 1;

  let left = size;
  let top = size;
  let right = 0;
  let bottom = 0;
  let weightSum = 0;
  const edges: [number, number][] = [];

  for (let y = 0; y < size; y++) {
    let first = -1;
    let last = -1;
    for (let x = 0; x < size; x++) {
      const dist = inkMask[y * size + x] ?? 0;
      if (dist <= inkDistance) continue;
      if (first < 0) first = x;
      last = x;
      weightSum += Math.min(1, dist / fullContrast);
    }
    if (first < 0) continue;
    if (first < left) left = first;
    if (last + 1 > right) right = last + 1;
    if (y < top) top = y;
    bottom = y + 1;
    edges.push([first, y], [last + 1, y], [first, y + 1], [last + 1, y + 1]);
  }

  if (right <= left || bottom <= top) return null;

  const boxWidthPx = right - left;
  const boxHeightPx = bottom - top;
  const boxCoverage = clamp01(weightSum / (boxWidthPx * boxHeightPx));
  const hullCenterPx = computeConvexHullCentroid(edges);

  // Two-pass Chamfer Euclidean distance transform inside foreground (`inkMask >= 0.5`)
  const totalPx = size * size;
  const distGrid = new Float32Array(totalPx);
  for (let i = 0; i < totalPx; i++) {
    distGrid[i] = (inkMask[i] ?? 0) >= 0.5 ? 1e6 : 0;
  }
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const idx = y * size + x;
      let best = distGrid[idx]!;
      if (best === 0) continue;
      if (x > 0) best = Math.min(best, distGrid[idx - 1]! + 1);
      if (y > 0) best = Math.min(best, distGrid[idx - size]! + 1);
      if (x > 0 && y > 0) best = Math.min(best, distGrid[idx - size - 1]! + Math.SQRT2);
      if (x + 1 < size && y > 0) best = Math.min(best, distGrid[idx - size + 1]! + Math.SQRT2);
      distGrid[idx] = best;
    }
  }
  for (let y = size - 1; y >= 0; y--) {
    for (let x = size - 1; x >= 0; x--) {
      const idx = y * size + x;
      let best = distGrid[idx]!;
      if (best === 0) continue;
      if (x + 1 < size) best = Math.min(best, distGrid[idx + 1]! + 1);
      if (y + 1 < size) best = Math.min(best, distGrid[idx + size]! + 1);
      if (x + 1 < size && y + 1 < size) {
        best = Math.min(best, distGrid[idx + size + 1]! + Math.SQRT2);
      }
      if (x > 0 && y + 1 < size) {
        best = Math.min(best, distGrid[idx + size - 1]! + Math.SQRT2);
      }
      distGrid[idx] = best;
    }
  }

  const fgDepths: number[] = [];
  let depthSum = 0;
  for (let i = 0; i < totalPx; i++) {
    if ((inkMask[i] ?? 0) >= 0.5) {
      const dWorld = distGrid[i]! * pxToWorld;
      fgDepths.push(dWorld);
      depthSum += dWorld;
    }
  }
  const sortedDepths = fgDepths.toSorted((a, b) => a - b);
  const maxInscribedRadius = sortedDepths.length > 0 ? sortedDepths[sortedDepths.length - 1]! : 0;
  const p90InkDepth =
    sortedDepths.length > 0 ? sortedDepths[Math.floor(sortedDepths.length * 0.9)]! : 0;
  const meanInkDepth = sortedDepths.length > 0 ? depthSum / sortedDepths.length : 0;

  const solidityDiagnosis: SolidityDiagnosis =
    p90InkDepth < 0.14
      ? 'too_hollow'
      : p90InkDepth > 0.29 || (boxCoverage > 0.75 && p90InkDepth > 0.26)
        ? 'too_solid'
        : 'articulated_solid';

  const boxWidth = boxWidthPx * pxToWorld;
  const boxHeight = boxHeightPx * pxToWorld;
  const longSide = Math.max(boxWidth, boxHeight);
  const shortSide = Math.max(1e-4, Math.min(boxWidth, boxHeight));
  const longToShortRatio = longSide / shortSide;

  // Starfield-TV proportional density + stem-depth compensation
  const relDensity = Math.sqrt(
    (Math.max(0.08, boxCoverage) / cfg.targetBoxCoverage) *
      (Math.max(0.06, p90InkDepth) / cfg.targetP90InkDepth),
  );
  const [minDens, maxDens] = cfg.coverageLimits;
  const densityFactor = Math.min(maxDens, Math.max(minDens, (1 / relDensity) ** cfg.coveragePower));
  const share = Math.min(
    cfg.maxLongestShare,
    cfg.baseSquareShare * longToShortRatio ** cfg.aspectPower * densityFactor,
  );
  const [minScale, maxScale] = cfg.scaleLimits;
  const scaleMultiplier = Math.min(
    maxScale,
    Math.max(minScale, (share * cfg.apertureSide) / longSide),
  );

  const cxWorld = (left + boxWidthPx / 2) * pxToWorld - viewHalfSpan;
  const cyWorld = (top + boxHeightPx / 2) * pxToWorld - viewHalfSpan;
  const hullXWorld = hullCenterPx.x * pxToWorld - viewHalfSpan;
  const hullYWorld = hullCenterPx.y * pxToWorld - viewHalfSpan;

  // Horizontal position: exact Starfield-TV 35% convex-hull outline centering
  const optCenterX = cxWorld + cfg.hullCenteringWeight * (hullXWorld - cxWorld);
  const dx = -optCenterX * scaleMultiplier;

  // Vertical position: blend Starfield-TV outline shift with Card_N 120° V-pocket clearance equalizer
  const baseTy = -cyWorld * scaleMultiplier;
  const starfieldDy = -cfg.hullCenteringWeight * (hullYWorld - cyWorld) * scaleMultiplier;

  let minGy = Number.POSITIVE_INFINITY;
  let maxWallProj = Number.NEGATIVE_INFINITY;
  const sqrt3Half = Math.sqrt(3) / 2;

  for (let py = top; py < bottom; py++) {
    const wy = ((py + 0.5) * pxToWorld - viewHalfSpan) * scaleMultiplier + baseTy;
    for (let px = left; px < right; px++) {
      if ((inkMask[py * size + px] ?? 0) <= 0.25) continue;
      const wx = ((px + 0.5) * pxToWorld - viewHalfSpan) * scaleMultiplier + dx;
      if (wy < minGy) minGy = wy;
      const wallProj = 0.5 * Math.abs(wx) + sqrt3Half * wy;
      if (wallProj > maxWallProj) maxWallProj = wallProj;
    }
  }

  const pocketDy =
    Number.isFinite(minGy) && Number.isFinite(maxWallProj)
      ? (-minGy - maxWallProj) / (1 + sqrt3Half)
      : 0;
  const dyOffset = Math.max(
    -cfg.maxVerticalShift,
    Math.min(
      cfg.maxVerticalShift,
      cfg.vPocketCenteringWeight * pocketDy + (1 - cfg.vPocketCenteringWeight) * starfieldDy,
    ),
  );
  const ty = baseTy + dyOffset;

  const transformed = transformSvgPathUniform(svgPathD, scaleMultiplier, dx, ty);
  if (!transformed) return null;

  const rawOpticalMass = weightSum * pxToWorld * pxToWorld;
  const balancedOpticalMass = rawOpticalMass * scaleMultiplier * scaleMultiplier;
  const rOuter0 = Math.hypot(boxWidth, boxHeight) / Math.SQRT2;
  const perceptualWeight =
    Math.pow(Math.max(1e-4, balancedOpticalMass), 0.78) *
    Math.pow(Math.max(1e-4, rOuter0 * scaleMultiplier), 0.22) *
    Math.pow(Math.max(0.06, p90InkDepth * scaleMultiplier) / 0.2, 0.12);
  const topBlurbClearance = 1.509 + (minGy + dyOffset);
  const vWallClearance = 1.509 - (maxWallProj + sqrt3Half * dyOffset);

  return {
    balance: {
      boxWidth: round4(boxWidth),
      boxHeight: round4(boxHeight),
      longToShortRatio: round4(longToShortRatio),
      boxCoverage: round4(boxCoverage),
      maxInscribedRadius: round4(maxInscribedRadius),
      p90InkDepth: round4(p90InkDepth),
      meanInkDepth: round4(meanInkDepth),
      solidityDiagnosis,
      scaleMultiplier: round4(scaleMultiplier),
      dx: round4(dx),
      dy: round4(dyOffset),
      rawOpticalMass: round4(rawOpticalMass),
      balancedOpticalMass: round4(balancedOpticalMass),
      perceptualWeight: round4(perceptualWeight),
      topBlurbClearance: round4(topBlurbClearance),
      vWallClearance: round4(vWallClearance),
    },
    balancedSvgPathD: transformed,
  };
};

export interface SetIsoWeightGlyphInput {
  readonly key: string;
  readonly svgPathD: string;
  readonly inkMask: Float32Array;
}

export interface SetIsoWeightFitConfig {
  readonly minScale: number;
  readonly maxScale: number;
  readonly minPocketClearance: number;
  readonly maxVerticalShift: number;
  readonly hullCenteringWeight: number;
  readonly vPocketCenteringWeight: number;
  readonly massExponentAlpha: number;
  readonly stemExponentBeta: number;
  readonly preferredTargetWeight: number;
}

export const DEFAULT_SET_ISO_WEIGHT_CONFIG: SetIsoWeightFitConfig = {
  minScale: 0.82,
  maxScale: 1.22,
  minPocketClearance: 0.43,
  maxVerticalShift: 0.2,
  hullCenteringWeight: 0.35,
  vPocketCenteringWeight: 0.72,
  massExponentAlpha: 0.78,
  stemExponentBeta: 0.12,
  preferredTargetWeight: 1.39,
};

export interface SetIsoWeightSolvedGlyph {
  readonly key: string;
  readonly balance: IconOpticalBalance;
  readonly balancedSvgPathD: string;
  readonly maxFeasibleScale: number;
}

export interface SetIsoWeightSolution {
  readonly targetPerceptualWeight: number;
  readonly balancedOpticalMassMean: number;
  readonly balancedOpticalMassCv: number;
  readonly perceptualWeightMean: number;
  readonly perceptualWeightCv: number;
  readonly glyphs: readonly SetIsoWeightSolvedGlyph[];
}

const meanOfNumbers = (xs: readonly number[]): number => xs.reduce((a, b) => a + b, 0) / xs.length;

const cvOfNumbers = (xs: readonly number[], mean: number): number =>
  mean > 0
    ? Math.sqrt(xs.reduce((acc, x) => acc + (x - mean) * (x - mean), 0) / xs.length) / mean
    : 0;

/**
 * Simultaneously solves perceptual visual weight equalization across a complete set of glyphs
 * (e.g. all 16 `Card_N` power icons) under Stevens/Frutiger power-law perceptual mass
 * (`W(s) = M_ink(s)^alpha * R_outer(s)^(1-alpha) * (D_p90(s)/0.20)^beta`) subject to exact
 * `Card_N` `120°` V-pocket & blurb-ceiling collision clearances (`minPocketClearance`).
 */
export const solveSetPerceptualIsoWeight = (
  inputs: readonly SetIsoWeightGlyphInput[],
  size: number,
  viewHalfSpan = 1.3,
  cfg: SetIsoWeightFitConfig = DEFAULT_SET_ISO_WEIGHT_CONFIG,
): SetIsoWeightSolution | null => {
  if (inputs.length === 0) return null;
  const pxToWorld = (2 * viewHalfSpan) / size;
  const sqrt3Half = Math.sqrt(3) / 2;
  const gamma = 1 + cfg.massExponentAlpha + cfg.stemExponentBeta;

  interface MeasuredGlyph {
    readonly key: string;
    readonly svgPathD: string;
    readonly baseBalance: IconOpticalBalance;
    readonly cxWorld: number;
    readonly cyWorld: number;
    readonly optCenterX: number;
    readonly starfieldDy1: number;
    readonly minY1: number;
    readonly maxWallProj1: number;
    readonly rOuter0: number;
    readonly w0: number;
    readonly sMax: number;
  }

  const evalDyAndClearances = (
    s: number,
    minY1: number,
    maxWallProj1: number,
    starfieldDy1: number,
  ): { readonly dy: number; readonly topClr: number; readonly vClr: number } => {
    const minGy = s * minY1;
    const maxWallProj = s * maxWallProj1;
    const pocketDy = (-minGy - maxWallProj) / (1 + sqrt3Half);
    const blended =
      cfg.vPocketCenteringWeight * pocketDy + (1 - cfg.vPocketCenteringWeight) * (s * starfieldDy1);
    let dy = Math.max(-cfg.maxVerticalShift, Math.min(cfg.maxVerticalShift, blended));
    let topClr = 1.509 + (minGy + dy);
    let vClr = 1.509 - (maxWallProj + sqrt3Half * dy);
    if (Math.min(topClr, vClr) < cfg.minPocketClearance) {
      dy = Math.max(-cfg.maxVerticalShift, Math.min(cfg.maxVerticalShift, pocketDy));
      topClr = 1.509 + (minGy + dy);
      vClr = 1.509 - (maxWallProj + sqrt3Half * dy);
    }
    return { dy, topClr, vClr };
  };

  const measured: MeasuredGlyph[] = [];
  for (const item of inputs) {
    const baseFit = computeOpticalGlyphBalance(item.svgPathD, item.inkMask, size, viewHalfSpan);
    if (!baseFit) return null;
    const b0 = baseFit.balance;

    let left = size;
    let top = size;
    let right = 0;
    let bottom = 0;
    const edges: [number, number][] = [];
    for (let y = 0; y < size; y++) {
      let first = -1;
      let last = -1;
      for (let x = 0; x < size; x++) {
        if ((item.inkMask[y * size + x] ?? 0) > 0.1) {
          if (first < 0) first = x;
          last = x;
        }
      }
      if (first < 0) continue;
      if (first < left) left = first;
      if (last + 1 > right) right = last + 1;
      if (y < top) top = y;
      bottom = y + 1;
      edges.push([first, y], [last + 1, y], [first, y + 1], [last + 1, y + 1]);
    }
    const hullPx = computeConvexHullCentroid(edges);
    const cxWorld = (left + (right - left) / 2) * pxToWorld - viewHalfSpan;
    const cyWorld = (top + (bottom - top) / 2) * pxToWorld - viewHalfSpan;
    const hullXWorld = hullPx.x * pxToWorld - viewHalfSpan;
    const hullYWorld = hullPx.y * pxToWorld - viewHalfSpan;
    const optCenterX = cxWorld + cfg.hullCenteringWeight * (hullXWorld - cxWorld);
    const starfieldDy1 = -cfg.hullCenteringWeight * (hullYWorld - cyWorld);

    let minY1 = Number.POSITIVE_INFINITY;
    let maxWallProj1 = Number.NEGATIVE_INFINITY;
    for (let py = top; py < bottom; py++) {
      const wy1 = (py + 0.5) * pxToWorld - viewHalfSpan - cyWorld;
      for (let px = left; px < right; px++) {
        if ((item.inkMask[py * size + px] ?? 0) <= 0.25) continue;
        const wx1 = (px + 0.5) * pxToWorld - viewHalfSpan - optCenterX;
        if (wy1 < minY1) minY1 = wy1;
        const proj = 0.5 * Math.abs(wx1) + sqrt3Half * wy1;
        if (proj > maxWallProj1) maxWallProj1 = proj;
      }
    }

    let lo = cfg.minScale;
    let hi = cfg.maxScale;
    for (let step = 0; step < 24; step++) {
      const mid = 0.5 * (lo + hi);
      const { topClr, vClr } = evalDyAndClearances(mid, minY1, maxWallProj1, starfieldDy1);
      if (Math.min(topClr, vClr) >= cfg.minPocketClearance) {
        lo = mid;
      } else {
        hi = mid;
      }
    }
    const sMax = Math.max(cfg.minScale, lo);
    const rOuter0 = Math.hypot(b0.boxWidth, b0.boxHeight) / Math.SQRT2;
    const w0 =
      Math.pow(Math.max(1e-4, b0.rawOpticalMass), cfg.massExponentAlpha) *
      Math.pow(Math.max(1e-4, rOuter0), 1 - cfg.massExponentAlpha) *
      Math.pow(Math.max(0.06, b0.p90InkDepth) / 0.2, cfg.stemExponentBeta);

    measured.push({
      key: item.key,
      svgPathD: item.svgPathD,
      baseBalance: b0,
      cxWorld,
      cyWorld,
      optCenterX,
      starfieldDy1,
      minY1,
      maxWallProj1,
      rOuter0,
      w0,
      sMax,
    });
  }

  let bestTarget = cfg.preferredTargetWeight;
  let bestLoss = Number.POSITIVE_INFINITY;
  for (let t = 1.05; t <= 1.75; t += 0.002) {
    const weights = measured.map((m) => {
      const s = Math.max(cfg.minScale, Math.min(m.sMax, Math.pow(t / m.w0, 1 / gamma)));
      return m.w0 * Math.pow(s, gamma);
    });
    const meanW = weights.reduce((acc, w) => acc + w, 0) / weights.length;
    const variance =
      weights.reduce((acc, w) => acc + (w - meanW) * (w - meanW), 0) / weights.length;
    // Primary objective: minimize across-set perceptual weight variance; gentle tie-breaker toward generous 4.6 mm presence
    const loss =
      variance + 0.0025 * (t - cfg.preferredTargetWeight) * (t - cfg.preferredTargetWeight);
    if (loss < bestLoss) {
      bestLoss = loss;
      bestTarget = t;
    }
  }

  const glyphs: SetIsoWeightSolvedGlyph[] = [];
  const balMasses: number[] = [];
  const percWeights: number[] = [];

  for (const m of measured) {
    const s = Math.max(cfg.minScale, Math.min(m.sMax, Math.pow(bestTarget / m.w0, 1 / gamma)));
    const dx = -m.optCenterX * s;
    const baseTy = -m.cyWorld * s;
    const { dy, topClr, vClr } = evalDyAndClearances(s, m.minY1, m.maxWallProj1, m.starfieldDy1);
    const transformed = transformSvgPathUniform(m.svgPathD, s, dx, baseTy + dy);
    if (!transformed) return null;

    const scaledP90 = m.baseBalance.p90InkDepth * s;
    const scaledBoxCov = m.baseBalance.boxCoverage;
    const solidityDiagnosis: SolidityDiagnosis =
      scaledP90 < 0.14
        ? 'too_hollow'
        : scaledP90 > 0.29 || (scaledBoxCov > 0.75 && scaledP90 > 0.26)
          ? 'too_solid'
          : 'articulated_solid';

    const balMass = m.baseBalance.rawOpticalMass * s * s;
    const percWeight = m.w0 * Math.pow(s, gamma);
    balMasses.push(balMass);
    percWeights.push(percWeight);

    glyphs.push({
      key: m.key,
      maxFeasibleScale: round4(m.sMax),
      balancedSvgPathD: transformed,
      balance: {
        ...m.baseBalance,
        maxInscribedRadius: round4(m.baseBalance.maxInscribedRadius * s),
        p90InkDepth: round4(scaledP90),
        meanInkDepth: round4(m.baseBalance.meanInkDepth * s),
        solidityDiagnosis,
        scaleMultiplier: round4(s),
        dx: round4(dx),
        dy: round4(dy),
        balancedOpticalMass: round4(balMass),
        perceptualWeight: round4(percWeight),
        topBlurbClearance: round4(topClr),
        vWallClearance: round4(vClr),
      },
    });
  }

  const massMean = meanOfNumbers(balMasses);
  const weightMean = meanOfNumbers(percWeights);

  return {
    targetPerceptualWeight: round4(bestTarget),
    balancedOpticalMassMean: round4(massMean),
    balancedOpticalMassCv: round4(cvOfNumbers(balMasses, massMean)),
    perceptualWeightMean: round4(weightMean),
    perceptualWeightCv: round4(cvOfNumbers(percWeights, weightMean)),
    glyphs,
  };
};

/**
 * Measures objective Forsythe/Attneave perimeter-to-area visual complexity (`P / sqrt(4 * pi * A)`,
 * where `1.0` = circle) and disconnected foreground part count (`connectedPartCount`) on a binary
 * `[0, 1]` ink mask (`size x size`).
 */
export const computeForsytheShapeComplexity = (
  inkMask: Float32Array,
  size: number,
  inkThreshold = 0.5,
): {
  readonly forsythePerimeterComplexity: number;
  readonly connectedPartCount: number;
} => {
  let areaPx = 0;
  let perimEdges = 0;
  const total = size * size;
  const visited = new Uint8Array(total);
  const queue = new Int32Array(total);
  let connectedPartCount = 0;

  const isInk = (x: number, y: number): boolean => {
    if (x < 0 || x >= size || y < 0 || y >= size) return false;
    return (inkMask[y * size + x] ?? 0) >= inkThreshold;
  };

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      if (!isInk(x, y)) continue;
      areaPx++;
      if (!isInk(x - 1, y)) perimEdges++;
      if (!isInk(x + 1, y)) perimEdges++;
      if (!isInk(x, y - 1)) perimEdges++;
      if (!isInk(x, y + 1)) perimEdges++;

      const startIdx = y * size + x;
      if (visited[startIdx] !== 0) continue;
      let head = 0;
      let tail = 0;
      visited[startIdx] = 1;
      queue[tail] = startIdx;
      tail++;
      while (head < tail) {
        const curr = queue[head]!;
        head++;
        const cx = curr % size;
        const cy = (curr - cx) / size;
        for (let dy = -1; dy <= 1; dy++) {
          for (let dx = -1; dx <= 1; dx++) {
            if (dx === 0 && dy === 0) continue;
            const nx = cx + dx;
            const ny = cy + dy;
            if (nx < 0 || nx >= size || ny < 0 || ny >= size) continue;
            const nIdx = ny * size + nx;
            if (visited[nIdx] === 0 && (inkMask[nIdx] ?? 0) >= inkThreshold) {
              visited[nIdx] = 1;
              queue[tail] = nIdx;
              tail++;
            }
          }
        }
      }
      if (tail >= 6) {
        connectedPartCount++;
      }
    }
  }

  // Orthogonal grid perimeter overestimates smooth Euclidean perimeter by ~4/pi (~1.273); normalize by 0.7854
  const euclideanPerimApprox = perimEdges * (Math.PI / 4);
  const forsythePerimeterComplexity =
    areaPx > 0 ? euclideanPerimApprox / Math.sqrt(4 * Math.PI * areaPx) : 0;

  return {
    forsythePerimeterComplexity: round4(forsythePerimeterComplexity),
    connectedPartCount,
  };
};

/**
 * Independent Empirical BGG + Psychophysical Player Iconography Predictor.
 *
 * Grounded purely in:
 * 1. BGG empirical player review residuals (`top50_reviews.jsonl` + 18-game benchmark corpus):
 *    - `squintLegibility01` (34% weight): BGG #1 harshest rating penalty (`Δr = -0.83`, `32.2%` bounce `r <= 5`)
 *      for tiny, faint, or ink-closed micro-details across the table (`4.6 mm` print scale).
 *    - `semanticTransparency01` (30% weight): McDougall, Curry & de Bruijn (1999/2000) initial comprehension +
 *      ISO 9186 blind multi-orientation recognition + BGG `"cryptic hieroglyphics"` penalty (`Δr = -0.29`).
 *    - `distinctiveness01` (20% weight): BGG `"icons look too similar / not colorblind friendly"` (`Δr = -0.40`).
 *    - `visualSimplicity01` (16% weight): Forsythe, Mulhern & Sawey (2008) objective perimeter-to-area simplicity
 *      and connected-component coherence (`Δr = -0.33` on `"cluttered / fiddly / busy"` icons).
 *
 * ZERO parameters are fit to any personal user icon selection.
 */
export const computeEmpiricalPlayerIconScore = (input: {
  readonly printPhysics: IconPrintPhysics;
  readonly p90InkDepth: number;
  readonly forsythePerimeterComplexity: number;
  readonly connectedPartCount: number;
  readonly decisionEval: DecisionModelEval;
  readonly semanticFitMean01: number;
  readonly tabletopLegibilityMean01: number;
  readonly meanCrossPowerSeparation: number;
  readonly meanCvdNeighborSeparation: number;
}): EmpiricalPlayerIconScore => {
  // 1. Squint & Across-Table Contrast Survivability (BGG Δr = -0.83, 32.2% bounce):
  // Faint wireframe stems (p90InkDepth < 0.14) wash out at 90 cm; closing micro-holes fail counterSurvival.
  const stemContrast01 =
    input.p90InkDepth < 0.14
      ? clamp01(input.p90InkDepth / 0.14)
      : input.p90InkDepth > 0.42
        ? clamp01(1 - (input.p90InkDepth - 0.42) / 0.35)
        : 1;
  const squintLegibility01 = clamp01(
    0.34 * input.printPhysics.erosionSurvival +
      0.24 * input.printPhysics.counterSurvival +
      0.22 * stemContrast01 +
      0.2 * input.tabletopLegibilityMean01,
  );

  // 2. Forsythe Objective Visual Simplicity (Forsythe et al. 2008 + McDougall visual search latency):
  // Clean single/dual iconic forms sit in P/sqrt(4*pi*A) <= 2.6 and 1..3 connected components.
  const perimPenalty =
    input.forsythePerimeterComplexity <= 2.6 ? 0 : (input.forsythePerimeterComplexity - 2.6) / 2.6;
  const fragmentPenalty =
    input.connectedPartCount <= 2
      ? 0
      : input.connectedPartCount === 3
        ? 0.06
        : 0.12 * (input.connectedPartCount - 2);
  const visualSimplicity01 = clamp01(1 - perimPenalty - fragmentPenalty);

  // 3. McDougall Semantic Transparency & Blind Comprehension (ISO 9186 + BGG cryptic-grammar avoidance):
  const blindMatch01 = clamp01(
    0.65 * input.decisionEval.meanTruePowerPosterior + 0.35 * input.decisionEval.shannonClarity,
  );
  const semanticTransparency01 = clamp01(0.55 * blindMatch01 + 0.45 * input.semanticFitMean01);

  // 4. Cross-Power & Red-Green CVD Distinctiveness (BGG Δr = -0.40):
  const distinctiveness01 = clamp01(
    0.55 * input.meanCrossPowerSeparation + 0.45 * input.meanCvdNeighborSeparation,
  );

  const empiricalPlayerScore100 =
    (0.34 * squintLegibility01 +
      0.3 * semanticTransparency01 +
      0.2 * distinctiveness01 +
      0.16 * visualSimplicity01) *
    100;

  return {
    squintLegibility01: round4(squintLegibility01),
    visualSimplicity01: round4(visualSimplicity01),
    semanticTransparency01: round4(semanticTransparency01),
    distinctiveness01: round4(distinctiveness01),
    forsythePerimeterComplexity: round4(input.forsythePerimeterComplexity),
    connectedPartCount: input.connectedPartCount,
    empiricalPlayerScore100: round2(empiricalPlayerScore100),
  };
};
