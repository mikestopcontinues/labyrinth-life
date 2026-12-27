import * as v from 'valibot';

export const HEX_ROTATION_DEGREES = [0, 60, 120, 180, 240, 300] as const;

export const GlyphPairRotationalSimilaritySchema = v.object({
  powerA: v.string(),
  powerB: v.string(),
  maxRotationalIou: v.number(),
  worstRelativeRotationDeg: v.number(),
  isRedGreenCvdCollisionPair: v.boolean(),
});

export type GlyphPairRotationalSimilarity = v.InferOutput<
  typeof GlyphPairRotationalSimilaritySchema
>;

export const GlyphOpticalMetaSchema = v.object({
  power: v.string(),
  metaphor: v.string(),
  topologicalClass: v.string(),
  inkCoverageRatio: v.number(),
  blackOnFillWcagContrast: v.number(),
});

export type GlyphOpticalMeta = v.InferOutput<typeof GlyphOpticalMetaSchema>;

export const IconSystemAuditReportSchema = v.object({
  generatedAt: v.string(),
  visualBaseline: v.literal('Card_N (T2b_trim_outer_bare_icons)'),
  totalGlyphs: v.number(),
  totalPairsEvaluated: v.number(),
  totalRotatedComparisons: v.number(),
  maxPairwiseRotationalIou: v.number(),
  maxCvdCollisionPairRotationalIou: v.number(),
  pairsAbovePoint60Threshold: v.number(),
  minWcagBlackContrastAcross16Colors: v.number(),
  passedPreAttentiveOrthogonality: v.boolean(),
  glyphs: v.array(GlyphOpticalMetaSchema),
  topClosestPairs: v.array(GlyphPairRotationalSimilaritySchema),
  cvdCollisionPairChecks: v.array(GlyphPairRotationalSimilaritySchema),
});

export type IconSystemAuditReport = v.InferOutput<typeof IconSystemAuditReportSchema>;

export const GLYPH_DESIGN_NOTES: Readonly<
  Record<string, { readonly metaphor: string; readonly topologicalClass: string }>
> = {
  command: {
    metaphor: 'Heraldic three-pearl crown diadem + detached headband bar (r=0.022 micro-fillet)',
    topologicalClass: '2-component asymmetric 3-pearl spire crown + base bar',
  },
  deviance: {
    metaphor: 'Opposing antiparallel swap-hook arrows (⇄, V3 Tactile Stamp)',
    topologicalClass: '2-component antiparallel single-barb swap hooks',
  },
  faith: {
    metaphor:
      'Holy Grail chalice with architectural foot & inner bowl highlight (r=0.020 micro-fillet)',
    topologicalClass: '1-hole goblet silhouette with flared foot (genus 1)',
  },
  gusto: {
    metaphor:
      'Top-tapered / bottom-weighted high-voltage lightning bolt (Gusto #8, r=0.018 micro-fillet)',
    topologicalClass: 'Asymmetric diagonal Z-zig lightning bolt',
  },
  brawn: {
    metaphor: 'Stepped twin-plate iron barbell (r=0.022 micro-fillet)',
    topologicalClass: 'Bilateral stepped H-barbell with top/bottom bays',
  },
  charm: {
    metaphor: 'Tilted horseshoe U-magnet with pole-tip cutouts (r=0.022 micro-fillet)',
    topologicalClass: 'Diagonal U-arch with 2 interior pole cutouts (genus 2)',
  },
  creativity: {
    metaphor: 'Artist palette with thumb bay & three circular pigment wells (V3 Tactile Stamp)',
    topologicalClass: '3-hole asymmetric kidney palette (genus 3)',
  },
  curiosity: {
    metaphor: 'Almond eye with concentric iris ring & dead-centered pupil',
    topologicalClass: 'Concentric annular eye + center pupil dot (genus 1 + core)',
  },
  greed: {
    metaphor:
      'Split brilliant-cut diamond with girdle channel & pavilion glint (r=0.020 micro-fillet)',
    topologicalClass: '2-component crown trapezoid + 1-hole pavilion triangle',
  },
  'know-how': {
    metaphor: 'Open-jaw journeyman spanner wrench with box-end ring cutout (r=0.022 micro-fillet)',
    topologicalClass: '1-hole diagonal C-jaw + box-end wrench (genus 1)',
  },
  logic: {
    metaphor: 'Honeycomb-faced three-hexagon Therefore triad (∴, r=0.022 micro-fillet)',
    topologicalClass: '3-component disconnected equilateral hexagons',
  },
  luck: {
    metaphor: 'Tilted rounded-corner casino die with quincunx five-pip cutouts (V3 Tactile Stamp)',
    topologicalClass: '5-hole tilted rounded square die (genus 5)',
  },
  lust: {
    metaphor: 'Parted Cupid-bow lips with open mouth slit',
    topologicalClass: '1-hole bilateral Cupid-bow mouth silhouette (genus 1)',
  },
  philosophy: {
    metaphor: 'Bifurcating Y-fork choice path with twin arrowheads (r=0.022 micro-fillet)',
    topologicalClass: 'Bilateral 3-branch Y-fork tree with twin arrow barbs',
  },
  stealth: {
    metaphor: 'Sculpted classic domino eye-mask with slanted cat-eye almond cutouts',
    topologicalClass: '2-hole wide bilateral domino mask (genus 2)',
  },
  wit: {
    metaphor: 'Compact squat block quotation marks (“ ”, r=0.022 micro-fillet)',
    topologicalClass: '2-component parallel squat quote blocks',
  },
};

