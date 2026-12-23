import { describe, expect, it } from 'vitest';
import type { TargetCurvePoint } from './schemas';
import { computeAllPlayerTargetPosteriors, computePlayerTargetPosterior } from './targetConfidence';

function makeCurve(
  players: number,
  peakTarget: number,
  se: number,
  n: number,
  curvature = 0.35,
): TargetCurvePoint[] {
  const pts: TargetCurvePoint[] = [];
  for (let t = 10; t <= 30; t++) {
    const dist = t - peakTarget;
    const pm = 86 - curvature * dist * dist;
    pts.push({
      players,
      target: t,
      n,
      isOpt: t === peakTarget,
      pm,
      se,
      ci90Lo: pm - 1.64 * se,
      ci90Hi: pm + 1.64 * se,
      turns: 20 + t,
      p95: Math.round((20 + t) * 1.4),
      sdPct: 1,
      skill: 78,
      pacing: 90,
      arc: 82,
      fairness: 84,
      lossPct: 9,
      pOk: 0.98,
      bggDelta: 0,
      jointP: Math.round((0.55 * pm + 0.45 * 88) * 100) / 100,
    });
  }
  return pts;
}

describe('targetConfidence Bayesian bell-curve posterior', () => {
  it('produces a tall, narrow bell curve when well-measured and sharply peaked', () => {
    const sharp = computePlayerTargetPosterior(4, makeCurve(4, 18, 0.35, 60, 0.5), 'cfg-sharp')!;
    expect(sharp.modeTarget).toBe(18);
    expect(sharp.withinOneProb).toBeGreaterThan(0.85);
    expect(sharp.confidenceLevel).toBe('high');
    expect(sharp.ci90[0]).toBeGreaterThanOrEqual(16);
    expect(sharp.ci90[1]).toBeLessThanOrEqual(20);
    expect(sharp.maxDensityPct).toBeGreaterThan(25);
  });

  it('produces a wide, low bell curve when flat and uncertain (surrogate-only)', () => {
    const sharp = computePlayerTargetPosterior(4, makeCurve(4, 18, 0.35, 60, 0.5), 'cfg-cmp')!;
    const flat = computePlayerTargetPosterior(2, makeCurve(2, 24, 3.8, 0, 0.04), 'cfg-cmp')!;
    expect(flat.sdTarget).toBeGreaterThan(sharp.sdTarget * 2);
    expect(flat.maxDensityPct).toBeLessThan(sharp.maxDensityPct * 0.5);
    expect(flat.ci90[1] - flat.ci90[0]).toBeGreaterThan(sharp.ci90[1] - sharp.ci90[0]);
  });

  it('computes normalized bell curves across all 5 player counts whose probabilities sum to 1', () => {
    const all = [
      ...makeCurve(2, 25, 1.2, 24),
      ...makeCurve(3, 21, 0.8, 36),
      ...makeCurve(4, 18, 0.5, 48),
      ...makeCurve(5, 16, 0.9, 36),
      ...makeCurve(6, 14, 1.4, 18),
    ];
    const map = computeAllPlayerTargetPosteriors(all, 'cfg-5p');
    expect(map.size).toBe(5);
    for (const p of [2, 3, 4, 5, 6]) {
      const post = map.get(p)!;
      const sum = [...post.probByTarget.values()].reduce((a, b) => a + b, 0);
      expect(sum).toBeCloseTo(1.0, 5);
      expect(post.bellCurve.length).toBeGreaterThan(40);
    }
  });

  it('does not create jagged probability spikes on sparsely measured off-peak points', () => {
    const smooth = makeCurve(2, 29, 2.4, 0, 0.08).map((pt) =>
      pt.target === 26 || pt.target === 32 ? { ...pt, n: 6, se: 2.1 } : pt,
    );
    const post = computePlayerTargetPosterior(2, smooth, 'cfg-no-teeth')!;
    const pPeak = post.probByTarget.get(29) ?? 0;
    const pMeasLeft = post.probByTarget.get(26) ?? 0;
    const pUnmeasLeft = post.probByTarget.get(27) ?? 0;
    const pMeasRight = post.probByTarget.get(32) ?? 0;
    const pUnmeasRight = post.probByTarget.get(31) ?? 0;
    expect(post.modeTarget).toBeGreaterThanOrEqual(28);
    expect(post.modeTarget).toBeLessThanOrEqual(30);
    expect(pPeak).toBeGreaterThan(pMeasLeft);
    expect(pPeak).toBeGreaterThan(pMeasRight);
    // Off-peak measured points should not spike sharply above closer unmeasured neighbors
    expect(pMeasLeft).toBeLessThanOrEqual(pUnmeasLeft + 0.03);
    expect(pMeasRight).toBeLessThanOrEqual(pUnmeasRight + 0.03);
  });
});
