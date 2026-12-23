import type { TargetCurvePoint } from './schemas';

const PLAYERS = [2, 3, 4, 5, 6] as const;
const CANON_TARGET_BY_P: Readonly<Record<number, number>> = {
  2: 24,
  3: 20,
  4: 18,
  5: 16,
  6: 15,
};

const RBF_LENGTH_SCALE = 4.5;
const MONTE_CARLO_DRAWS = 2000;
const GP_SIGNAL_CORR = 0.992;

export type TargetConfidenceLevel = 'high' | 'moderate' | 'low';

export interface TargetBellPoint {
  readonly target: number;
  /** Smooth probability density scaled to % per integer point target. */
  readonly densityPct: number;
}

export interface PlayerTargetPosterior {
  readonly players: number;
  readonly targets: readonly number[];
  /** Exact discrete posterior P(T_p* = t | data) for each target in `targets` (sums to 1). */
  readonly probByTarget: ReadonlyMap<number, number>;
  /** Smooth bell-curve density samples across [minTarget..maxTarget] at 0.25-pt resolution. */
  readonly bellCurve: readonly TargetBellPoint[];
  readonly modeTarget: number;
  readonly modeProb: number;
  readonly meanTarget: number;
  readonly sdTarget: number;
  /** Exact 90% credible interval [p05, p95] for the optimal point target T_p*. */
  readonly ci90: readonly [number, number];
  /** Posterior probability that the true optimal target lies within ±1 pt of modeTarget. */
  readonly withinOneProb: number;
  readonly confidenceLevel: TargetConfidenceLevel;
  readonly maxDensityPct: number;
}

function curvePointUtility(pt: TargetCurvePoint): number {
  return pt.jointP - (pt.pOk < 0.5 ? 25 * (0.5 - pt.pOk) : 0);
}

