import type { EChartsCoreOption } from 'echarts/core';
import { formatCompactConfigCount, type ConvergenceRegimeShift } from '~/lib/domain/convergence';
import { escapeHtml } from '~/lib/domain/html';
import type { ConvergencePoint } from '~/lib/domain/schemas';
import {
  resolveSweepChaptersMode,
  resolveSweepCharmMode,
  resolveSweepFreshHex,
  resolveSweepGoalSwap,
  resolveSweepGreedReinvention,
  resolveSweepPhilosophyMode,
  resolveSweepSideHustleMode,
  resolveSweepStealthMode,
  type NonTargetSweepAxisKey,
  type SweepAxes,
} from '~/lib/domain/sweep';

export function readAxisValues(axes: SweepAxes, axis: NonTargetSweepAxisKey): readonly string[] {
  switch (axis) {
    case 'fresh_hex':
      return resolveSweepFreshHex(axes);
    case 'goal_swap':
      return resolveSweepGoalSwap(axes);
    case 'philosophy_mode':
      return resolveSweepPhilosophyMode(axes);
    case 'stealth_mode':
      return resolveSweepStealthMode(axes);
    case 'charm_mode':
      return resolveSweepCharmMode(axes);
    case 'chapters_mode':
      return resolveSweepChaptersMode(axes);
    case 'side_hustle_mode':
      return resolveSweepSideHustleMode(axes);
    case 'greed_reinvention':
      return resolveSweepGreedReinvention(axes);
    case 'board':
    case 'command':
    case 'hazard_move':
    case 'luck':
    case 'sanctuary_mode':
    case 'sanctuary_slot':
      return axes[axis];
  }
  return axis satisfies never;
}

function computeTightAxisBounds(
  values: readonly number[],
  decimals: number,
  minPad: number,
): { readonly min: number; readonly max: number } {
  let lo = Infinity;
  let hi = -Infinity;
  for (const val of values) {
    if (!Number.isFinite(val)) continue;
    if (val < lo) lo = val;
    if (val > hi) hi = val;
  }
  if (!Number.isFinite(lo) || !Number.isFinite(hi)) {
    return { min: 0, max: 1 };
  }
  const span = hi - lo;
  const pad = Math.max(minPad, span * 0.08);
  const scale = Math.pow(10, decimals);
  return {
    min: Math.floor((lo - pad) * scale) / scale,
    max: Math.ceil((hi + pad) * scale) / scale,
  };
}

