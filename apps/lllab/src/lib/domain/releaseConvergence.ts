import * as v from 'valibot';
import { ownLookup } from './narrow';

const EvidenceTierSchema = v.picklist(['empirical_model', 'modeled_assumption']);
type EvidenceTier = v.InferOutput<typeof EvidenceTierSchema>;

const AttributionKindSchema = v.picklist([
  'direct_box_bgg',
  'confidence_risk',
  'cohort_dispersion',
  'release_gate',
]);
export type AttributionKind = v.InferOutput<typeof AttributionKindSchema>;

const ReleasePillarIdSchema = v.picklist([
  'multi_rules',
  'solo_mode',
  'role_deck',
  'visual_print_craft',
]);
type ReleasePillarId = v.InferOutput<typeof ReleasePillarIdSchema>;

const EffortLevelSchema = v.picklist(['low', 'medium', 'high']);
export type EffortLevel = v.InferOutput<typeof EffortLevelSchema>;

const ConvergenceContributionSchema = v.object({
  label: v.string(),
  pillar: ReleasePillarIdSchema,
  deltaBgg: v.number(),
  evidenceTier: EvidenceTierSchema,
  note: v.string(),
});
type ConvergenceContribution = v.InferOutput<typeof ConvergenceContributionSchema>;

const PillarScorecardSchema = v.object({
  pillar: ReleasePillarIdSchema,
  title: v.string(),
  available: v.boolean(),
  currentValue: v.nullable(v.number()),
  targetValue: v.number(),
  deltaToTarget: v.nullable(v.number()),
  unitLabel: v.string(),
  bggContribution: v.number(),
  auditEvidenceTier: EvidenceTierSchema,
  bggEvidenceTier: EvidenceTierSchema,
  route: v.string(),
  confidenceNote: v.string(),
});
export type PillarScorecard = v.InferOutput<typeof PillarScorecardSchema>;

const GapAttributionItemSchema = v.object({
  id: v.string(),
  kind: AttributionKindSchema,
  pillar: ReleasePillarIdSchema,
  title: v.string(),
  bggImpact: v.optional(v.nullable(v.number())),
  metricEvidence: v.string(),
  evidenceTier: EvidenceTierSchema,
  route: v.string(),
});
export type GapAttributionItem = v.InferOutput<typeof GapAttributionItemSchema>;

const OpportunityLeverSchema = v.object({
  id: v.string(),
  kind: AttributionKindSchema,
  pillar: ReleasePillarIdSchema,
  title: v.string(),
  bggUpside: v.optional(v.nullable(v.number())),
  upsideMetricLabel: v.string(),
  effort: EffortLevelSchema,
  evidenceTier: EvidenceTierSchema,
  rationale: v.string(),
  route: v.string(),
});
export type OpportunityLever = v.InferOutput<typeof OpportunityLeverSchema>;

export const ReleaseConvergenceReportSchema = v.object({
  expectedBoxBgg: v.number(),
  uncertaintyCi80: v.tuple([v.number(), v.number()]),
  uncertaintyCi90: v.tuple([v.number(), v.number()]),
  mpPlusSoloBgg: v.number(),
  releaseTargetBgg: v.number(),
  gapToTargetBgg: v.number(),
  empiricalContributionCount: v.number(),
  modeledContributionCount: v.number(),
  contributions: v.array(ConvergenceContributionSchema),
  pillars: v.array(PillarScorecardSchema),
  gaps: v.array(GapAttributionItemSchema),
  opportunities: v.array(OpportunityLeverSchema),
  assumptionsSummary: v.array(v.string()),
});
export type ReleaseConvergenceReport = v.InferOutput<typeof ReleaseConvergenceReportSchema>;

const PILLAR_SHORT: Readonly<Record<ReleasePillarId, string>> = {
  multi_rules: 'Multi 2P–5P',
  solo_mode: 'Solo 1P',
  role_deck: 'Role Deck',
  visual_print_craft: 'Visual & Print',
};

const COHORT_HUMAN: Readonly<Record<string, string>> = {
  C1_combinatorial_power_tacticians: 'Combinatorial tacticians',
  C2_spatial_mischief_racers: 'Spatial mischief racers',
  C3_theme_seeking_card_comboists: 'Theme-seeking comboists',
  C4_design_spatial_strategists: 'Spatial strategists',
  C5_chaos_allergic_euro_purists: 'Chaos-allergic Euro purists',
  C6_cozy_gateway_tile_layers: 'Cozy gateway players',
};

export function humanizePillar(pillar: ReleasePillarId): string {
  return ownLookup(PILLAR_SHORT, pillar) ?? pillar;
}

export function evidenceLabel(tier: EvidenceTier): string {
  return tier === 'empirical_model' ? 'Empirical' : 'Modeled';
}

const ATTRIBUTION_LABELS: Readonly<Record<AttributionKind, string>> = {
  direct_box_bgg: 'Box BGG',
  cohort_dispersion: 'Cohort Spread',
  confidence_risk: 'Confidence Risk',
  release_gate: 'Release Gate',
};

