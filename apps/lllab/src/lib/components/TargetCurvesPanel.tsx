import type { ECElementEvent, EChartsCoreOption } from 'echarts/core';
import { createMemo, createSignal, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { formatSigned } from '~/lib/domain/landscape';
import type { JointConfigDetail, JointRecord, TargetCurvePoint } from '~/lib/domain/schemas';
import {
  computeAllPlayerTargetPosteriors,
  type PlayerTargetPosterior,
} from '~/lib/domain/targetConfidence';
import {
  monotonicDirectionLabel,
  semanticPriorityCellKey,
  type TargetOverrideMap,
} from '~/lib/domain/targetOverrides';
import { EChart } from './EChart';
import { PlateHeader } from './PlateHeader';
import styles from './TargetCurvesPanel.module.css';

export interface TargetCurvesPanelProps {
  record: JointRecord;
  detail: JointConfigDetail | null | undefined;
  overrides?: TargetOverrideMap;
  onChangeTarget?: (players: number, target: number) => void;
  onApplyMonotonic?: () => void;
  onResetOverrides?: () => void;
  pendingPriorityKeys?: ReadonlySet<string>;
  requestingCellKeys?: ReadonlySet<string>;
  gpuQueueError?: string | null;
  onRequestGpuTest?: (players: number, target: number) => void;
  onRequestAllGpuTests?: (
    cells: readonly { readonly players: number; readonly target: number }[],
  ) => void;
  plateNumber?: string;
}

type CurveMetricKey = 'confidence' | 'jointP' | 'pm' | 'turns' | 'sdPct';
type BellLayoutMode = 'overlaid' | 'ridgeline';

const PLAYERS = [2, 3, 4, 5, 6] as const;

const CURVE_COLORS: Record<number, string> = {
  2: '#1b5e7a',
  3: '#2b7a5b',
  4: '#8a4f1f',
  5: '#6d4b8c',
  6: '#20262a',
};

const METRIC_OPTIONS: readonly {
  readonly key: CurveMetricKey;
  readonly label: string;
  readonly axisLabel: string;
}[] = [
  { key: 'confidence', label: 'Confidence (Bell)', axisLabel: 'Optimal Target Confidence (%)' },
  { key: 'jointP', label: 'Joint Score', axisLabel: 'Joint Score (0–100)' },
  { key: 'pm', label: 'AI Score', axisLabel: 'AI Balance Score (0–100)' },
  { key: 'turns', label: 'Turns', axisLabel: 'Average Turns' },
  { key: 'sdPct', label: 'Tiebreak %', axisLabel: 'Sudden Death / Draw %' },
];

function readCurveMetric(
  pt: TargetCurvePoint,
  metric: Exclude<CurveMetricKey, 'confidence'>,
): number {
  switch (metric) {
    case 'jointP':
      return pt.jointP;
    case 'pm':
      return pt.pm;
    case 'turns':
      return pt.turns;
    case 'sdPct':
      return pt.sdPct;
    default: {
      const exhaustive: never = metric;
      return exhaustive;
    }
  }
}

export function TargetCurvesPanel(props: TargetCurvesPanelProps) {
  const [metric, setMetric] = createSignal<CurveMetricKey>('confidence');
  const [bellLayout, setBellLayout] = createSignal<BellLayoutMode>('overlaid');

  // Keep the previous target curves mounted while a newly selected config's curves load
  // so ECharts is never torn down and page height never collapses mid-click.
  const displayDetail = createMemo<JointConfigDetail | null>((prev) => {
    if (props.detail?.targetCurves?.length) return props.detail;
    return prev ?? null;
  });
  const isCurvesPending = createMemo(
    () => Boolean(displayDetail()) && props.detail?.key !== props.record.key,
  );
  const curves = createMemo(() => displayDetail()?.targetCurves ?? []);
  const targetOpt = createMemo(
    () =>
      props.detail?.targetOpt ??
      props.record.bayes?.targetOpt ??
      displayDetail()?.targetOpt ??
      null,
  );
  const activeOverrides = createMemo<TargetOverrideMap>(() => props.overrides ?? {});

  const byPlayer = createMemo(() => {
    const map = new Map<number, TargetCurvePoint[]>();
    for (const p of PLAYERS) map.set(p, []);
    for (const pt of curves()) {
      const arr = map.get(pt.players);
      if (arr) arr.push(pt);
    }
    for (const arr of map.values()) {
      arr.sort((a, b) => a.target - b.target);
    }
    return map;
  });

  const posteriors = createMemo<ReadonlyMap<number, PlayerTargetPosterior>>(() =>
    computeAllPlayerTargetPosteriors(curves(), props.record.key),
  );

  const optPointByPlayer = createMemo(() => {
    const map = new Map<number, TargetCurvePoint>();
    const opt = targetOpt();
    for (let i = 0; i < PLAYERS.length; i++) {
      const p = PLAYERS[i]!;
      const pts = byPlayer().get(p) ?? [];
      const optTarget = opt?.optimal[i];
      const match =
        (optTarget !== undefined ? pts.find((pt) => pt.target === optTarget) : undefined) ??
        pts.find((pt) => pt.isOpt) ??
        pts[0];
      if (match) map.set(p, match);
    }
    return map;
  });

  const inspectedTargetByPlayer = createMemo(() => {
    const ov = activeOverrides();
    const out = new Map<number, number>();
    for (const p of PLAYERS) {
      const custom = ov[p];
      if (custom !== undefined) {
        out.set(p, custom);
      } else {
        const optPt = optPointByPlayer().get(p);
        if (optPt) out.set(p, optPt.target);
      }
    }
    return out;
  });

  const gpuSummary = createMemo(() => {
    const unqueued: { players: number; target: number }[] = [];
    let eligibleCount = 0;
    let queuedCount = 0;
    let requestingCount = 0;
    for (const p of PLAYERS) {
      const pts = byPlayer().get(p) ?? [];
      const optPt = optPointByPlayer().get(p) ?? null;
      const curT = inspectedTargetByPlayer().get(p) ?? optPt?.target ?? 18;
      const curPt = pts.find((pt) => pt.target === curT) ?? optPt;
      if (!curPt || curPt.n >= 16) continue;
      eligibleCount++;
      const cellKey = semanticPriorityCellKey(props.record.axes, p, curPt.target);
      if (props.pendingPriorityKeys?.has(cellKey)) {
        queuedCount++;
      } else if (props.requestingCellKeys?.has(cellKey)) {
        requestingCount++;
      } else {
        unqueued.push({ players: p, target: curPt.target });
      }
    }
    return { eligibleCount, queuedCount, requestingCount, unqueued };
  });

  const hasAnyOverride = createMemo(() => {
    const ov = activeOverrides();
    for (const p of PLAYERS) {
      const custom = ov[p];
      const optPt = optPointByPlayer().get(p);
      if (custom !== undefined && optPt && custom !== optPt.target) return true;
    }
    return false;
  });

  const boundHitLabels = createMemo(() => {
    const opt = targetOpt();
    if (!opt) return [];
    const [rMin, rMax] = opt.range;
    const labels: string[] = [];
    for (let i = 0; i < PLAYERS.length; i++) {
      if (!opt.atBounds[i]) continue;
      const p = PLAYERS[i]!;
      const t = opt.optimal[i]!;
      const side = t <= rMin ? `floor (${rMin})` : `ceiling (${rMax})`;
      labels.push(`${p}P hit ${side}`);
    }
    return labels;
  });

  const monotonicDiffers = createMemo(() => {
    const opt = targetOpt();
    if (!opt) return false;
    return opt.optimal.some((t, i) => t !== opt.monotonic[i]);
  });

  const monotonicJointDelta = createMemo(() => {
    const opt = targetOpt();
    if (!opt || !monotonicDiffers()) return null;
    let optSum = 0;
    let monoSum = 0;
    let count = 0;
    for (let i = 0; i < PLAYERS.length; i++) {
      const p = PLAYERS[i]!;
      const pts = byPlayer().get(p) ?? [];
      const optPt = optPointByPlayer().get(p);
      const monoPt = pts.find((pt) => pt.target === opt.monotonic[i]);
      if (optPt && monoPt) {
        optSum += optPt.jointP;
        monoSum += monoPt.jointP;
        count += 1;
      }
    }
    return count > 0 ? (monoSum - optSum) / count : null;
  });

  const overrideJointDelta = createMemo(() => {
    if (!hasAnyOverride()) return null;
    let optSum = 0;
    let curSum = 0;
    let count = 0;
    for (const p of PLAYERS) {
      const pts = byPlayer().get(p) ?? [];
      const optPt = optPointByPlayer().get(p);
      const curT = inspectedTargetByPlayer().get(p);
      const curPt = pts.find((pt) => pt.target === curT);
      if (optPt && curPt) {
        optSum += optPt.jointP;
        curSum += curPt.jointP;
        count += 1;
      }
    }
    return count > 0 ? (curSum - optSum) / count : null;
  });

  function stepPlayerTarget(p: number, delta: number) {
    if (!props.onChangeTarget) return;
    const pts = byPlayer().get(p) ?? [];
    if (pts.length === 0) return;
    const curT = inspectedTargetByPlayer().get(p);
    const curIdx = pts.findIndex((pt) => pt.target === curT);
    const nextIdx = Math.max(0, Math.min(pts.length - 1, (curIdx >= 0 ? curIdx : 0) + delta));
    const nextPt = pts[nextIdx];
    if (nextPt) props.onChangeTarget(p, nextPt.target);
  }

  const metricMeta = createMemo(
    () => METRIC_OPTIONS.find((m) => m.key === metric()) ?? METRIC_OPTIONS[0]!,
  );

  const chartOption = createMemo<EChartsCoreOption>(() => {
    const mKey = metric();
    const meta = metricMeta();
    const map = byPlayer();
    const inspected = inspectedTargetByPlayer();
    const optPts = optPointByPlayer();
    const postMap = posteriors();

    let minT = Infinity;
    let maxT = -Infinity;
    for (const pt of curves()) {
      if (pt.target < minT) minT = pt.target;
      if (pt.target > maxT) maxT = pt.target;
    }
    if (!Number.isFinite(minT)) {
      minT = 10;
      maxT = 30;
    }

    const pointLookup = new Map<string, TargetCurvePoint>();
    for (const pt of curves()) {
      pointLookup.set(`${pt.players}:${pt.target}`, pt);
    }

    if (mKey === 'confidence') {
      const isRidgeline = bellLayout() === 'ridgeline';
      let globalPeak = 10;
      for (const post of postMap.values()) {
        if (post.maxDensityPct > globalPeak) globalPeak = post.maxDensityPct;
      }
      const laneStep = isRidgeline ? Math.max(18, Math.ceil((globalPeak * 0.78) / 5) * 5) : 0;

      const bellSeries = PLAYERS.map((p, idx) => {
        const post = postMap.get(p);
        const color = CURVE_COLORS[p] ?? '#333';
        const baselineY = isRidgeline ? (4 - idx) * laneStep : 0;
        const curT = inspected.get(p);
        const optT = optPts.get(p)?.target;
        const isOverridden = curT !== undefined && optT !== undefined && curT !== optT;

        const curvePoints = (post?.bellCurve ?? []).map((bp) => {
          const nearestInt = Math.round(bp.target);
          const isExactInt = Math.abs(bp.target - nearestInt) < 1e-6;
          const isMode = isExactInt && nearestInt === post?.modeTarget;
          const isSel = isExactInt && isOverridden && nearestInt === curT;
          return {
            value: [bp.target, baselineY + bp.densityPct, p, nearestInt, bp.densityPct],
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
            opacity: isRidgeline ? 0.22 : 0.14,
            origin: isRidgeline ? baselineY : 'auto',
          },
          emphasis: { focus: 'series' },
          data: curvePoints,
        };
      });

      return {
        animation: false,
        grid: { left: isRidgeline ? 44 : 52, right: 24, top: 24, bottom: 38 },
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
            const post = postMap.get(p);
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
          name: 'Point target',
          nameLocation: 'middle',
          nameGap: 24,
          min: minT,
          max: maxT,
          minInterval: 1,
          axisLine: { lineStyle: { color: '#cbd2d6' } },
          splitLine: { lineStyle: { color: '#eef1f2' } },
          axisLabel: { color: '#556066', fontSize: 11 },
        },
        yAxis: isRidgeline
          ? {
              type: 'value',
              min: 0,
              max: 4 * laneStep + globalPeak * 1.15,
              interval: laneStep,
              axisLine: { show: false },
              axisTick: { show: false },
              splitLine: { lineStyle: { color: '#e2e6e8' } },
              axisLabel: {
                color: '#20262a',
                fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
                fontSize: 11,
                fontWeight: 600,
                formatter: (val: number) => {
                  const laneIdx = Math.round(val / laneStep);
                  const p = 6 - laneIdx;
                  return p >= 2 && p <= 6 && Math.abs(val - laneIdx * laneStep) < 0.5
                    ? `${p}P`
                    : '';
                },
              },
            }
          : {
              type: 'value',
              name: meta.axisLabel,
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

    const series = PLAYERS.map((p) => {
      const pts = map.get(p) ?? [];
      const color = CURVE_COLORS[p] ?? '#333';
      const optT = optPts.get(p)?.target;
      const curT = inspected.get(p);
      const isOverridden = curT !== undefined && optT !== undefined && curT !== optT;

      return {
        name: `${p}P`,
        type: 'line',
        smooth: 0.18,
        showSymbol: true,
        lineStyle: { color, width: 2 },
        itemStyle: { color },
        emphasis: { focus: 'series' },
        data: pts.map((pt) => {
          const isOpt = pt.target === optT || pt.isOpt;
          const isSelected = isOverridden && pt.target === curT;
          const measured = pt.n > 0;
          return {
            value: [pt.target, readCurveMetric(pt, mKey), p, pt.target],
            symbol: isSelected ? 'diamond' : 'circle',
            symbolSize: isSelected ? 11 : isOpt ? 10 : measured ? 6 : 4,
            itemStyle: {
              color: isSelected ? '#ffffff' : measured || isOpt ? color : '#ffffff',
              borderColor: isSelected ? '#8a4f1f' : color,
              borderWidth: isSelected ? 2.5 : isOpt ? 2.5 : 1.5,
            },
          };
        }),
      };
    });

    return {
      animation: false,
      grid: { left: 52, right: 24, top: 22, bottom: 38 },
      tooltip: {
        trigger: 'item',
        backgroundColor: '#ffffff',
        borderColor: '#d0d5d8',
        borderWidth: 1,
        textStyle: { color: '#141a1d', fontSize: 12 },
        formatter: (params: unknown) => {
          if (typeof params !== 'object' || params === null || !('data' in params)) return '';
          const rawData = params.data;
          if (typeof rawData !== 'object' || rawData === null || !('value' in rawData)) return '';
          const d = rawData.value;
          if (!Array.isArray(d) || d.length < 4) return '';
          const p = Number(d[2]);
          const t = Number(d[3]);
          const pt = pointLookup.get(`${p}:${t}`);
          if (!pt) return '';
          const badge = pt.isOpt ? ' · <strong>Optimal T*</strong>' : '';
          const src = pt.n > 0 ? `${pt.n} measured games` : 'surrogate prediction';
          const p95Bit = pt.p95 !== undefined ? ` · P95 ${Math.round(pt.p95)}` : '';
          return [
            `<div style="font-weight:600;margin-bottom:4px">${p}P · Target ${pt.target} pts${badge}</div>`,
            `<div>Joint Score: <strong>${pt.jointP.toFixed(2)}</strong></div>`,
            `<div>AI Score: <strong>${pt.pm.toFixed(1)}</strong> ±${pt.se.toFixed(1)} <span style="color:#666">(90% ${pt.ci90Lo.toFixed(1)}–${pt.ci90Hi.toFixed(1)})</span></div>`,
            `<div>Turns: <strong>${pt.turns.toFixed(1)}</strong>${p95Bit} · Tiebreak: ${pt.sdPct.toFixed(1)}% · Setbacks: ${pt.lossPct.toFixed(1)}%</div>`,
            `<div style="color:#555;margin-top:3px">Pass odds ${(pt.pOk * 100).toFixed(0)}% · ${src}</div>`,
          ].join('');
        },
      },
      xAxis: {
        type: 'value',
        name: 'Point target',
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
        name: meta.axisLabel,
        nameTextStyle: { color: '#556066', fontSize: 11, align: 'left' },
        scale: mKey !== 'sdPct',
        min: mKey === 'sdPct' ? 0 : undefined,
        axisLine: { show: false },
        splitLine: { lineStyle: { color: '#eef1f2' } },
        axisLabel: { color: '#556066', fontSize: 11 },
      },
      series,
    };
  });

  function handlePointClick(params: ECElementEvent) {
    if (!props.onChangeTarget) return;
    const d = params.data;
    if (typeof d !== 'object' || d === null || !('value' in d)) return;
    const val = d.value;
    if (!Array.isArray(val) || val.length < 4) return;
    const p = Number(val[2]);
    const t = Number(val[3]);
    if (Number.isInteger(p) && Number.isInteger(t)) {
      props.onChangeTarget(p, t);
    }
  }

  return (
    <Show when={curves().length > 0}>
      <section
        id="tuner-target-curves"
        class="plate"
        aria-label="Per-player-count point target confidence and response curves"
      >
        <PlateHeader
          number={props.plateNumber ?? '#02'}
          title={
            metric() === 'confidence'
              ? 'Optimal point-target confidence by player count (2P–6P)'
              : 'Point target response curves by player count (2P–6P)'
          }
          caption={
            metric() === 'confidence'
              ? props.onRequestGpuTest
                ? 'Tall, narrow bell = high confidence in that exact point target · wide, flat bell = uncertain (click Test on GPU below)'
                : 'Tall, narrow bell = high confidence in that exact point target · wide, flat bell = uncertain'
              : 'Solid markers = measured games · hollow = predicted · large dot = optimal T* · stepping any player count updates the dossier live'
          }
          controls={
            <For each={METRIC_OPTIONS}>
              {(opt) => (
                <button
                  type="button"
                  class={cx('btn', metric() === opt.key && 'btn-active')}
                  onClick={() => setMetric(opt.key)}
                >
                  {opt.label}
                </button>
              )}
            </For>
          }
        />

        <div
          class={cx(styles.body, isCurvesPending() && styles.isPendingBody)}
          aria-busy={isCurvesPending() ? 'true' : undefined}
        >
          <div class={styles.summaryBar}>
            <Show when={targetOpt()}>
              {(opt) => (
                <>
                  <div class={styles.pillGroup}>
                    <span class="eyebrow">Optimal T*</span>
                    <span class={`mono ${styles.vecVal}`}>{opt().optimal.join(' / ')}</span>
                    <span class={`mono ${styles.rangeHint}`}>
                      range {opt().range[0]}–{opt().range[1]}
                    </span>
                  </div>

                  <div class={styles.pillGroup}>
                    <span class="eyebrow">
                      Monotonic ({monotonicDirectionLabel(opt().monotonic)})
                    </span>
                    <span class={`mono ${styles.vecVal}`}>
                      {monotonicDiffers() ? opt().monotonic.join(' / ') : 'Matches optimal'}
                    </span>
                    <Show when={monotonicDiffers() && props.onApplyMonotonic}>
                      <button
                        type="button"
                        class="btn"
                        onClick={() => props.onApplyMonotonic?.()}
                        title="Apply the highest-scoring monotonic rulebook target schedule (either non-increasing or non-decreasing)"
                      >
                        Apply monotonic
                        <Show when={monotonicJointDelta() !== null}>
                          {' '}
                          ({formatSigned(monotonicJointDelta()!, 2)})
                        </Show>
                      </button>
                    </Show>
                  </div>
                </>
              )}
            </Show>

            <Show when={boundHitLabels().length > 0}>
              <span
                class="mark-tag mark-tag-caution"
                title="Optimal target landed on the edge of the search range — widen Point Target Search Range in Sweep Designer if you want to explore beyond it."
              >
                Bound hit: {boundHitLabels().join(', ')}
              </span>
            </Show>

            <Show when={hasAnyOverride() && props.onResetOverrides}>
              <div class={styles.overrideBanner}>
                <span class="mono">
                  Override active
                  <Show when={overrideJointDelta() !== null}>
                    {' '}
                    (Δ Joint{' '}
                    <strong class={(overrideJointDelta() ?? 0) >= 0 ? 'delta-pos' : 'delta-neg'}>
                      {formatSigned(overrideJointDelta()!, 2)}
                    </strong>
                    )
                  </Show>
                </span>
                <button type="button" class="btn" onClick={() => props.onResetOverrides?.()}>
                  Reset to T*
                </button>
              </div>
            </Show>
          </div>

          <div class={styles.chartWrap}>
            <div class={styles.legendBar}>
              <div class={styles.legendRow} aria-label="Player count line legend">
                <For each={PLAYERS}>
                  {(p) => {
                    const post = () => posteriors().get(p);
                    return (
                      <span class={styles.legendItem}>
                        <i class={styles.legendLine} style={{ background: CURVE_COLORS[p] }} />
                        <span class="mono">
                          <strong>{p}P</strong>
                          <Show when={post()}>
                            {(po) => (
                              <span class={styles.legendCi}>
                                {' '}
                                ({po().ci90[0]}–{po().ci90[1]})
                              </span>
                            )}
                          </Show>
                        </span>
                      </span>
                    );
                  }}
                </For>
              </div>

              <Show when={metric() === 'confidence'}>
                <div class={styles.layoutToggle} role="group" aria-label="Bell curve layout">
                  <button
                    type="button"
                    class={cx(styles.layoutBtn, bellLayout() === 'overlaid' && styles.layoutBtnOn)}
                    onClick={() => setBellLayout('overlaid')}
                  >
                    Overlaid
                  </button>
                  <button
                    type="button"
                    class={cx(styles.layoutBtn, bellLayout() === 'ridgeline' && styles.layoutBtnOn)}
                    onClick={() => setBellLayout('ridgeline')}
                  >
                    Stacked lanes
                  </button>
                </div>
              </Show>
            </div>
            <EChart
              option={chartOption()}
              height={metric() === 'confidence' && bellLayout() === 'ridgeline' ? '360px' : '300px'}
              ariaLabel="Point target confidence bell curves and response curves across 2 to 6 players"
              onPointClick={handlePointClick}
            />
          </div>

          <Show
            when={
              props.onRequestGpuTest &&
              (gpuSummary().eligibleCount > 0 ||
                gpuSummary().queuedCount > 0 ||
                Boolean(props.gpuQueueError))
            }
          >
            <div class={styles.gpuQueueBar} role="status" aria-live="polite">
              <div class={styles.gpuQueueInfo}>
                <Show
                  when={gpuSummary().queuedCount > 0}
                  fallback={
                    <span class="mono">
                      {gpuSummary().requestingCount > 0
                        ? `Queueing ${gpuSummary().requestingCount} target${gpuSummary().requestingCount === 1 ? '' : 's'} for GPU…`
                        : `${gpuSummary().eligibleCount} player count${gpuSummary().eligibleCount === 1 ? '' : 's'} under 16 measured games`}
                    </span>
                  }
                >
                  <span class={styles.gpuQueueLive}>
                    <i class={styles.gpuPulseDot} aria-hidden="true" />
                    <strong class="mono">
                      {gpuSummary().queuedCount}
                      {gpuSummary().eligibleCount > 0 ? `/${gpuSummary().eligibleCount}` : ''}{' '}
                      queued for GPU
                    </strong>
                    <span class={styles.gpuQueueHint}>
                      picked up on the next batch (~15–25s) · updates automatically
                    </span>
                  </span>
                </Show>
                <Show when={props.gpuQueueError}>
                  {(errMsg) => <span class={styles.gpuErrorText}>{errMsg()}</span>}
                </Show>
              </div>
              <Show when={props.onRequestAllGpuTests && gpuSummary().unqueued.length >= 2}>
                <button
                  type="button"
                  class={`btn ${styles.gpuBatchBtn}`}
                  disabled={gpuSummary().requestingCount > 0}
                  onClick={() => props.onRequestAllGpuTests?.(gpuSummary().unqueued)}
                  title="Queue 16 real GPU games for every unqueued player count below"
                >
                  {gpuSummary().requestingCount > 0
                    ? 'Queueing…'
                    : `Test all ${gpuSummary().unqueued.length} on GPU (16g)`}
                </button>
              </Show>
            </div>
          </Show>

          <div class={styles.cardsGrid} aria-label="Per-player-count target inspector">
            <For each={PLAYERS}>
              {(p, pIdx) => {
                const pts = () => byPlayer().get(p) ?? [];
                const optPt = () => optPointByPlayer().get(p) ?? null;
                const post = () => posteriors().get(p) ?? null;
                const curT = () => inspectedTargetByPlayer().get(p) ?? optPt()?.target ?? 18;
                const curPt = () => pts().find((pt) => pt.target === curT()) ?? optPt();
                const isAtMin = () => {
                  const list = pts();
                  return list.length === 0 || curT() <= list[0]!.target;
                };
                const isAtMax = () => {
                  const list = pts();
                  return list.length === 0 || curT() >= list.at(-1)!.target;
                };
                const isOverridden = () => {
                  const o = optPt();
                  return Boolean(o && curT() !== o.target);
                };
                const atBound = () => Boolean(targetOpt()?.atBounds[pIdx()]);
                const cellQueueKey = () =>
                  semanticPriorityCellKey(props.record.axes, p, curPt()?.target ?? curT());
                const isQueued = () => Boolean(props.pendingPriorityKeys?.has(cellQueueKey()));
                const isRequesting = () => Boolean(props.requestingCellKeys?.has(cellQueueKey()));

                return (
                  <div class={cx(styles.pCard, isOverridden() && styles.pCardOverridden)}>
                    <div class={styles.pCardHead}>
                      <span class={styles.pLabel}>
                        <i class={styles.pDot} style={{ background: CURVE_COLORS[p] }} />
                        <strong class="mono">{p}P</strong>
                      </span>
                      <div class={styles.pBadges}>
                        <Show
                          when={isOverridden()}
                          fallback={<span class="mark-tag mark-tag-select">T*</span>}
                        >
                          <span class="mark-tag">Override</span>
                        </Show>
                        <Show when={atBound()}>
                          <span
                            class="mark-tag mark-tag-caution"
                            title="Optimal target hit search bound"
                          >
                            Bound
                          </span>
                        </Show>
                      </div>
                    </div>

                    <Show
                      when={props.onChangeTarget}
                      fallback={<div class={`mono ${styles.staticVal}`}>{curT()} pts</div>}
                    >
                      <div class={styles.stepper}>
                        <button
                          type="button"
                          class={styles.stepBtn}
                          disabled={isAtMin()}
                          onClick={() => stepPlayerTarget(p, -1)}
                          aria-label={`Decrease ${p}P target`}
                        >
                          −
                        </button>
                        <span class={`mono ${styles.stepVal}`}>{curT()} pts</span>
                        <button
                          type="button"
                          class={styles.stepBtn}
                          disabled={isAtMax()}
                          onClick={() => stepPlayerTarget(p, 1)}
                          aria-label={`Increase ${p}P target`}
                        >
                          +
                        </button>
                      </div>
                    </Show>

                    <Show when={curPt()}>
                      {(pt) => {
                        const dJoint = () => (optPt() ? pt().jointP - optPt()!.jointP : 0);
                        const dPm = () => (optPt() ? pt().pm - optPt()!.pm : 0);
                        const dTurns = () => (optPt() ? pt().turns - optPt()!.turns : 0);
                        return (
                          <>
                            <dl class={styles.statList}>
                              <Show when={post()}>
                                {(po) => (
                                  <div class={styles.statRow}>
                                    <dt title="90% credible range for the optimal point target and probability within ±1 pt">
                                      90% Target
                                    </dt>
                                    <dd class="mono">
                                      <Show when={po().confidenceLevel === 'low'}>
                                        <span
                                          class="low-conf-mark"
                                          title="Wide target posterior — low confidence in exact point total"
                                          aria-label="Low confidence"
                                        >
                                          ◌
                                        </span>{' '}
                                      </Show>
                                      <strong>
                                        {po().ci90[0]}–{po().ci90[1]}
                                      </strong>{' '}
                                      <span class={styles.rangeHint}>
                                        ({(po().withinOneProb * 100).toFixed(0)}% ±1)
                                      </span>
                                    </dd>
                                  </div>
                                )}
                              </Show>
                              <div class={styles.statRow}>
                                <dt>Joint</dt>
                                <dd class="mono">
                                  <strong>{pt().jointP.toFixed(2)}</strong>
                                  <Show when={isOverridden() && Math.abs(dJoint()) >= 0.01}>
                                    {' '}
                                    <span class={dJoint() >= 0 ? 'delta-pos' : 'delta-neg'}>
                                      {formatSigned(dJoint(), 2)}
                                    </span>
                                  </Show>
                                </dd>
                              </div>
                              <div class={styles.statRow}>
                                <dt>AI</dt>
                                <dd class="mono">
                                  {pt().pm.toFixed(1)}
                                  <Show when={isOverridden() && Math.abs(dPm()) >= 0.05}>
                                    {' '}
                                    <span class={dPm() >= 0 ? 'delta-pos' : 'delta-neg'}>
                                      {formatSigned(dPm(), 1)}
                                    </span>
                                  </Show>
                                </dd>
                              </div>
                              <div class={styles.statRow}>
                                <dt>Turns</dt>
                                <dd class="mono">
                                  {pt().turns.toFixed(1)}
                                  <Show when={isOverridden() && Math.abs(dTurns()) >= 0.1}>
                                    {' '}
                                    <span class="delta-flat">{formatSigned(dTurns(), 1)}</span>
                                  </Show>
                                </dd>
                              </div>
                              <div class={styles.statRow}>
                                <dt>Sample</dt>
                                <dd class="mono">
                                  <Show when={pt().n === 0}>
                                    <span class="low-conf-mark" aria-label="Surrogate prediction">
                                      ◌
                                    </span>{' '}
                                  </Show>
                                  {pt().n > 0 ? `${pt().n} games` : 'predicted'}
                                </dd>
                              </div>
                            </dl>

                            <Show when={pt().n < 16 && props.onRequestGpuTest}>
                              <div class={styles.gpuActionRow}>
                                <Show
                                  when={isQueued()}
                                  fallback={
                                    <button
                                      type="button"
                                      class={`btn ${styles.gpuBtn}`}
                                      disabled={isRequesting()}
                                      onClick={() => props.onRequestGpuTest?.(p, pt().target)}
                                      title="Queue 16 real GPU games for this exact player count & point target (~15–25s)"
                                    >
                                      {isRequesting() ? 'Queueing…' : 'Test on GPU (16g)'}
                                    </button>
                                  }
                                >
                                  <span
                                    class={`mark-tag ${styles.gpuQueued}`}
                                    title="Queued in priority-requests.json — picked up at the start of the next GPU batch (~15–25s)"
                                  >
                                    <i class={styles.gpuPulseDot} aria-hidden="true" />
                                    Queued for GPU ✓
                                  </span>
                                </Show>
                              </div>
                            </Show>
                          </>
                        );
                      }}
                    </Show>
                  </div>
                );
              }}
            </For>
          </div>
        </div>
      </section>
    </Show>
  );
}