function hashString(s: string): number {
  let h = 2166136261 >>> 0;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

function makeNormalSampler(seed: number): () => number {
  let a = seed >>> 0;
  const rand = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  let spare: number | null = null;
  return () => {
    if (spare !== null) {
      const val = spare;
      spare = null;
      return val;
    }
    const u1 = Math.max(1e-12, rand());
    const u2 = rand();
    const r = Math.sqrt(-2 * Math.log(u1));
    const th = 2 * Math.PI * u2;
    spare = r * Math.sin(th);
    return r * Math.cos(th);
  };
}

/**
 * Computes lower-triangular Cholesky factor `L` of an `m x m` symmetric positive-definite
 * correlation matrix stored in row-major `Float64Array`.
 */
function choleskyLower(mat: Float64Array, m: number): Float64Array {
  const L = new Float64Array(m * m);
  for (let i = 0; i < m; i++) {
    for (let j = 0; j <= i; j++) {
      let sum = mat[i * m + j]!;
      for (let k = 0; k < j; k++) {
        sum -= L[i * m + k]! * L[j * m + k]!;
      }
      if (i === j) {
        L[i * m + j] = Math.sqrt(Math.max(1e-9, sum));
      } else {
        const denom = L[j * m + j]!;
        L[i * m + j] = denom > 1e-9 ? sum / denom : 0;
      }
    }
  }
  return L;
}

/**
 * Computes the Bayesian optimal-target posterior `P(T_p* = t | data)` for a single player count
 * via correlated Gaussian-process Thompson sampling over the player count's `TargetCurvePoint[]`.
 *
 * - Tall, narrow bell curve = high confidence in a specific point target.
 * - Wide, flat bell curve = high uncertainty (needs more GPU games).
 * - Multi-peaked curve = genuinely competing local optima (e.g. sprint vs. deep game).
 */
export function computePlayerTargetPosterior(
  players: number,
  rawPoints: readonly TargetCurvePoint[],
  seedKey = 'default',
): PlayerTargetPosterior | null {
  if (rawPoints.length === 0) return null;
  const pts = rawPoints.toSorted((a, b) => a.target - b.target);
  const m = pts.length;
  const targets = pts.map((pt) => pt.target);
  const canonT = CANON_TARGET_BY_P[players] ?? 18;

  if (m === 1) {
    const t0 = targets[0]!;
    return {
      players,
      targets,
      probByTarget: new Map([[t0, 1]]),
      bellCurve: [{ target: t0, densityPct: 100 }],
      modeTarget: t0,
      modeProb: 1,
      meanTarget: t0,
      sdTarget: 0,
      ci90: [t0, t0],
      withinOneProb: 1,
      confidenceLevel: 'high',
      maxDensityPct: 100,
    };
  }

  const means = new Float64Array(m);
  const sds = new Float64Array(m);
  for (let i = 0; i < m; i++) {
    const pt = pts[i]!;
    means[i] = curvePointUtility(pt);
    // 0.55 AI weight maps pm SE onto jointP uncertainty; floor avoids degenerate 0-SD collapse
    sds[i] = Math.max(0.22, 0.55 * Math.max(0, pt.se));
  }

  // Smooth uniform RBF correlation matrix matching the backend 1D GP length scale (4.5 pts).
  // Measured points already express higher precision via smaller `pt.se` and GP-conditioned
  // neighbors; injecting independent white-noise nuggets on `pt.n > 0` would artificially spike
  // measured targets in `argmax` Thompson sampling.
  const corrMat = new Float64Array(m * m);
  for (let i = 0; i < m; i++) {
    corrMat[i * m + i] = 1.0;
    for (let j = 0; j < i; j++) {
      const d = (targets[i]! - targets[j]!) / RBF_LENGTH_SCALE;
      const k = GP_SIGNAL_CORR * Math.exp(-0.5 * d * d);
      corrMat[i * m + j] = k;
      corrMat[j * m + i] = k;
    }
  }
  const L = choleskyLower(corrMat, m);

  const randn = makeNormalSampler(hashString(`${seedKey}:bell:p${players}`));
  const z = new Float64Array(m);
  const counts = new Uint32Array(m);

  for (let draw = 0; draw < MONTE_CARLO_DRAWS; draw++) {
    for (let i = 0; i < m; i++) z[i] = randn();
    let bestIdx = 0;
    let bestVal = -Infinity;
    for (let i = 0; i < m; i++) {
      let eps = 0;
      const rowOff = i * m;
      for (let j = 0; j <= i; j++) {
        eps += L[rowOff + j]! * z[j]!;
      }
      const val = means[i]! + sds[i]! * eps;
      if (
        val > bestVal + 1e-9 ||
        (Math.abs(val - bestVal) <= 1e-9 &&
          Math.abs(targets[i]! - canonT) < Math.abs(targets[bestIdx]! - canonT))
      ) {
        bestVal = val;
        bestIdx = i;
      }
    }
    counts[bestIdx]! += 1;
  }

  const probByTarget = new Map<number, number>();
  let modeIdx = 0;
  let modeProb = -1;
  let meanTarget = 0;
  for (let i = 0; i < m; i++) {
    const p = counts[i]! / MONTE_CARLO_DRAWS;
    probByTarget.set(targets[i]!, p);
    meanTarget += targets[i]! * p;
    if (
      p > modeProb + 1e-9 ||
      (Math.abs(p - modeProb) <= 1e-9 &&
        Math.abs(targets[i]! - canonT) < Math.abs(targets[modeIdx]! - canonT))
    ) {
      modeProb = p;
      modeIdx = i;
    }
  }

  let varTarget = 0;
  for (let i = 0; i < m; i++) {
    const p = counts[i]! / MONTE_CARLO_DRAWS;
    varTarget += p * (targets[i]! - meanTarget) ** 2;
  }
  const sdTarget = Math.sqrt(Math.max(0, varTarget));

  let cum = 0;
  let ciLo = targets[0]!;
  let ciHi = targets[m - 1]!;
  let foundLo = false;
  let foundHi = false;
  for (let i = 0; i < m; i++) {
    cum += counts[i]! / MONTE_CARLO_DRAWS;
    if (!foundLo && cum >= 0.05) {
      ciLo = targets[i]!;
      foundLo = true;
    }
    if (!foundHi && cum >= 0.95) {
      ciHi = targets[i]!;
      foundHi = true;
    }
  }

  const modeTarget = targets[modeIdx]!;
  let withinOneProb = 0;
  for (let i = 0; i < m; i++) {
    if (Math.abs(targets[i]! - modeTarget) <= 1) {
      withinOneProb += counts[i]! / MONTE_CARLO_DRAWS;
    }
  }

  const confidenceLevel: TargetConfidenceLevel =
    withinOneProb >= 0.75 ? 'high' : withinOneProb >= 0.45 ? 'moderate' : 'low';

  // Smooth continuous bell curve via Gaussian KDE over [tMin..tMax] at 0.25-pt grid.
  // Bandwidth adapts gently to posterior spread so crisp peaks stay sharp and wide posteriors stay smooth.
  const h = Math.max(0.55, Math.min(1.6, 0.42 * sdTarget + 0.45));
  const normConst = 1 / (h * Math.sqrt(2 * Math.PI));
  const tMin = targets[0]!;
  const tMax = targets[m - 1]!;
  const step = 0.25;
  const bellCurve: TargetBellPoint[] = [];
  let maxDensityPct = 0;

  // Evaluate raw KDE then normalize over [tMin, tMax] so boundary-clipped distributions still integrate to 100%
  const rawDensities: number[] = [];
  const xs: number[] = [];
  for (let x = tMin; x <= tMax + 1e-6; x += step) {
    const xRounded = Math.round(x * 100) / 100;
    let d = 0;
    for (let i = 0; i < m; i++) {
      const p = counts[i]! / MONTE_CARLO_DRAWS;
      if (p <= 0) continue;
      const u = (xRounded - targets[i]!) / h;
      d += p * normConst * Math.exp(-0.5 * u * u);
    }
    xs.push(xRounded);
    rawDensities.push(d);
  }

  // Trapezoidal integral so total area under each player count's bell curve = 100%
  let area = 0;
  for (let i = 1; i < rawDensities.length; i++) {
    area += 0.5 * (rawDensities[i - 1]! + rawDensities[i]!) * step;
  }
  const scale = area > 1e-9 ? 100 / area : 100;

  for (let i = 0; i < xs.length; i++) {
    const densityPct = Math.round(rawDensities[i]! * scale * 100) / 100;
    if (densityPct > maxDensityPct) maxDensityPct = densityPct;
    bellCurve.push({ target: xs[i]!, densityPct });
  }

  return {
    players,
    targets,
    probByTarget,
    bellCurve,
    modeTarget,
    modeProb,
    meanTarget: Math.round(meanTarget * 10) / 10,
    sdTarget: Math.round(sdTarget * 100) / 100,
    ci90: [ciLo, ciHi],
    withinOneProb,
    confidenceLevel,
    maxDensityPct,
  };
}

export function computeAllPlayerTargetPosteriors(
  curves: readonly TargetCurvePoint[],
  seedKey = 'default',
): ReadonlyMap<number, PlayerTargetPosterior> {
  const grouped = new Map<number, TargetCurvePoint[]>();
  for (const p of PLAYERS) grouped.set(p, []);
  for (const pt of curves) {
    grouped.get(pt.players)?.push(pt);
  }
  const out = new Map<number, PlayerTargetPosterior>();
  for (const p of PLAYERS) {
    const post = computePlayerTargetPosterior(p, grouped.get(p) ?? [], seedKey);
    if (post) out.set(p, post);
  }
  return out;
}
