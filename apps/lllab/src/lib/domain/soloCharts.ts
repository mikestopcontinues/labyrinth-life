import type { EChartsCoreOption } from 'echarts/core';
import { escapeHtml } from '~/lib/domain/html';
import { computeNumericFrontierViewport } from '~/lib/domain/landscapeMetrics';
import {
  formatSoloVariantLabel,
  humanSoloTier,
  isSoloOracleTier,
  type SoloConfigEntry,
  type SoloParetoFrontierResult,
  type SoloTierEval,
  type SoloWavePoint,
} from '~/lib/domain/solo';

export function formatSoloPct(val: number): string {
  return `${(val * 100).toFixed(0)}%`;
}

export function formatSoloPct1(val: number): string {
  return `${(val * 100).toFixed(1)}%`;
}

export function formatSoloSigned1(val: number): string {
  return `${val >= 0 ? '+' : '−'}${Math.abs(val).toFixed(1)}`;
}

export function formatSoloSigned2(val: number): string {
  return `${val >= 0 ? '+' : '−'}${Math.abs(val).toFixed(2)}`;
}

export function formatSoloSignedPct1(val: number): string {
  return `${val >= 0 ? '+' : '−'}${Math.abs(val * 100).toFixed(1)}%`;
}

export function buildSoloParetoChartOption(
  pareto: SoloParetoFrontierResult,
  selectedConfigId: string,
): EChartsCoreOption {
  const pts = pareto.points;
  const nonControlPts = pts.filter((p) => !p.isControl);
  const selectedPt = pts.find((p) => p.configId === selectedConfigId);
  const isBgg = pareto.yMode === 'bgg';
  const viewport = computeNumericFrontierViewport({
    anchors: pareto.frontierLine,
    fallbackPoints: nonControlPts.length > 0 ? nonControlPts : pts,
    focusPoints: selectedPt ? [selectedPt] : [],
    emptyDefault: isBgg
      ? { xLo: 60, xHi: 90, xStep: 5, yLo: 7.0, yHi: 8.0, yStep: 0.2 }
      : { xLo: 60, xHi: 90, xStep: 5, yLo: 0, yHi: 100, yStep: 20 },
    minSpanX: 2.5,
    minSpanY: isBgg ? 0.06 : 10,
    padLowRatioX: 0.3,
    padHighRatioX: 0.14,
    padLowRatioY: 0.32,
    padHighRatioY: 0.16,
    minPadLowX: 1.4,
    minPadHighX: 0.5,
    minPadLowY: isBgg ? 0.03 : 6,
    minPadHighY: isBgg ? 0.015 : 4,
    maxReachX: 6.0,
    maxReachY: isBgg ? 0.22 : 24,
    xSteps: [0.5, 1, 2, 5, 10],
    ySteps: isBgg ? [0.02, 0.05, 0.1, 0.2, 0.5] : [5, 10, 20, 25],
    ...(isBgg ? {} : { yClamp: [0, 100] as const }),
  });

  const toDatum = (p: (typeof pts)[number]) => ({
    value: [p.x, p.y],
    configId: p.configId,
    shortLabel: p.shortLabel,
    isPareto: p.isPareto,
    isControl: p.isControl,
    symbolSize: p.configId === selectedConfigId ? 14 : p.isPareto ? 11 : 9,
    itemStyle:
      p.configId === selectedConfigId ? { borderColor: '#1a1e1d', borderWidth: 2.2 } : undefined,
  });

  const paretoData = pts.filter((p) => p.isPareto && !p.isControl).map(toDatum);
  const dominatedData = pts.filter((p) => !p.isPareto && !p.isControl).map(toDatum);
  const controlData = pts.filter((p) => p.isControl).map(toDatum);
  const frontierCoords = pareto.frontierLine.map((p) => [p.x, p.y]);

  return {
    animation: false,
    backgroundColor: 'transparent',
    grid: { left: 50, right: 18, top: 14, bottom: 38 },
    tooltip: {
      trigger: 'item',
      backgroundColor: '#ffffff',
      borderColor: '#1a1e1d',
      borderWidth: 1,
      textStyle: {
        color: '#1a1e1d',
        fontSize: 11.5,
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
      },
      formatter: (raw: unknown) => {
        const item = typeof raw === 'object' && raw !== null && 'data' in raw ? raw.data : null;
        if (
          typeof item !== 'object' ||
          item === null ||
          !('shortLabel' in item) ||
          !('value' in item) ||
          !Array.isArray(item.value)
        ) {
          return '';
        }
        const xVal = Number(item.value[0]);
        const yVal = Number(item.value[1]);
        const tag =
          'isControl' in item && item.isControl
            ? 'Control'
            : 'isPareto' in item && item.isPareto
              ? 'Pareto Frontier'
              : 'Dominated';
        const yFmt = isBgg ? yVal.toFixed(3) : `${yVal.toFixed(1)}%`;
        return `<strong>${escapeHtml(String(item.shortLabel))}</strong><br/>${tag}<br/>SoloScore: ${xVal.toFixed(2)}<br/>${escapeHtml(pareto.yLabel)}: ${yFmt}`;
      },
    },
    xAxis: {
      type: 'value',
      name: 'SoloScore',
      nameLocation: 'middle',
      nameGap: 24,
      nameTextStyle: { color: '#5a605e', fontSize: 10.5 },
      min: viewport.xLo,
      max: viewport.xHi,
      interval: viewport.xStep,
      axisLine: { lineStyle: { color: '#bec3c1' } },
      splitLine: { lineStyle: { color: '#ecefed' } },
      axisLabel: {
        color: '#5a605e',
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
        fontSize: 10.5,
      },
    },
    yAxis: {
      type: 'value',
      min: viewport.yLo,
      max: viewport.yHi,
      interval: viewport.yStep,
      axisLine: { show: false },
      splitLine: { lineStyle: { color: '#ecefed' } },
      axisLabel: {
        color: '#5a605e',
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
        fontSize: 10.5,
        formatter: (val: number) => (isBgg ? val.toFixed(2) : `${val}%`),
      },
    },
    series: [
      ...(frontierCoords.length >= 2
        ? [
            {
              name: 'Frontier',
              type: 'line',
              clip: true,
              data: frontierCoords,
              symbol: 'none',
              silent: true,
              lineStyle: { color: '#1b5e7a', width: 1.6, type: 'dashed' },
            },
          ]
        : []),
      {
        name: 'Pareto',
        type: 'scatter',
        clip: true,
        data: paretoData,
        itemStyle: { color: '#1b5e7a' },
        cursor: 'pointer',
        z: 4,
      },
      {
        name: 'Dominated',
        type: 'scatter',
        clip: true,
        data: dominatedData,
        itemStyle: { color: '#8a9498', opacity: 0.72 },
        cursor: 'pointer',
        z: 3,
      },
      ...(controlData.length > 0
        ? [
            {
              name: 'Control',
              type: 'scatter',
              clip: true,
              symbol: 'rect',
              data: controlData,
              itemStyle: { color: '#ffffff', borderColor: '#9c5221', borderWidth: 1.8 },
              cursor: 'pointer',
              z: 2,
            },
          ]
        : []),
    ],
  };
}

