import type { ECElementEvent, EChartsCoreOption } from 'echarts/core';
import type { JointRecord, TargetCurvePoint, TargetOpt } from '~/lib/domain/schemas';
import type { PlayerTargetPosterior } from '~/lib/domain/targetConfidence';
import {
  semanticPriorityCellKey,
  targetsEqual,
  type TargetOverrideMap,
} from '~/lib/domain/targetOverrides';

export const PLAYERS = [2, 3, 4, 5] as const;

export const CURVE_COLORS: Record<number, string> = {
  2: '#1b5e7a',
  3: '#2b7a5b',
  4: '#8a4f1f',
  5: '#6d4b8c',
  6: '#20262a',
};

export function groupTargetCurvesByPlayer(
  curves: readonly TargetCurvePoint[],
): Map<number, TargetCurvePoint[]> {
  const map = new Map<number, TargetCurvePoint[]>();
  for (const p of PLAYERS) map.set(p, []);
  for (const pt of curves) {
    const arr = map.get(pt.players);
    if (arr) arr.push(pt);
  }
  for (const arr of map.values()) {
    arr.sort((a, b) => a.target - b.target);
  }
  return map;
}

export function resolveOptPointByPlayer(
  byPlayer: ReadonlyMap<number, readonly TargetCurvePoint[]>,
  targetOpt: TargetOpt | null,
): Map<number, TargetCurvePoint> {
  const map = new Map<number, TargetCurvePoint>();
  for (let i = 0; i < PLAYERS.length; i++) {
    const p = PLAYERS[i]!;
    const pts = byPlayer.get(p) ?? [];
    const optTarget = targetOpt?.optimal[i];
    const match =
      (optTarget !== undefined ? pts.find((pt) => pt.target === optTarget) : undefined) ??
      pts.find((pt) => pt.isOpt) ??
      pts[0];
    if (match) map.set(p, match);
  }
  return map;
}

export function resolveInspectedTargetByPlayer(
  optPointByPlayer: ReadonlyMap<number, TargetCurvePoint>,
  overrides: TargetOverrideMap,
): Map<number, number> {
  const out = new Map<number, number>();
  for (const p of PLAYERS) {
    const custom = overrides[p];
    if (custom !== undefined) {
      out.set(p, custom);
    } else {
      const optPt = optPointByPlayer.get(p);
      if (optPt) out.set(p, optPt.target);
    }
  }
  return out;
}

export function summarizeGpuEligibility(args: {
  readonly axes: JointRecord['axes'];
  readonly byPlayer: ReadonlyMap<number, readonly TargetCurvePoint[]>;
  readonly optPointByPlayer: ReadonlyMap<number, TargetCurvePoint>;
  readonly inspectedTargetByPlayer: ReadonlyMap<number, number>;
  readonly pendingPriorityKeys: ReadonlySet<string> | undefined;
  readonly requestingCellKeys: ReadonlySet<string> | undefined;
}): {
  readonly eligibleCount: number;
  readonly queuedCount: number;
  readonly requestingCount: number;
  readonly unqueued: readonly { readonly players: number; readonly target: number }[];
} {
  const unqueued: { players: number; target: number }[] = [];
  let eligibleCount = 0;
  let queuedCount = 0;
  let requestingCount = 0;
  for (const p of PLAYERS) {
    const pts = args.byPlayer.get(p) ?? [];
    const optPt = args.optPointByPlayer.get(p) ?? null;
    const curT = args.inspectedTargetByPlayer.get(p) ?? optPt?.target ?? 18;
    const curPt = pts.find((pt) => pt.target === curT) ?? optPt;
    if (!curPt || curPt.n >= 16) continue;
    eligibleCount++;
    const cellKey = semanticPriorityCellKey(args.axes, p, curPt.target);
    if (args.pendingPriorityKeys?.has(cellKey)) {
      queuedCount++;
    } else if (args.requestingCellKeys?.has(cellKey)) {
      requestingCount++;
    } else {
      unqueued.push({ players: p, target: curPt.target });
    }
  }
  return { eligibleCount, queuedCount, requestingCount, unqueued };
}

export function hasAnyTargetOverride(
  overrides: TargetOverrideMap,
  optPointByPlayer: ReadonlyMap<number, TargetCurvePoint>,
): boolean {
  for (const p of PLAYERS) {
    const custom = overrides[p];
    const optPt = optPointByPlayer.get(p);
    if (custom !== undefined && optPt && custom !== optPt.target) return true;
  }
  return false;
}