const EFFORT_LABELS: Readonly<Record<EffortLevel, string>> = {
  low: 'Low effort',
  medium: 'Medium effort',
  high: 'High effort',
};

export function attributionKindLabel(kind: AttributionKind): string {
  return ATTRIBUTION_LABELS[kind];
}

export function effortLabel(effort: EffortLevel): string {
  return EFFORT_LABELS[effort];
}

export function routeActionLabel(route: string): string {
  switch (route) {
    case '/rules':
      return 'Multi Rules';
    case '/rules/solo':
      return 'Solo Rules';
    case '/roles/cards':
      return 'Role Cards';
    case '/roles/health':
      return 'Deck Health';
    case '/roles/rater':
      return 'Role Rater';
    case '/style/icons':
      return 'Icon Config';
    default:
      return 'Open';
  }
}

export function formatSignedBgg(val: number, decimals = 2): string {
  const fixed = Math.abs(val).toFixed(decimals);
  if (Math.abs(val) < 10 ** -decimals / 2) return fixed;
  return val > 0 ? `+${fixed}` : `−${fixed}`;
}

export function humanizeConvergenceText(raw: string): string {
  let out = raw.replace(/`([^`]+)`/g, (_match, inner: string) => {
    const cohort = ownLookup(COHORT_HUMAN, inner);
    if (cohort) return cohort;
    return inner
      .replace(/^shadow-hunt-/, 'Shadow Hunt · ')
      .replace(/^usurpers-wake-/, 'Auditor · ');
  });
  for (const [slug, label] of Object.entries(COHORT_HUMAN)) {
    if (out.includes(slug)) {
      out = out.replaceAll(slug, label);
    }
  }
  out = out
    .replace(/\bshadow-hunt-[0-9a-f]{8,}\b/g, 'Shadow Hunt')
    .replace(/\busurpers-wake-[0-9a-f]{8,}\b/g, "Usurper's Wake")
    .replace(/\bpatron-tour-[0-9a-f]{8,}\b/g, 'The Grand Tour')
    .replace(/\bthe-other-you-[0-9a-f]{8,}\b/g, 'The Other You')
    .replaceAll('->', '→');
  return out;
}

export function formatPillarValue(pillar: PillarScorecard): string {
  if (!pillar.available || pillar.currentValue === null) return '—';
  if (pillar.unitLabel === 'Readiness %') return `${Math.round(pillar.currentValue)}%`;
  if (pillar.unitLabel === 'Set-Fit /100') return pillar.currentValue.toFixed(1);
  return pillar.currentValue.toFixed(2);
}

export interface WaterfallRowLayout {
  readonly label: string;
  readonly pillar: ReleasePillarId;
  readonly deltaBgg: number;
  readonly evidenceTier: EvidenceTier;
  readonly note: string;
  readonly isBaseline: boolean;
  readonly leftPct: number;
  readonly widthPct: number;
  readonly runningTotal: number;
}

/**
 * Computes bar positions for the horizontal waterfall ledger. Baseline anchors at the left edge
 * over a tight zoomed domain (`[domainMin, domainMax]`), and each additive delta extends left/right
 * proportionally from the previous running total so small 0.05–0.15 BGG moves stay clearly legible.
 */
export function computeWaterfallLayout(
  contributions: readonly ConvergenceContribution[],
  targetBgg: number,
): {
  readonly domainMin: number;
  readonly domainMax: number;
  readonly targetPct: number;
  readonly rows: readonly WaterfallRowLayout[];
} {
  if (contributions.length === 0) {
    return { domainMin: 6.5, domainMax: 8.0, targetPct: 83, rows: [] };
  }
  const totals: number[] = [];
  let running = 0;
  for (const c of contributions) {
    running += c.deltaBgg;
    totals.push(running);
  }
  const minVal = Math.min(...totals, targetBgg) - 0.12;
  const maxVal = Math.max(...totals, targetBgg) + 0.12;
  const domainMin = Math.floor(minVal * 10) / 10;
  const domainMax = Math.max(domainMin + 0.4, Math.ceil(maxVal * 10) / 10);
  const span = domainMax - domainMin;
  const toPct = (x: number) => Math.max(0, Math.min(100, ((x - domainMin) / span) * 100));

  let prev = domainMin;
  const rows: WaterfallRowLayout[] = contributions.map((c, idx) => {
    const next = totals[idx]!;
    const isBaseline = idx === 0;
    const lo = isBaseline ? domainMin : Math.min(prev, next);
    const hi = isBaseline ? next : Math.max(prev, next);
    const leftPct = toPct(lo);
    const rawWidth = toPct(hi) - leftPct;
    const widthPct = Math.abs(c.deltaBgg) < 1e-6 ? 0 : Math.max(rawWidth, 0.8);
    prev = next;
    return {
      label: c.label,
      pillar: c.pillar,
      deltaBgg: c.deltaBgg,
      evidenceTier: c.evidenceTier,
      note: c.note,
      isBaseline,
      leftPct,
      widthPct,
      runningTotal: next,
    };
  });

  return { domainMin, domainMax, targetPct: toPct(targetBgg), rows };
}
