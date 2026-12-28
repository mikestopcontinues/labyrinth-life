import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import {
  AblationExperimentSchema,
  AblationsIndexSchema,
  formatAblationBoard,
  formatSignedDelta,
  getAblationStatusMeta,
  sortAblationVariants,
  type AblationVariant,
  type AblationVariantStatus,
} from './ablations';

function makeVariant(
  overrides: Partial<AblationVariant> & { readonly id: string; readonly name: string },
): AblationVariant {
  return {
    board: 'open',
    status: 'tested',
    category: 'isolated',
    summary: 'Variant summary',
    gamesPerMatch: 24,
    hardGatePassed: true,
    pareto2to6: 85.0,
    pareto2to5: 86.0,
    deltaPareto2to6: 0.5,
    deltaPareto2to5: 0.4,
    minPareto: 80.0,
    pillars: { skill: 82, arc: 84, fairness: 88, pacing: 90 },
    deltaSkill: 1.2,
    metrics: {
      expMinusClbRank: 0.25,
      maxSeatSkewPct: 2.5,
      minPowerHandPlayRatio: 0.08,
      powerBtSpread: 0.5,
      avgLateLeadChanges: 0.3,
      secondHalfClosePct: 0.6,
      avgRunnerUpMargin: 2.1,
      endowmentLossPct: 9.5,
      avgTurns: 38.0,
    },
    byPlayerCount: [
      {
        players: 3,
        target: 24,
        pareto: 86.0,
        skill: 82,
        arc: 84,
        fairness: 88,
        pacing: 90,
        maxSeatSkewPct: 2.5,
        physicalSeatWrsPct: [33.5, 33.0, 33.5],
        avgTurns: 38.0,
        hardGatePassed: true,
      },
    ],
    ...overrides,
  };
}