export function buildConvergenceChartOption(
  history: readonly ConvergencePoint[],
  shifts: readonly ConvergenceRegimeShift[],
): EChartsCoreOption {
  const shiftByIndex = new Map(shifts.map((s) => [s.index, s]));
  const xLabels = history.map((pt) => `#${pt.iteration}`);
  const covBounds = computeTightAxisBounds(
    history.map((pt) => pt.paretoHypervolume),
    1,
    1,
  );
  const combBounds = computeTightAxisBounds(
    history.map((pt) => pt.topJoint5),
    2,
    0.1,
  );
  const markLineData = shifts.map((s) => {
    const isRightEdge = s.index >= history.length - 12;
    const isNoted = s.eventNote !== null;
    return {
      xAxis: s.index,
      lineStyle: {
        color: isNoted ? '#8a4f1f' : '#98a2a8',
        type: 'dashed' as const,
        width: isNoted ? 1.3 : 1,
        opacity: isNoted ? 0.85 : 0.55,
      },
      label: {
        show: isNoted,
        formatter: s.shortLabel,
        position: 'end' as const,
        rotate: 0,
        align: isRightEdge ? ('right' as const) : ('center' as const),
        distance: 6,
        color: '#7a4c00',
        backgroundColor: '#f6efe2',
        borderColor: '#d9c5a3',
        borderWidth: 1,
        borderRadius: 2,
        padding: [2, 5],
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
        fontSize: 10,
      },
    };
  });

  return {
    animation: false,
    grid: { left: 54, right: 54, top: 38, bottom: 38 },
    tooltip: {
      trigger: 'axis',
      backgroundColor: '#ffffff',
      borderColor: '#1a1e1d',
      borderWidth: 1,
      confine: true,
      textStyle: { color: '#1a1e1d', fontFamily: 'ui-monospace, monospace', fontSize: 11 },
      formatter: (raw: unknown) => {
        const arr = Array.isArray(raw) ? raw : [];
        const first = arr[0];
        const idx =
          typeof first === 'object' &&
          first !== null &&
          'dataIndex' in first &&
          typeof first.dataIndex === 'number'
            ? first.dataIndex
            : -1;
        const pt = idx >= 0 ? history[idx] : null;
        if (!pt) return '';
        const shift = shiftByIndex.get(idx);
        const gridLine =
          shift &&
          shift.prevMeasuredConfigs !== null &&
          shift.prevMeasuredConfigs !== pt.measuredConfigs
            ? `<br/>Active Grid: <strong>${formatCompactConfigCount(shift.prevMeasuredConfigs)} → ${formatCompactConfigCount(pt.measuredConfigs)}</strong> configs`
            : `<br/>Active Grid: ${pt.measuredConfigs.toLocaleString('en-US')} configs`;
        const noteLine = shift?.eventNote
          ? `<div style="margin-top:6px;padding:4px 6px;background:#f6efe2;border-left:2px solid #8a4f1f;color:#1a1e1d;font-family:system-ui,sans-serif;font-size:11px;max-width:300px;white-space:normal;line-height:1.35;">${escapeHtml(shift.eventNote)}</div>`
          : '';
        return `<strong>Round #${pt.iteration}</strong><br/>Frontier: <strong>${pt.paretoHypervolume.toFixed(2)}</strong> <span style="color:#5a605e">(2D AI × Appeal; may dip as estimates regress, gate pass crosses 50%, or options disable)</span><br/>Combined: <strong>${pt.topJoint5.toFixed(2)}</strong> [${pt.topJoint5Ci90[0].toFixed(2)}, ${pt.topJoint5Ci90[1].toFixed(2)}]<br/>Top AI: ${pt.topEb5.toFixed(2)}${gridLine}${noteLine}`;
      },
    },
    xAxis: {
      type: 'category',
      name: 'Round',
      nameLocation: 'middle',
      nameGap: 24,
      nameTextStyle: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#5a605e' },
      data: xLabels,
      axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#5a605e' },
    },
    yAxis: [
      {
        type: 'value',
        scale: true,
        min: covBounds.min,
        max: covBounds.max,
        splitLine: { lineStyle: { color: '#ecefed' } },
        axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#1b5e7a' },
      },
      {
        type: 'value',
        scale: true,
        min: combBounds.min,
        max: combBounds.max,
        splitLine: { show: false },
        axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#8a4f1f' },
      },
    ],
    series: [
      {
        name: 'Frontier',
        type: 'line',
        yAxisIndex: 0,
        data: history.map((pt) => Number(pt.paretoHypervolume.toFixed(2))),
        symbolSize: 4,
        showSymbol: false,
        lineStyle: { color: '#1b5e7a', width: 2 },
        itemStyle: { color: '#1b5e7a' },
        markLine:
          markLineData.length > 0
            ? {
                silent: true,
                animation: false,
                symbol: ['none', 'none'],
                data: markLineData,
              }
            : undefined,
      },
      {
        name: 'Combined',
        type: 'line',
        yAxisIndex: 1,
        data: history.map((pt) => Number(pt.topJoint5.toFixed(2))),
        symbolSize: 4,
        showSymbol: false,
        lineStyle: { color: '#8a4f1f', width: 2 },
        itemStyle: { color: '#8a4f1f' },
      },
    ],
  };
}