export function formatBoundHitLabels(targetOpt: TargetOpt | null): string[] {
  if (!targetOpt) return [];
  const [rMin, rMax] = targetOpt.range;
  const labels: string[] = [];
  for (let i = 0; i < PLAYERS.length; i++) {
    if (!targetOpt.atBounds[i]) continue;
    const p = PLAYERS[i]!;
    const t = targetOpt.optimal[i]!;
    const side = t <= rMin ? `floor (${rMin})` : `ceiling (${rMax})`;
    labels.push(`${p}P hit ${side}`);
  }
  return labels;
}

export function computeMonotonicJointDelta(
  targetOpt: TargetOpt | null,
  byPlayer: ReadonlyMap<number, readonly TargetCurvePoint[]>,
  optPointByPlayer: ReadonlyMap<number, TargetCurvePoint>,
): number | null {
  if (!targetOpt || targetsEqual(targetOpt.optimal, targetOpt.monotonic)) return null;
  let optSum = 0;
  let monoSum = 0;
  let count = 0;
  for (let i = 0; i < PLAYERS.length; i++) {
    const p = PLAYERS[i]!;
    const pts = byPlayer.get(p) ?? [];
    const optPt = optPointByPlayer.get(p);
    const monoPt = pts.find((pt) => pt.target === targetOpt.monotonic[i]);
    if (optPt && monoPt) {
      optSum += optPt.jointP;
      monoSum += monoPt.jointP;
      count += 1;
    }
  }
  return count > 0 ? (monoSum - optSum) / count : null;
}

export function computeOverrideJointDelta(
  hasOverride: boolean,
  byPlayer: ReadonlyMap<number, readonly TargetCurvePoint[]>,
  optPointByPlayer: ReadonlyMap<number, TargetCurvePoint>,
  inspectedTargetByPlayer: ReadonlyMap<number, number>,
): number | null {
  if (!hasOverride) return null;
  let optSum = 0;
  let curSum = 0;
  let count = 0;
  for (const p of PLAYERS) {
    const pts = byPlayer.get(p) ?? [];
    const optPt = optPointByPlayer.get(p);
    const curT = inspectedTargetByPlayer.get(p);
    const curPt = pts.find((pt) => pt.target === curT);
    if (optPt && curPt) {
      optSum += optPt.jointP;
      curSum += curPt.jointP;
      count += 1;
    }
  }
  return count > 0 ? (curSum - optSum) / count : null;
}

export function computeSteppedTarget(
  pts: readonly TargetCurvePoint[],
  currentTarget: number | undefined,
  delta: number,
): number | null {
  if (pts.length === 0) return null;
  const curIdx = pts.findIndex((pt) => pt.target === currentTarget);
  const nextIdx = Math.max(0, Math.min(pts.length - 1, (curIdx >= 0 ? curIdx : 0) + delta));
  return pts[nextIdx]?.target ?? null;
}

export function extractClickedTargetPoint(
  params: ECElementEvent,
): { readonly players: number; readonly target: number } | null {
  const d = params.data;
  if (typeof d !== 'object' || d === null || !('value' in d)) return null;
  const val = d.value;
  if (!Array.isArray(val) || val.length < 4) return null;
  const p = Number(val[2]);
  const t = Number(val[3]);
  if (Number.isInteger(p) && Number.isInteger(t)) {
    return { players: p, target: t };
  }
  return null;
}

