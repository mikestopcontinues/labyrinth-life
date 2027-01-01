import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import type { ReleaseConvergenceReport } from '~/lib/domain/releaseConvergence';
import ConvergenceActionsPlates from './ConvergenceActionsPlates.svelte';
import ReleaseConvergenceHeroPlate from './ReleaseConvergenceHeroPlate.svelte';

const cleanups: (() => void)[] = [];

function mountHost(): HTMLDivElement {
  const host = document.createElement('div');
  document.body.append(host);
  return host;
}

afterEach(() => {
  while (cleanups.length > 0) {
    cleanups.pop()?.();
  }
});

const REPORT: ReleaseConvergenceReport = {
  expectedBoxBgg: 7.61,
  uncertaintyCi80: [7.02, 7.98],
  uncertaintyCi90: [6.8, 8.11],
  mpPlusSoloBgg: 7.72,
  releaseTargetBgg: 7.75,
  gapToTargetBgg: 0.14,
  empiricalContributionCount: 1,
  modeledContributionCount: 3,
  contributions: [
    {
      label: 'Multiplayer 2P-5P baseline (Open table · Choice)',
      pillar: 'multi_rules',
      deltaBgg: 7.64,
      evidenceTier: 'empirical_model',
      note: 'BGG CQR v3',
    },
    {
      label: 'Solo 1P uplift (shadow-hunt)',
      pillar: 'solo_mode',
      deltaBgg: 0.08,
      evidenceTier: 'modeled_assumption',
      note: '22% solo voter share',
    },
    {
      label: '120-card role deck delta vs baseline',
      pillar: 'role_deck',
      deltaBgg: 0,
      evidenceTier: 'modeled_assumption',
      note: 'deckObjective100 absent',
    },
    {
      label: 'Visual, icon & legibility craft drag',
      pillar: 'visual_print_craft',
      deltaBgg: -0.11,
      evidenceTier: 'modeled_assumption',
      note: 'CVD + Snellen + IoU defects',
    },
  ],
  pillars: [
    {
      pillar: 'multi_rules',
      title: 'Multiplayer Rules (2P–5P)',
      available: true,
      currentValue: 7.64,
      targetValue: 7.75,
      deltaToTarget: 0.11,
      unitLabel: 'BGG',
      bggContribution: 7.64,
      auditEvidenceTier: 'empirical_model',
      bggEvidenceTier: 'empirical_model',
      route: '/rules',
      confidenceNote: '66 measured games',
    },
    {
      pillar: 'solo_mode',
      title: 'Solo Mode (1P)',
      available: true,
      currentValue: 7.69,
      targetValue: 7.75,
      deltaToTarget: 0.06,
      unitLabel: 'Solo BGG',
      bggContribution: 0.08,
      auditEvidenceTier: 'empirical_model',
      bggEvidenceTier: 'modeled_assumption',
      route: '/rules/solo',
      confidenceNote: 'Confirmed on 192 fresh deals',
    },
    {
      pillar: 'role_deck',
      title: '120-Card Role Deck',
      available: true,
      currentValue: 67.4,
      targetValue: 78,
      deltaToTarget: 10.6,
      unitLabel: 'Set-Fit /100',
      bggContribution: 0,
      auditEvidenceTier: 'empirical_model',
      bggEvidenceTier: 'modeled_assumption',
      route: '/roles/cards',
      confidenceNote: '42.78% concordance',
    },
    {
      pillar: 'visual_print_craft',
      title: 'Visual, Icon & Print Craft',
      available: true,
      currentValue: 45,
      targetValue: 100,
      deltaToTarget: 55,
      unitLabel: 'Readiness %',
      bggContribution: -0.11,
      auditEvidenceTier: 'empirical_model',
      bggEvidenceTier: 'modeled_assumption',
      route: '/style/icons',
      confidenceNote: 'WCAG min 11.2:1',
    },
  ],
  gaps: [
    {
      id: 'craft_cvd',
      kind: 'direct_box_bgg',
      pillar: 'visual_print_craft',
      title: '15 indistinguishable red-green CVD pairs',
      bggImpact: 0.024,
      metricEvidence: 'deuteranopia=15, protanopia=10',
      evidenceTier: 'modeled_assumption',
      route: '/style/icons',
    },
    {
      id: 'mp_weakest_buyer_segment',
      kind: 'cohort_dispersion',
      pillar: 'multi_rules',
      title: 'Buyer segment `C5_chaos_allergic_euro_purists` lags box mean',
      bggImpact: null,
      metricEvidence: 'C5_chaos_allergic_euro_purists = 5.17 vs 7.64',
      evidenceTier: 'empirical_model',
      route: '/rules',
    },
    {
      id: 'role_concordance_low',
      kind: 'confidence_risk',
      pillar: 'role_deck',
      title: 'AI role jury disagrees with human ratings',
      bggImpact: null,
      metricEvidence: '42.78% concordance',
      evidenceTier: 'empirical_model',
      route: '/roles/rater',
    },
    {
      id: 'craft_unclosed_release_gates',
      kind: 'release_gate',
      pillar: 'visual_print_craft',
      title: '3 physical release proofs remain open',
      bggImpact: null,
      metricEvidence: 'print_proof=false, rulebook=false, box_art=false',
      evidenceTier: 'empirical_model',
      route: '/style/icons',
    },
  ],
  opportunities: [
    {
      id: 'close_cvd',
      kind: 'direct_box_bgg',
      pillar: 'visual_print_craft',
      title: 'Fix CVD pairs & Snellen blurb sizing',
      bggUpside: 0.11,
      upsideMetricLabel: 'recover +0.110 BGG',
      effort: 'low',
      evidenceTier: 'modeled_assumption',
      rationale: 'Zero rule changes required.',
      route: '/style/icons',
    },
    {
      id: 'recalibrate_role_jury',
      kind: 'confidence_risk',
      pillar: 'role_deck',
      title: 'Recalibrate 5-model role jury',
      bggUpside: null,
      upsideMetricLabel: 'concordance 42.8% -> 70%+',
      effort: 'medium',
      evidenceTier: 'empirical_model',
      rationale: 'Moves trust above 50%.',
      route: '/roles/rater',
    },
  ],
  assumptionsSummary: ['Solo shared-box uplift uses modeled 22% voter share.'],
};