/**
 * Computes fuzzy pixel Intersection-over-Union (`[0, 1]`) between two `[0, 1]` grayscale ink masks.
 */
export const computeFuzzyMaskIou = (maskA: Float64Array, maskB: Float64Array): number => {
  const len = Math.min(maskA.length, maskB.length);
  let inter = 0;
  let union = 0;
  for (let i = 0; i < len; i++) {
    const a = maskA[i] ?? 0;
    const b = maskB[i] ?? 0;
    inter += a < b ? a : b;
    union += a > b ? a : b;
  }
  return union > 0 ? inter / union : 0;
};

export interface RasterizedGlyphRotations {
  readonly power: string;
  /** 6 masks corresponding to `[0, 60, 120, 180, 240, 300]` degrees under 90cm Snellen blur. */
  readonly blurredRotationMasks: readonly [
    Float64Array,
    Float64Array,
    Float64Array,
    Float64Array,
    Float64Array,
    Float64Array,
  ];
  readonly sharpUprightInkRatio: number;
  readonly blackOnFillWcagContrast: number;
}

const round4 = (x: number): number => Math.round(x * 10_000) / 10_000;

/**
 * Evaluates all `C(N, 2)` glyph pairs across all `6` hex orientations (`0°..300°`), cross-checking
 * Red-Green CVD collision pairs to verify pre-attentive rotational shape orthogonality on `Card_N`.
 */
export const evaluateIconSystemOrthogonality = (
  glyphs: readonly RasterizedGlyphRotations[],
  redGreenCvdCollisionPairs: ReadonlySet<string>,
  generatedAt = '2026-12-17',
): IconSystemAuditReport => {
  const pairResults: GlyphPairRotationalSimilarity[] = [];

  for (let i = 0; i < glyphs.length; i++) {
    for (let j = i + 1; j < glyphs.length; j++) {
      const ga = glyphs[i]!;
      const gb = glyphs[j]!;
      const maskA0 = ga.blurredRotationMasks[0];
      let bestIou = 0;
      let worstDeg = 0;

      for (let r = 0; r < HEX_ROTATION_DEGREES.length; r++) {
        const maskBr = gb.blurredRotationMasks[r]!;
        const iou = computeFuzzyMaskIou(maskA0, maskBr);
        if (iou > bestIou) {
          bestIou = iou;
          worstDeg = HEX_ROTATION_DEGREES[r]!;
        }
      }

      const key1 = `${ga.power}|${gb.power}`;
      const key2 = `${gb.power}|${ga.power}`;
      const isCvdPair = redGreenCvdCollisionPairs.has(key1) || redGreenCvdCollisionPairs.has(key2);

      pairResults.push({
        powerA: ga.power,
        powerB: gb.power,
        maxRotationalIou: round4(bestIou),
        worstRelativeRotationDeg: worstDeg,
        isRedGreenCvdCollisionPair: isCvdPair,
      });
    }
  }

  pairResults.sort((a, b) => b.maxRotationalIou - a.maxRotationalIou);

  const maxIou = pairResults[0]?.maxRotationalIou ?? 0;
  const cvdPairs = pairResults.filter((p) => p.isRedGreenCvdCollisionPair);
  const maxCvdIou = cvdPairs[0]?.maxRotationalIou ?? 0;
  const over60 = pairResults.filter((p) => p.maxRotationalIou > 0.6).length;
  const minContrast = glyphs.reduce(
    (m, g) => Math.min(m, g.blackOnFillWcagContrast),
    Number.POSITIVE_INFINITY,
  );

  const glyphMetas: GlyphOpticalMeta[] = glyphs.map((g) => {
    const notes = GLYPH_DESIGN_NOTES[g.power] ?? {
      metaphor: g.power,
      topologicalClass: 'custom polygon',
    };
    return {
      power: g.power,
      metaphor: notes.metaphor,
      topologicalClass: notes.topologicalClass,
      inkCoverageRatio: round4(g.sharpUprightInkRatio),
      blackOnFillWcagContrast: round4(g.blackOnFillWcagContrast),
    };
  });

  return v.parse(IconSystemAuditReportSchema, {
    generatedAt,
    visualBaseline: 'Card_N (T2b_trim_outer_bare_icons)',
    totalGlyphs: glyphs.length,
    totalPairsEvaluated: pairResults.length,
    totalRotatedComparisons: pairResults.length * HEX_ROTATION_DEGREES.length,
    maxPairwiseRotationalIou: maxIou,
    maxCvdCollisionPairRotationalIou: maxCvdIou,
    pairsAbovePoint60Threshold: over60,
    minWcagBlackContrastAcross16Colors: Number.isFinite(minContrast) ? round4(minContrast) : 0,
    passedPreAttentiveOrthogonality: over60 === 0 && maxCvdIou <= 0.56 && minContrast >= 7,
    glyphs: glyphMetas,
    topClosestPairs: pairResults.slice(0, 15),
    cvdCollisionPairChecks: cvdPairs,
  });
};
