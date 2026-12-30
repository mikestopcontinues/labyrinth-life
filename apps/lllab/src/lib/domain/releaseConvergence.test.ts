import { describe, expect, it } from 'vitest';
import {
  attributionKindLabel,
  computeWaterfallLayout,
  effortLabel,
  evidenceLabel,
  formatPillarValue,
  formatSignedBgg,
  humanizeConvergenceText,
  humanizePillar,
  routeActionLabel,
} from './releaseConvergence';

describe('releaseConvergence helpers', () => {
  it('formats signed BGG deltas, labels, cohort slugs, and pillar units cleanly', () => {
    expect(formatSignedBgg(0.08, 2)).toBe('+0.08');
    expect(formatSignedBgg(-0.114, 3)).toBe('−0.114');
    expect(formatSignedBgg(0, 2)).toBe('0.00');
    expect(evidenceLabel('empirical_model')).toBe('Empirical');
    expect(evidenceLabel('modeled_assumption')).toBe('Modeled');
    expect(attributionKindLabel('direct_box_bgg')).toBe('Box BGG');
    expect(attributionKindLabel('cohort_dispersion')).toBe('Cohort Spread');
    expect(attributionKindLabel('confidence_risk')).toBe('Confidence Risk');
    expect(attributionKindLabel('release_gate')).toBe('Release Gate');
    expect(effortLabel('low')).toBe('Low effort');
    expect(effortLabel('medium')).toBe('Medium effort');
    expect(effortLabel('high')).toBe('High effort');
    expect(humanizePillar('multi_rules')).toBe('Multi 2P–5P');
    expect(routeActionLabel('/roles/rater')).toBe('Role Rater');
    expect(humanizeConvergenceText('Buyer segment `C5_chaos_allergic_euro_purists` lags')).toBe(
      'Buyer segment Chaos-allergic Euro purists lags',
    );
    expect(
      formatPillarValue({
        pillar: 'visual_print_craft',
        title: 'Craft',
        available: true,
        currentValue: 62.4,
        targetValue: 100,
        deltaToTarget: 37.6,
        unitLabel: 'Readiness %',
        bggContribution: -0.09,
        auditEvidenceTier: 'empirical_model',
        bggEvidenceTier: 'modeled_assumption',
        route: '/style/icons',
        confidenceNote: 'ok',
      }),
    ).toBe('62%');
    expect(
      formatPillarValue({
        pillar: 'solo_mode',
        title: 'Solo',
        available: false,
        currentValue: null,
        targetValue: 7.75,
        deltaToTarget: null,
        unitLabel: 'Solo BGG',
        bggContribution: 0,
        auditEvidenceTier: 'modeled_assumption',
        bggEvidenceTier: 'modeled_assumption',
        route: '/rules/solo',
        confidenceNote: 'missing',
      }),
    ).toBe('—');
  });

  it('computes bounded waterfall bar layouts across positive and negative additive steps', () => {
    const empty = computeWaterfallLayout([], 7.75);
    expect(empty.rows).toEqual([]);

    const layout = computeWaterfallLayout(
      [
        {
          label: 'Base',
          pillar: 'multi_rules',
          deltaBgg: 7.64,
          evidenceTier: 'empirical_model',
          note: 'cqr',
        },
        {
          label: 'Solo',
          pillar: 'solo_mode',
          deltaBgg: 0.08,
          evidenceTier: 'modeled_assumption',
          note: 'uplift',
        },
        {
          label: 'Roles',
          pillar: 'role_deck',
          deltaBgg: 0,
          evidenceTier: 'modeled_assumption',
          note: 'held 0',
        },
        {
          label: 'Craft',
          pillar: 'visual_print_craft',
          deltaBgg: -0.1,
          evidenceTier: 'modeled_assumption',
          note: 'drag',
        },
      ],
      7.75,
    );
    expect(layout.rows).toHaveLength(4);
    expect(layout.rows[0]?.isBaseline).toBe(true);
    expect(layout.rows[1]?.runningTotal).toBeCloseTo(7.72, 4);
    expect(layout.rows[2]?.widthPct).toBe(0);
    expect(layout.rows[3]?.runningTotal).toBeCloseTo(7.62, 4);
    expect(layout.targetPct).toBeGreaterThan(0);
    expect(layout.targetPct).toBeLessThan(100);
  });
});