describe('Overview release convergence plates', () => {
  it('renders forecast, intervals, waterfall, provenance split, and 4 pillar scorecards with zero disclosures', () => {
    const host = mountHost();
    const app = mount(ReleaseConvergenceHeroPlate, {
      target: host,
      props: {
        report: REPORT,
        selectedConfigKey: 'open|choice|default',
        selectedConfigSummary: 'Open table · Choice',
        requestedConfigKey: 'open|choice|missing',
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    expect(host.querySelectorAll('details')).toHaveLength(0);
    expect(host.textContent).toContain('7.61');
    expect(host.textContent).toContain('80% interval: [7.02, 7.98]');
    expect(host.textContent).toContain('1 empirical');
    expect(host.textContent).toContain('3 modeled');
    expect(host.textContent).toContain('BGG delta: Modeled');
    expect(host.textContent).toContain('67.4');
    expect(host.textContent).toContain('45%');
    expect(host.textContent).toContain('Open table · Choice');
    expect(host.textContent).toContain('Saved ruleset not in active snapshot');
  });

  it('renders direct BGG drags/upsides honestly without faking BGG numbers on non-BGG risks', () => {
    const host = mountHost();
    const app = mount(ConvergenceActionsPlates, {
      target: host,
      props: {
        gaps: REPORT.gaps,
        opportunities: REPORT.opportunities,
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    expect(host.querySelectorAll('details')).toHaveLength(0);
    expect(host.textContent).toContain("Where We're Losing the Most");
    expect(host.textContent).toContain('−0.024 BGG');
    expect(host.textContent).toContain('Chaos-allergic Euro purists');
    expect(host.textContent).not.toContain('C5_chaos_allergic_euro_purists');
    expect(host.textContent).toContain('Checklist');
    expect(host.textContent).toContain('Best Opportunities to Improve');
    expect(host.textContent).toContain('+0.110 BGG');
    expect(host.textContent).toContain('concordance 42.8% → 70%+');
    expect(host.querySelector('a[href="/roles/rater"]')).toBeTruthy();
    expect(host.querySelector('a[href="/style/icons"]')).toBeTruthy();
  });
});
