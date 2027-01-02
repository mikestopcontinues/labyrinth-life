import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import type { ConvergencePoint } from '~/lib/domain/schemas';
import { buildConvergenceChartOption } from './progressCharts';

const AxisSchema = v.object({
  scale: v.boolean(),
  min: v.number(),
  max: v.number(),
});

function mkPt(iteration: number, hv: number, joint5: number): ConvergencePoint {
  return {
    iteration,
    cumulativeGames: iteration * 1000,
    measuredConfigs: 1200,
    paretoHypervolume: hv,
    topEb5: joint5 + 1.5,
    topJoint5: joint5,
    topJoint5Ci90: [joint5 - 0.5, joint5 + 0.5],
    frontierWidthMean: 1.0,
    timestamp: '2027-01-01T00:00:00Z',
  };
}

describe('buildConvergenceChartOption', () => {
  it('auto-scales both Y-axes tightly to the retained convergence window without starting at 0', () => {
    const windowPts = [
      mkPt(1205, 536.62, 87.54),
      mkPt(2400, 580.0, 88.6),
      mkPt(3611, 613.11, 89.65),
    ];
    const opt = buildConvergenceChartOption(windowPts, []);
    const yAxes = v.parse(v.array(AxisSchema), opt.yAxis);
    expect(yAxes).toHaveLength(2);
    const covAxis = yAxes[0]!;
    const combAxis = yAxes[1]!;

    expect(covAxis.scale).toBe(true);
    expect(covAxis.min).toBeGreaterThan(520);
    expect(covAxis.min).toBeLessThanOrEqual(536.62);
    expect(covAxis.max).toBeGreaterThanOrEqual(613.11);
    expect(covAxis.max).toBeLessThan(625);

    expect(combAxis.scale).toBe(true);
    expect(combAxis.min).toBeGreaterThan(87.0);
    expect(combAxis.min).toBeLessThanOrEqual(87.54);
    expect(combAxis.max).toBeGreaterThanOrEqual(89.65);
    expect(combAxis.max).toBeLessThan(90.1);

    const series = v.parse(v.array(v.object({ name: v.string() })), opt.series);
    expect(series[0]?.name).toBe('Frontier');
    const tooltip = v.parse(v.object({ formatter: v.function() }), opt.tooltip);
    const html = String(tooltip.formatter([{ dataIndex: 1 }]));
    expect(html).toContain('Frontier:');
    expect(html).not.toContain('Coverage');
  });
});
