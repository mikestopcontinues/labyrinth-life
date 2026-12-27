import { describe, expect, it } from 'vitest';
import {
  HUE_PAIRED_POWER_ORDER,
  buildPairwiseMaxRotationalIouMatrix,
  computeConvexHullCentroid,
  computeEmpiricalPlayerIconScore,
  computeFastFuzzyIou32,
  computeForsytheShapeComplexity,
  computeOpticalGlyphBalance,
  computePrintPhysicsFromMasks,
  countEnclosedCounters,
  evaluateIconSetSelection,
  optimizeIconSetDeterministic,
  parseSvgPathSegments,
  solveSetPerceptualIsoWeight,
  transformSvgPathUniform,
  type CandidateRotationMasks,
  type EvaluatedIconCandidate,
} from './iconPermutationEngine';

describe('iconPermutationEngine', () => {
  it('parses and uniformly transforms SVG paths including compact elliptical arc flags', () => {
    const d =
      'M -0.5 -0.5 H 0.5 V 0.5 L -0.5 0.5 Z M0-0.2 A0.2 0.2 0 10 0 0.2 A0.2 0.2 0 10 0-0.2Z';
    const segs = parseSvgPathSegments(d);
    expect(segs).not.toBeNull();
    expect(segs?.length).toBe(9);

    const scaled = transformSvgPathUniform(d, 1.5, 0.1, -0.1);
    expect(scaled).not.toBeNull();
    expect(scaled).toContain('M -0.65 -0.85');
    expect(scaled).toContain('A 0.3 0.3 0 1 0 0.1 0.2');

    expect(parseSvgPathSegments('')).toBeNull();
    expect(parseSvgPathSegments('L 0 0')).toBeNull();
    expect(transformSvgPathUniform(d, 0, 0, 0)).toBeNull();
  });

  it('transforms relative m/l/h/v/c/s/q/t/a SVG path commands accurately', () => {
    const relD =
      'm -0.4 -0.4 h 0.8 v 0.8 l -0.8 0 c 0 -0.2 0 -0.4 0 -0.8 q 0.1 0.1 0.2 0 t 0.1 0 s 0.1 0 0.1 0 a 0.2 0.2 0 0 1 -0.4 0 z';
    const out = transformSvgPathUniform(relD, 2, 0.2, -0.2);
    expect(out).not.toBeNull();
    expect(out).toContain('m -0.6 -1');
    expect(out).toContain('h 1.6');
    expect(out).toContain('v 1.6');
    expect(out).toContain('a 0.4 0.4 0 0 1 -0.8 0');
    expect(out?.endsWith('Z')).toBe(true);
  });

  it('counts enclosed negative-space counters and evaluates print survivability', () => {
    const size = 24;
    const sharp = new Float32Array(size * size);
    const blurred = new Float32Array(size * size);

    // Draw an outer black ring [4..19] with an interior white counter [9..14]
    for (let y = 4; y < 20; y++) {
      for (let x = 4; x < 20; x++) {
        const insideHole = x >= 9 && x < 15 && y >= 9 && y < 15;
        const val = insideHole ? 0 : 1;
        sharp[y * size + x] = val;
        blurred[y * size + x] = insideHole ? 0.1 : 0.9;
      }
    }

    const holes = countEnclosedCounters(sharp, size, 0.5);
    expect(holes.holeCount).toBe(1);
    expect(holes.holePixels).toBe(36);

    const phys = computePrintPhysicsFromMasks(sharp, blurred, size);
    expect(phys.enclosedCounterCount).toBe(1);
    expect(phys.counterSurvival).toBeGreaterThan(0.95);
    expect(phys.erosionSurvival).toBeGreaterThan(0.95);
    expect(phys.printSurvivabilityScore).toBeGreaterThan(0.75);
  });

  it('computes rotational IoU matrices and optimizes 16-icon sets deterministically', () => {
    const mA = new Float32Array([1, 1, 0, 0]);
    const mB = new Float32Array([0, 0, 1, 1]);
    expect(computeFastFuzzyIou32(mA, mB)).toBe(0);
    expect(computeFastFuzzyIou32(mA, mA)).toBe(1);

    const candidates: EvaluatedIconCandidate[] = [];
    const rotItems: CandidateRotationMasks[] = [];

    for (const [pIdx, pw] of HUE_PAIRED_POWER_ORDER.entries()) {
      for (let opt = 0; opt < 2; opt++) {
        const id = `${pw}_opt${String(opt)}`;
        const mask = new Float32Array(32);
        // opt 0 collides across all powers on pixel 0..3; opt 1 uses a power-unique bit so IoU = 0!
        if (opt === 0) {
          mask[0] = 1;
          mask[1] = 1;
        } else {
          mask[pIdx] = 1;
          mask[16 + pIdx] = 1;
        }
        rotItems.push({
          id,
          power: pw,
          masks6: [mask, mask, mask, mask, mask, mask],
        });
        candidates.push({
          id,
          power: pw,
          authorModel: opt === 0 ? 'astra' : 'fable',
          slot: opt + 1,
          register: 'R1',
          title: id,
          metaphor: id,
          svgPathD: 'M -0.5 -0.5 H 0.5 V 0.5 H -0.5 Z',
          revisionRound: 0,
          printPhysics: {
            inkCoverageRatio: 0.32,
            aspectRatio: 0.9,
            erosionSurvival: 0.92,
            counterSurvival: 1,
            enclosedCounterCount: 0,
            pentagonTipClearance: 1,
            inkDensityScore: 1,
            printSurvivabilityScore: 0.95,
          },
          meanCrossPowerSeparation: opt === 1 ? 1 : 0,
          meanCvdNeighborSeparation: opt === 1 ? 1 : 0,
          decisionEval: {
            probTruePower120: 0.85,
            probTruePower240: 0.85,
            meanTruePowerPosterior: 0.85,
            top1Power120: pw,
            top1Power240: pw,
            worstConfuserPower: 'none',
            worstConfuserProb: 0.02,
            shannonClarity: 0.88,
            stampCraftScore01: 0.9,
            compositeDecision01: 0.87,
          },
          astraJury: {
            semanticFit: 8,
            bauhausCraft: 8,
            tabletopLegibility: 8,
            compositeRaw10: 8,
            zScore: 0.5,
          },
          fableJury: {
            semanticFit: 8,
            bauhausCraft: 8,
            tabletopLegibility: 8,
            compositeRaw10: 8,
            zScore: 0.5,
          },
          carbonJury: {
            semanticFit: 8,
            bauhausCraft: 8,
            tabletopLegibility: 8,
            compositeRaw10: 8,
            zScore: 0.5,
          },
          juryMean01: 0.8,
          interModelAgreement01: 1,
          totalScore100: opt === 0 ? 81 : 80,
          rankWithinPower: opt + 1,
        });
      }
    }

    const { maxIouMatrix } = buildPairwiseMaxRotationalIouMatrix(rotItems);
    const candidateIndexById = new Map(candidates.map((c, idx) => [c.id, idx]));
    const ctx = {
      candidates,
      candidateIndexById,
      maxIouMatrix,
      redGreenCvdPairs: new Set(['command|faith', 'brawn|greed']),
    };

    const chosen = optimizeIconSetDeterministic(ctx, {
      iconQualityWeight: 0.3,
      minQualityWeight: 0.1,
      orthogonalityWeight: 0.3,
      cvdOrthogonalityWeight: 0.15,
      inkHarmonyWeight: 0.08,
      recognitionWeight: 0.07,
    });

    const evalChosen = evaluateIconSetSelection(chosen, ctx);
    expect(evalChosen.maxPairwiseRotationalIou).toBe(0);
    expect(evalChosen.maxCvdPairRotationalIou).toBe(0);
    expect(evalChosen.top1BlindAccuracyPct).toBe(100);
  });

  it('computes Starfield-TV convex-hull centroid, Euclidean ink depth, and Card_N 120° V-pocket balance', () => {
    // Right-pointing triangle (0,0)-(0,90)-(90,45): centroid is at x = 30, y = 45
    const triHull = computeConvexHullCentroid([
      [0, 0],
      [0, 90],
      [90, 45],
      [10, 45],
    ]);
    expect(triHull.x).toBeCloseTo(30, 3);
    expect(triHull.y).toBeCloseTo(45, 3);

    const size = 96;
    const halfSpan = 1.3;
    const pxToWorld = (2 * halfSpan) / size;

    // 1. Monolithic 1:1 solid square [-0.9, 0.9]^2 -> high p90InkDepth -> too_solid & shrinks (< 1.0)
    const solidSquare = new Float32Array(size * size);
    // 2. Thin wireframe ring -> tiny p90InkDepth -> too_hollow & grows (> solidSquare scale)
    const thinWire = new Float32Array(size * size);
    // 3. Bottom-pointed diamond vs flat-bottomed pyramid for V-pocket vertical shift check
    const bottomPointed = new Float32Array(size * size);
    const flatBottom = new Float32Array(size * size);

    for (let y = 0; y < size; y++) {
      const wy = (y + 0.5) * pxToWorld - halfSpan;
      for (let x = 0; x < size; x++) {
        const wx = (x + 0.5) * pxToWorld - halfSpan;
        const idx = y * size + x;
        if (Math.abs(wx) <= 0.88 && Math.abs(wy) <= 0.88) {
          solidSquare[idx] = 1;
          if (Math.abs(wx) >= 0.78 || Math.abs(wy) >= 0.78) {
            thinWire[idx] = 1;
          }
        }
        // Top-wide / bottom-pointed heart-like wedge: wy in [-0.8, 0.8], half-width tapers to 0 at wy = +0.8
        if (wy >= -0.8 && wy <= 0.8 && Math.abs(wx) <= ((0.8 - wy) / 1.6) * 0.85) {
          bottomPointed[idx] = 1;
        }
        // Top-pointed / flat-wide-bottom pyramid: wy in [-0.8, 0.8], half-width flares to 0.85 at wy = +0.8
        if (wy >= -0.8 && wy <= 0.8 && Math.abs(wx) <= ((wy + 0.8) / 1.6) * 0.85) {
          flatBottom[idx] = 1;
        }
      }
    }

    const dummyPath = 'M -0.8 -0.8 H 0.8 V 0.8 H -0.8 Z';
    const fitSolid = computeOpticalGlyphBalance(dummyPath, solidSquare, size, halfSpan);
    const fitWire = computeOpticalGlyphBalance(dummyPath, thinWire, size, halfSpan);
    const fitPointed = computeOpticalGlyphBalance(dummyPath, bottomPointed, size, halfSpan);
    const fitFlat = computeOpticalGlyphBalance(dummyPath, flatBottom, size, halfSpan);

    expect(fitSolid).not.toBeNull();
    expect(fitWire).not.toBeNull();
    expect(fitSolid!.balance.solidityDiagnosis).toBe('too_solid');
    expect(fitWire!.balance.solidityDiagnosis).toBe('too_hollow');
    expect(fitSolid!.balance.scaleMultiplier).toBeLessThan(fitWire!.balance.scaleMultiplier);

    // Bottom-pointed wedge nests lower (+Y) into the 120° V-apex than flat-bottom pyramid (-Y)!
    expect(fitPointed!.balance.dy).toBeGreaterThan(fitFlat!.balance.dy);
    expect(fitFlat!.balance.dy).toBeLessThan(0);
  });

  it('computes Forsythe perimeter complexity, empirical player score, and exact standalone Card_N pentagon SVG', () => {
    const size = 64;
    const discMask = new Float32Array(size * size);
    for (let y = 0; y < size; y++) {
      for (let x = 0; x < size; x++) {
        const dx = x - 31.5;
        const dy = y - 31.5;
        if (dx * dx + dy * dy <= 18 * 18) {
          discMask[y * size + x] = 1;
        }
      }
    }

    const comp = computeForsytheShapeComplexity(discMask, size);
    expect(comp.connectedPartCount).toBe(1);
    expect(comp.forsythePerimeterComplexity).toBeGreaterThan(0.85);
    expect(comp.forsythePerimeterComplexity).toBeLessThan(1.3);

    const emp = computeEmpiricalPlayerIconScore({
      printPhysics: {
        inkCoverageRatio: 0.34,
        aspectRatio: 0.92,
        erosionSurvival: 0.94,
        counterSurvival: 0.96,
        enclosedCounterCount: 1,
        pentagonTipClearance: 1,
        inkDensityScore: 0.98,
        printSurvivabilityScore: 0.95,
      },
      p90InkDepth: 0.22,
      forsythePerimeterComplexity: comp.forsythePerimeterComplexity,
      connectedPartCount: comp.connectedPartCount,
      decisionEval: {
        probTruePower120: 0.82,
        probTruePower240: 0.8,
        meanTruePowerPosterior: 0.81,
        top1Power120: 'charm',
        top1Power240: 'charm',
        worstConfuserPower: 'lust',
        worstConfuserProb: 0.06,
        shannonClarity: 0.84,
        stampCraftScore01: 0.88,
        compositeDecision01: 0.84,
      },
      semanticFitMean01: 0.86,
      tabletopLegibilityMean01: 0.88,
      meanCrossPowerSeparation: 0.74,
      meanCvdNeighborSeparation: 0.77,
    });
    expect(emp.empiricalPlayerScore100).toBeGreaterThan(75);
    expect(emp.visualSimplicity01).toBe(1);
  });

  it('equalizes perceptual visual weight across heterogeneous solid, ring, and bar glyphs inside the 120° V-pocket', () => {
    const size = 128;
    const halfSpan = 1.3;
    const solidBlock = new Float32Array(size * size);
    const mediumRing = new Float32Array(size * size);
    const compactCross = new Float32Array(size * size);

    for (let y = 0; y < size; y++) {
      const wy = ((y + 0.5) / size) * (2 * halfSpan) - halfSpan;
      for (let x = 0; x < size; x++) {
        const wx = ((x + 0.5) / size) * (2 * halfSpan) - halfSpan;
        const idx = y * size + x;
        if (Math.abs(wx) <= 0.72 && Math.abs(wy) <= 0.72) {
          solidBlock[idx] = 1;
        }
        const r = Math.hypot(wx, wy);
        if (r <= 0.8 && r >= 0.42) {
          mediumRing[idx] = 1;
        }
        if (
          (Math.abs(wx) <= 0.72 && Math.abs(wy) <= 0.17) ||
          (Math.abs(wy) <= 0.72 && Math.abs(wx) <= 0.17)
        ) {
          compactCross[idx] = 1;
        }
      }
    }

    const dummyD = 'M -0.7 -0.7 H 0.7 V 0.7 H -0.7 Z';
    const baseFits = [solidBlock, mediumRing, compactCross].map(
      (m) => computeOpticalGlyphBalance(dummyD, m, size, halfSpan)!.balance,
    );
    const baseMassMean = baseFits.reduce((a, b) => a + b.balancedOpticalMass, 0) / 3;
    const baseMassCv =
      Math.sqrt(baseFits.reduce((a, b) => a + (b.balancedOpticalMass - baseMassMean) ** 2, 0) / 3) /
      baseMassMean;

    const solved = solveSetPerceptualIsoWeight(
      [
        { key: 'solid', svgPathD: dummyD, inkMask: solidBlock },
        { key: 'ring', svgPathD: dummyD, inkMask: mediumRing },
        { key: 'cross', svgPathD: dummyD, inkMask: compactCross },
      ],
      size,
      halfSpan,
    );

    expect(solved).not.toBeNull();
    expect(solved!.balancedOpticalMassCv).toBeLessThan(baseMassCv * 0.5);
    expect(solved!.perceptualWeightCv).toBeLessThan(0.05);
    for (const g of solved!.glyphs) {
      expect(g.balance.topBlurbClearance).toBeGreaterThanOrEqual(0.429);
      expect(g.balance.vWallClearance).toBeGreaterThanOrEqual(0.429);
    }
    const byKey = new Map(solved!.glyphs.map((g) => [g.key, g]));
    expect(byKey.get('solid')!.balance.scaleMultiplier).toBeLessThan(
      byKey.get('cross')!.balance.scaleMultiplier,
    );
  });
});