export function buildSoloConvergenceChartOption(
  pts: readonly SoloWavePoint[],
  bggShortLabel: string,
): EChartsCoreOption {
  const labels = pts.map((p) => p.waveLabel);
  const totalSeries = pts.map((p) => Number(p.bestTotal.toFixed(2)));
  const skSeries = pts.map((p) => Number(p.sk.toFixed(1)));
  const mnSeries = pts.map((p) => Number(p.mn.toFixed(1)));
  const bggValues = pts.map((p) => p.bestBgg).filter((val): val is number => val !== null);
  const hasBggSeries = bggValues.length >= 2;
  const bggSeries = hasBggSeries
    ? pts.map((p) => (p.bestBgg !== null ? Number(p.bestBgg.toFixed(3)) : null))
    : null;
  const bggMin = hasBggSeries ? Math.floor((Math.min(...bggValues) - 0.12) * 10) / 10 : 6.8;
  const bggMax = hasBggSeries ? Math.ceil((Math.max(...bggValues) + 0.12) * 10) / 10 : 8.2;

  return {
    animation: false,
    backgroundColor: 'transparent',
    grid: { left: 38, right: hasBggSeries ? 40 : 18, top: 14, bottom: 38 },
    tooltip: {
      trigger: 'axis',
      backgroundColor: '#ffffff',
      borderColor: '#1a1e1d',
      borderWidth: 1,
      textStyle: {
        color: '#1a1e1d',
        fontSize: 11.5,
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
      },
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
        const pt = idx >= 0 ? pts[idx] : null;
        if (!pt) return '';
        const bggLine =
          pt.bestBgg !== null
            ? `<br/>Best ${escapeHtml(bggShortLabel)}: <strong>${pt.bestBgg.toFixed(3)}</strong>`
            : '';
        const vlapLine =
          pt.victoryLapFrac !== null
            ? `<br/>Victory Lap: ${(pt.victoryLapFrac * 100).toFixed(1)}%`
            : '';
        const winLine =
          pt.primaryWinRate !== null
            ? `<br/>Primary Win: ${(pt.primaryWinRate * 100).toFixed(0)}%`
            : '';
        return `<strong>${escapeHtml(pt.waveLabel)}</strong> (${pt.evalFamily === 'neural' ? 'Neural' : 'CPU'}, N=${pt.gamesPerTier}, ${pt.configCount} cfgs)<br/>Best: ${escapeHtml(formatSoloVariantLabel(pt.bestConfigLabel))}<br/>SoloScore: <strong>${pt.bestTotal.toFixed(2)}</strong>${bggLine}<br/>SK ${pt.sk.toFixed(1)} · MN ${pt.mn.toFixed(1)} · TN ${pt.tn.toFixed(1)}${winLine}${vlapLine}`;
      },
    },
    xAxis: {
      type: 'category',
      data: labels,
      axisLine: { lineStyle: { color: '#bec3c1' } },
      axisLabel: {
        color: '#1a1e1d',
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
        fontSize: labels.length >= 12 ? 10 : 11,
        interval: 0,
      },
    },
    yAxis: [
      {
        type: 'value',
        min: 0,
        max: 100,
        interval: 25,
        axisLine: { show: false },
        splitLine: { lineStyle: { color: '#ecefed' } },
        axisLabel: {
          color: '#5a605e',
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          fontSize: 10.5,
        },
      },
      ...(hasBggSeries
        ? [
            {
              type: 'value',
              min: bggMin,
              max: bggMax,
              splitNumber: 4,
              axisLine: { show: false },
              splitLine: { show: false },
              axisLabel: {
                color: '#7c3aed',
                fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
                fontSize: 10.5,
                formatter: (val: number) => val.toFixed(1),
              },
            },
          ]
        : []),
    ],
    series: [
      {
        name: 'Best SoloScore',
        type: 'line',
        yAxisIndex: 0,
        data: totalSeries,
        smooth: 0.12,
        symbolSize: 8,
        lineStyle: { color: '#1b5e7a', width: 2.4 },
        itemStyle: { color: '#1b5e7a' },
      },
      ...(bggSeries
        ? [
            {
              name: `Best ${bggShortLabel}`,
              type: 'line',
              yAxisIndex: 1,
              data: bggSeries,
              smooth: 0.12,
              symbolSize: 7,
              lineStyle: { color: '#7c3aed', width: 2.2 },
              itemStyle: { color: '#7c3aed' },
            },
          ]
        : []),
      {
        name: 'Skill (SK)',
        type: 'line',
        yAxisIndex: 0,
        data: skSeries,
        smooth: 0.12,
        symbolSize: 6,
        lineStyle: { color: '#2b7a5b', width: 1.6, type: 'dashed' },
        itemStyle: { color: '#2b7a5b' },
      },
      {
        name: 'Meaningfulness (MN)',
        type: 'line',
        yAxisIndex: 0,
        data: mnSeries,
        smooth: 0.12,
        symbolSize: 6,
        lineStyle: { color: '#9c5221', width: 1.6, type: 'dotted' },
        itemStyle: { color: '#9c5221' },
      },
    ],
  };
}