describe('ablations domain logic', () => {
  it('maps every AblationVariantStatus to its expected display label and badge tone', () => {
    const cases: readonly (readonly [AblationVariantStatus, string, string])[] = [
      ['winner', 'Winner', 'accent'],
      ['baseline', 'Baseline', 'baseline'],
      ['hold-for-v12', 'Hold v12', 'caution'],
      ['needs-fix', 'Needs fix', 'caution'],
      ['pruned', 'Pruned', 'danger'],
      ['tainted-by-rat-race', 'Tainted', 'danger'],
      ['superseded', 'Superseded', 'neutral'],
      ['tested', 'Tested', 'neutral'],
      ['diagnostic', 'Diagnostic', 'neutral'],
    ];
    for (const [status, label, tone] of cases) {
      expect(getAblationStatusMeta(status)).toEqual({ label, tone });
    }
  });

  it('formats known board names and uppercases unknown board codes', () => {
    expect(formatAblationBoard('open')).toBe('Open');
    expect(formatAblationBoard('pm9')).toBe('PM9');
    expect(formatAblationBoard('pm18')).toBe('PM18');
    expect(formatAblationBoard('hex37')).toBe('HEX37');
  });

  it('sorts ablation variants immutably across all 7 sort keys with deterministic tie-breaking', () => {
    const a = makeVariant({
      id: 'a',
      name: 'Alpha',
      pareto2to6: 88,
      deltaPareto2to6: 1.5,
      pareto2to5: 87,
      deltaSkill: 0.5,
      minPareto: 81,
      metrics: {
        expMinusClbRank: 0.2,
        maxSeatSkewPct: 4.0,
        minPowerHandPlayRatio: 0.08,
        powerBtSpread: 0.5,
        avgLateLeadChanges: 0.3,
        secondHalfClosePct: 0.6,
        avgRunnerUpMargin: 2.0,
        endowmentLossPct: 9.0,
        avgTurns: 42,
      },
    });
    const b = makeVariant({
      id: 'b',
      name: 'Beta',
      pareto2to6: 88,
      deltaPareto2to6: 2.5,
      pareto2to5: 90,
      deltaSkill: 3.1,
      minPareto: 84,
      metrics: {
        expMinusClbRank: 0.2,
        maxSeatSkewPct: 1.5,
        minPowerHandPlayRatio: 0.08,
        powerBtSpread: 0.5,
        avgLateLeadChanges: 0.3,
        secondHalfClosePct: 0.6,
        avgRunnerUpMargin: 2.0,
        endowmentLossPct: 9.0,
        avgTurns: 34,
      },
    });
    const c = makeVariant({
      id: 'c',
      name: 'Gamma',
      pareto2to6: 84,
      deltaPareto2to6: -0.2,
      pareto2to5: 84,
      deltaSkill: -1.0,
      minPareto: 79,
      metrics: {
        expMinusClbRank: 0.2,
        maxSeatSkewPct: 2.0,
        minPowerHandPlayRatio: 0.08,
        powerBtSpread: 0.5,
        avgLateLeadChanges: 0.3,
        secondHalfClosePct: 0.6,
        avgRunnerUpMargin: 2.0,
        endowmentLossPct: 9.0,
        avgTurns: 36,
      },
    });

    const input = [c, b, a];
    expect(sortAblationVariants(input, 'pareto2to6').map((x) => x.id)).toEqual(['a', 'b', 'c']);
    expect(sortAblationVariants(input, 'deltaPareto2to6').map((x) => x.id)).toEqual([
      'b',
      'a',
      'c',
    ]);
    expect(sortAblationVariants(input, 'pareto2to5').map((x) => x.id)).toEqual(['b', 'a', 'c']);
    expect(sortAblationVariants(input, 'deltaSkill').map((x) => x.id)).toEqual(['b', 'a', 'c']);
    expect(sortAblationVariants(input, 'minPareto').map((x) => x.id)).toEqual(['b', 'a', 'c']);
    expect(sortAblationVariants(input, 'seatSkew').map((x) => x.id)).toEqual(['b', 'c', 'a']);
    expect(sortAblationVariants(input, 'turns').map((x) => x.id)).toEqual(['b', 'c', 'a']);
    // Original input array is untouched
    expect(input.map((x) => x.id)).toEqual(['c', 'b', 'a']);
  });

  it('formats signed deltas with typographic minus and zero clamping', () => {
    expect(formatSignedDelta(1.234)).toBe('+1.23');
    expect(formatSignedDelta(-0.456)).toBe('−0.46');
    expect(formatSignedDelta(0.0001)).toBe('0.00');
    expect(formatSignedDelta(-0.0001, 1)).toBe('0.0');
    expect(formatSignedDelta(0.01, 0)).toBe('0');
    expect(formatSignedDelta(3.4, 1)).toBe('+3.4');
  });

  it('validates AblationsIndex and both AblationExperiment variants via Valibot schemas', () => {
    const index = v.parse(AblationsIndexSchema, {
      schemaVersion: 1,
      updatedAt: '2026-12-27T00:00:00Z',
      experiments: [
        {
          id: 'exp-1',
          kind: 'paired-crn-ablation',
          title: 'Wave B CRN',
          file: 'exp-1.json',
          generatedAt: '2026-12-27T00:00:00Z',
          status: 'complete',
        },
      ],
    });
    expect(index.experiments[0]?.subtitle).toBe('');
    expect(index.experiments[0]?.totalGames).toBe(0);

    const paired = v.parse(AblationExperimentSchema, {
      schemaVersion: 1,
      id: 'exp-1',
      kind: 'paired-crn-ablation',
      title: 'Wave B CRN',
      generatedAt: '2026-12-27T00:00:00Z',
      model: 'v12',
      commit: 'abc1234',
      branch: 'master',
      totalGames: 1200,
      gamesPerMatch: 24,
      playerCounts: [2, 3, 4, 5],
      baselineId: 'base',
      baselineLabel: 'Baseline',
      variants: [makeVariant({ id: 'base', name: 'Baseline', status: 'baseline' })],
    });
    expect(paired.kind).toBe('paired-crn-ablation');

    const cqr = v.parse(AblationExperimentSchema, {
      schemaVersion: 1,
      id: 'cqr-1',
      kind: 'cqr-counterfactual',
      title: 'CQR Counterfactual',
      generatedAt: '2026-12-27T00:00:00Z',
      championId: 'champ',
      championEb5: 90.2,
      scenarios: [
        {
          id: 's1',
          name: 'Open 3',
          note: 'Baseline',
          cqrBgg: 7.75,
          deltaBgg: 0.08,
          cqrRidgeBgg: 7.71,
          probBgg750Pct: 84,
          probBgg785Pct: 38,
          cqr80: [7.4, 8.1],
          cqr90: [7.2, 8.3],
          bggNorm100: 95,
        },
      ],
    });
    expect(cqr.kind).toBe('cqr-counterfactual');
  });
});