export function buildTargetCurvesChartOption(args: {
  readonly curves: readonly TargetCurvePoint[];
  readonly inspectedTargetByPlayer: ReadonlyMap<number, number>;
  readonly optPointByPlayer: ReadonlyMap<number, TargetCurvePoint>;
  readonly posteriors: ReadonlyMap<number, PlayerTargetPosterior>;
}): EChartsCoreOption {
  const { curves, inspectedTargetByPlayer, optPointByPlayer, posteriors } = args;

  let minT = Infinity;
  let maxT = -Infinity;
  for (const pt of curves) {
    if (pt.target < minT) minT = pt.target;
    if (pt.target > maxT) maxT = pt.target;
  }
  if (!Number.isFinite(minT)) {
    minT = 10;
    maxT = 30;
  }

  const pointLookup = new Map<string, TargetCurvePoint>();
  for (const pt of curves) {
    pointLookup.set(`${pt.players}:${pt.target}`, pt);
  }

  let globalPeak = 10;
  for (const post of posteriors.values()) {
    if (post.maxDensityPct > globalPeak) globalPeak = post.maxDensityPct;
  }

  const bellSeries = PLAYERS.map((p) => {
    const post = posteriors.get(p);
    const color = CURVE_COLORS[p] ?? '#333';
    const curT = inspectedTargetByPlayer.get(p);
    const optT = optPointByPlayer.get(p)?.target;
    const isOverridden = curT !== undefined && optT !== undefined && curT !== optT;

    const curvePoints = (post?.bellCurve ?? []).map((bp) => {
      const nearestInt = Math.round(bp.target);
      const isExactInt = Math.abs(bp.target - nearestInt) < 1e-6;
      const isMode = isExactInt && nearestInt === post?.modeTarget;
      const isSel = isExactInt && isOverridden && nearestInt === curT;
      return {
        value: [bp.target, bp.densityPct, p, nearestInt, bp.densityPct],
        symbol: isSel ? 'diamond' : 'circle',
        symbolSize: isSel ? 10 : isMode ? 8 : 0,
        itemStyle: {
          color: isSel ? '#ffffff' : color,
          borderColor: isSel ? '#8a4f1f' : '#ffffff',
          borderWidth: isSel ? 2.2 : 1.5,
        },
        label: isMode
          ? {
              show: true,
              position: 'top',
              distance: 5,
              formatter: `${p}P: ${nearestInt}`,
              fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
              fontSize: 10,
              fontWeight: 600,
              color,
            }
          : undefined,
      };
    });

    return {
      name: `${p}P`,
      type: 'line',
      smooth: 0.25,
      showSymbol: true,
      symbolSize: 0,
      lineStyle: { color, width: 2.2 },
      itemStyle: { color },
      areaStyle: {
        color,
        opacity: 0.14,
        origin: 'auto',
      },
      emphasis: { focus: 'series' },
      data: curvePoints,
    };
  });

  return {
    animation: false,
    grid: { left: 52, right: 24, top: 24, bottom: 38 },
    tooltip: {
      trigger: 'item',
      backgroundColor: '#ffffff',
      borderColor: '#d0d5d8',
      borderWidth: 1,
      textStyle: { color: '#141a1d', fontSize: 12 },
      formatter: (params: unknown) => {
        if (typeof params !== 'object' || params === null || !('data' in params)) return '';
        const rawData = params.data;
        if (typeof rawData !== 'object' || rawData === null || !('value' in rawData)) {
          return '';
        }
        const d = rawData.value;
        if (!Array.isArray(d) || d.length < 4) return '';
        const p = Number(d[2]);
        const t = Number(d[3]);
        const post = posteriors.get(p);
        const pt = pointLookup.get(`${p}:${t}`);
        if (!post) return '';
        const probPct = ((post.probByTarget.get(t) ?? 0) * 100).toFixed(1);
        const within1Pct = (post.withinOneProb * 100).toFixed(0);
        const badge = t === post.modeTarget ? ' · <strong>Peak T*</strong>' : '';
        const extra = pt
          ? `<div>Joint <strong>${pt.jointP.toFixed(2)}</strong> · AI ${pt.pm.toFixed(1)} ±${pt.se.toFixed(1)} · ${pt.turns.toFixed(1)} turns</div><div style="color:#555;margin-top:2px">${pt.n > 0 ? `${pt.n} measured games` : 'surrogate prediction'}</div>`
          : '';
        return [
          `<div style="font-weight:600;margin-bottom:4px">${p}P · Target ${t} pts${badge}</div>`,
          `<div>Optimal probability: <strong>${probPct}%</strong> <span style="color:#555">(${within1Pct}% within ±1 pt of ${post.modeTarget})</span></div>`,
          `<div>90% credible range: <strong>${post.ci90[0]}–${post.ci90[1]} pts</strong> (mean ${post.meanTarget.toFixed(1)}, SD ${post.sdTarget.toFixed(1)})</div>`,
          extra,
        ].join('');
      },
    },
    xAxis: {
      type: 'value',
      name: 'Points',
      nameLocation: 'middle',
      nameGap: 24,
      min: minT,
      max: maxT,
      minInterval: 1,
      axisLine: { lineStyle: { color: '#cbd2d6' } },
      splitLine: { lineStyle: { color: '#eef1f2' } },
      axisLabel: { color: '#556066', fontSize: 11 },
    },
    yAxis: {
      type: 'value',
      name: 'Confidence (%)',
      nameTextStyle: { color: '#556066', fontSize: 11, align: 'left' },
      min: 0,
      max: Math.ceil((globalPeak * 1.18) / 5) * 5,
      axisLine: { show: false },
      splitLine: { lineStyle: { color: '#eef1f2' } },
      axisLabel: {
        color: '#556066',
        fontSize: 11,
        formatter: (val: number) => `${Math.round(val)}%`,
      },
    },
    series: bellSeries,
  };
}