export function buildSoloSkillLadderChartOption(
  sel: SoloConfigEntry | null,
  ctrl: SoloConfigEntry | null,
  oracle: SoloTierEval | null,
): EChartsCoreOption {
  const imperfectTiers = (sel?.tiers ?? []).filter((t) => !isSoloOracleTier(t.agentTier));
  const tiers = imperfectTiers.length > 0 ? imperfectTiers : (sel?.tiers ?? []);
  const labels = tiers.map((t) => humanSoloTier(t.agentTier));
  const winSeries = tiers.map((t) => Number((t.winRate * 100).toFixed(1)));
  const progSeries = tiers.map((t) => Number((t.avgProgressNorm * 100).toFixed(1)));
  const ctrlByTier = new Map((ctrl?.tiers ?? []).map((t) => [t.agentTier, t]));
  const ctrlWinSeries = ctrl
    ? tiers.map((t) => {
        const hit = ctrlByTier.get(t.agentTier);
        return hit ? Number((hit.winRate * 100).toFixed(1)) : null;
      })
    : null;
  const oracleCeilingSeries =
    oracle && labels.length > 0
      ? labels.map(() => Number((oracle.winRate * 100).toFixed(1)))
      : null;

  return {
    animation: false,
    backgroundColor: 'transparent',
    grid: { left: 46, right: 20, top: 16, bottom: 32 },
    tooltip: {
      trigger: 'axis',
      backgroundColor: '#ffffff',
      borderColor: '#1a1e1d',
      borderWidth: 1,
      textStyle: {
        color: '#1a1e1d',
        fontSize: 11.5,
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
      },
    },
    xAxis: {
      type: 'category',
      data: labels,
      axisLine: { lineStyle: { color: '#bec3c1' } },
      axisLabel: {
        color: '#1a1e1d',
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
        fontSize: labels.length >= 12 ? 10 : 11,
        interval: 0,
      },
    },
    yAxis: {
      type: 'value',
      min: 0,
      max: 100,
      interval: 25,
      axisLine: { show: false },
      splitLine: { lineStyle: { color: '#ecefed' } },
      axisLabel: {
        color: '#5a605e',
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
        fontSize: 10.5,
        formatter: (val: number) => `${val}%`,
      },
    },
    series: [
      {
        name: 'Win Rate',
        type: 'line',
        data: winSeries,
        smooth: 0.15,
        symbolSize: 8,
        lineStyle: { color: '#1b5e7a', width: 2.2 },
        itemStyle: { color: '#1b5e7a' },
      },
      {
        name: 'Progress',
        type: 'line',
        data: progSeries,
        smooth: 0.15,
        symbolSize: 7,
        lineStyle: { color: '#2b7a5b', width: 2, type: 'dashed' },
        itemStyle: { color: '#2b7a5b' },
      },
      ...(ctrlWinSeries
        ? [
            {
              name: 'Control Win%',
              type: 'line',
              data: ctrlWinSeries,
              smooth: 0.15,
              symbolSize: 6,
              lineStyle: { color: '#8a9498', width: 1.7, type: 'dotted' },
              itemStyle: { color: '#8a9498' },
            },
          ]
        : []),
      ...(oracleCeilingSeries && oracle
        ? [
            {
              name: `${humanSoloTier(oracle.agentTier)} Ceiling`,
              type: 'line',
              data: oracleCeilingSeries,
              symbol: 'none',
              lineStyle: { color: '#9c5221', width: 1.6, type: 'dashed' },
              itemStyle: { color: '#9c5221' },
            },
          ]
        : []),
    ],
  };
}
