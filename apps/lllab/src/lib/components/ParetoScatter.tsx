import { createMemo, Show } from 'solid-js';
import type { ECElementEvent, EChartsCoreOption } from 'echarts/core';
import {
  aiMetricValue,
  AUDIENCE_LENSES,
  audienceLensValue,
  classifyEligibility,
  hasFull5PlayerCounts,
  type AiMetricMode,
  type AudienceLensKey,
  type EligibilityFilter,
} from '~/lib/domain/landscape';
import { isZeroTensionHazard } from '~/lib/domain/ruleset';
import type { JointRecord } from '~/lib/domain/schemas';
import { EChart } from './EChart';
import styles from './ParetoScatter.module.css';

export interface ParetoScatterProps {
  records: readonly JointRecord[];
  frontier: readonly JointRecord[];
  selectedKey: string;
  baselineKey: string | null;
  filter: EligibilityFilter;
  aiMode?: AiMetricMode;
  audienceLens?: AudienceLensKey;
  height?: string;
  onSelect: (key: string) => void;
}

export function ParetoScatter(props: ParetoScatterProps) {
  const audienceLens = () => props.audienceLens ?? 'coalition';
  const aiMode = (): AiMetricMode => props.aiMode ?? 'eb246';

  const lensMeta = createMemo(
    () => AUDIENCE_LENSES.find((l) => l.key === audienceLens()) ?? AUDIENCE_LENSES[0]!,
  );

  const option = createMemo<EChartsCoreOption>(() => {
    const records = props.records;
    const frontier = props.frontier;
    const selectedKey = props.selectedKey;
    const baselineKey = props.baselineKey;
    const lens = audienceLens();
    const mode = aiMode();

    const frontierMap = new Map(frontier.map((r, i) => [r.key, i + 1]));
    const xVal = (r: JointRecord) => aiMetricValue(r, mode);
    const yVal = (r: JointRecord) => audienceLensValue(r, lens);

    const eligibleDots: {
      value: [number, number, string, number];
      itemStyle: { opacity: number };
    }[] = [];
    const zeroTensionDots: { value: [number, number, string, number] }[] = [];
    const ghostDots: { value: [number, number, string, string] }[] = [];
    let selectedPt: { value: [number, number, string, number] } | null = null;
    let baselinePt: { value: [number, number, string, number] } | null = null;

    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;

    for (const r of records) {
      const x = xVal(r);
      const y = yVal(r);
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;

      if (r.key === selectedKey) {
        selectedPt = { value: [x, y, r.key, r.ai.avgN] };
      }
      if (baselineKey && r.key === baselineKey) {
        baselinePt = { value: [x, y, r.key, r.ai.avgN] };
      }

      const elig = classifyEligibility(r, props.filter);
      if (elig.excluded) {
        ghostDots.push({ value: [x, y, r.key, elig.reasons.join('; ')] });
      } else if (isZeroTensionHazard(r.axes.hazards)) {
        zeroTensionDots.push({ value: [x, y, r.key, r.ai.avgN] });
      } else {
        const opacity = r.ai.avgN >= 120 ? 0.38 : r.ai.avgN >= 36 ? 0.25 : 0.14;
        eligibleDots.push({ value: [x, y, r.key, r.ai.avgN], itemStyle: { opacity } });
      }
    }

    const byKey = new Map(records.map((r) => [r.key, r]));
    const frontierPts = frontier.map((r, i) => {
      const isSel = r.key === selectedKey;
      const angleOrder: readonly [number, number][] = [
        [0, -14],
        [-12, -12],
        [0, 15],
        [12, -12],
        [-14, 2],
        [14, 2],
        [14, 12],
      ];
      let offset: [number, number] = [0, -13];
      if (i > 0) {
        const prev = frontier[i - 1]!;
        const dx = Math.abs(xVal(r) - xVal(prev));
        const dy = Math.abs(yVal(r) - yVal(prev));
        if (dx < 0.8 && dy < 0.08) {
          const picked = angleOrder[(i + 2) % angleOrder.length];
          offset = picked ? [picked[0], picked[1]] : [14, -10];
        } else if (i % 2 === 1 && dy < 0.04) {
          offset = [0, 15];
        }
      }
      return {
        value: [xVal(r), yVal(r), r.key, i + 1],
        name: String(i + 1),
        symbolSize: isSel ? 17 : 12,
        itemStyle: isSel
          ? { color: '#1b5e7a', borderColor: '#ffffff', borderWidth: 2 }
          : { color: '#ffffff', borderColor: '#1a1e1d', borderWidth: 1.6 },
        label: isSel
          ? {
              show: true,
              position: 'inside',
              formatter: '{b}',
              fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
              fontSize: 9.5,
              fontWeight: 700,
              color: '#ffffff',
            }
          : {
              show: true,
              position: 'top',
              offset,
              formatter: '{b}',
              fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
              fontSize: 9.5,
              fontWeight: 700,
              color: '#1a1e1d',
              backgroundColor: 'rgba(255,255,255,0.86)',
              padding: [0, 2],
            },
      };
    });

    const stepCoords: [number, number][] = [];
    for (let i = 0; i < frontier.length; i++) {
      const cur = frontier[i]!;
      const cx = xVal(cur);
      const cy = yVal(cur);
      if (i > 0) {
        const prev = frontier[i - 1]!;
        stepCoords.push([cx, yVal(prev)]);
      }
      stepCoords.push([cx, cy]);
    }

    const padX = Math.max(1.2, (maxX - minX) * 0.04);
    const xLo = Math.max(40, Math.floor((minX - padX) / 2) * 2);
    const xHi = Math.min(94, Math.ceil((maxX + padX) / 2) * 2);
    const padY = Math.max(0.06, (maxY - minY) * 0.08);
    const yLo =
      lens === 'negChurn' ? Math.floor((minY - padY) * 2) / 2 : Math.floor((minY - padY) * 5) / 5;
    const yHi =
      lens === 'negChurn' ? Math.ceil((maxY + padY) * 2) / 2 : Math.ceil((maxY + padY) * 5) / 5;

    const zeroTensionSample = zeroTensionDots.reduce<(typeof zeroTensionDots)[number] | null>(
      (best, cur) => (!best || cur.value[1] > best.value[1] ? cur : best),
      null,
    );

    return {
      animation: false,
      backgroundColor: 'transparent',
      grid: { left: 54, right: 26, top: 24, bottom: 48 },
      tooltip: {
        trigger: 'item',
        confine: true,
        backgroundColor: '#ffffff',
        borderColor: '#1a1e1d',
        borderWidth: 1,
        borderRadius: 2,
        padding: [8, 10],
        textStyle: {
          color: '#1a1e1d',
          fontSize: 11.5,
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
        },
        formatter: (params: unknown) => {
          const val =
            params !== null &&
            typeof params === 'object' &&
            'value' in params &&
            Array.isArray(params.value)
              ? params.value
              : null;
          const key = typeof val?.[2] === 'string' ? val[2] : null;
          if (!key) return '';
          const rec = byKey.get(key);
          if (!rec) return '';
          const fIdx = frontierMap.get(key);
          const flags: string[] = [];
          if (fIdx) flags.push(`Pareto #${fIdx}`);
          if (!rec.coherent) flags.push('incoherent');
          if (!rec.okAll) flags.push('gate fail');
          if (isZeroTensionHazard(rec.axes.hazards)) flags.push('no tension floor');
          if (rec.ai.avgN <= 36) flags.push('unconfirmed N');
          const has5p = hasFull5PlayerCounts(rec);
          return [
            `<div style="max-width:300px;white-space:normal;font-family:Avenir,sans-serif;font-weight:600;margin-bottom:4px;">${rec.label}</div>`,
            `AI EB246 <b>${rec.ai.eb246.toFixed(2)}</b> · raw ${rec.ai.raw.toFixed(2)} · N=${rec.ai.avgN}`,
            has5p
              ? `2P–6P EB5 <b>${rec.ai.eb5!.toFixed(2)}</b> · Joint5_EB <b>${(rec.jointScore5p ?? rec.jointScore).toFixed(2)}</b>`
              : '',
            `BGG <b>${rec.audience.coalition.toFixed(3)}</b> · Loss ${rec.ai.lossPct.toFixed(1)}% · Teach ${rec.audience.teachMin.toFixed(1)}m`,
            flags.length > 0 ? `<span style="color:#7a4c00;">${flags.join(' · ')}</span>` : '',
          ]
            .filter(Boolean)
            .join('<br/>');
        },
      },
      xAxis: {
        type: 'value',
        name:
          mode === 'raw'
            ? 'AI Balance Score (raw)'
            : mode === 'eb5'
              ? 'AI Balance Score (EB5 · 2P–6P shrunk)'
              : 'AI Balance Score (EB246 shrunk)',
        nameLocation: 'middle',
        nameGap: 30,
        min: xLo,
        max: xHi,
        interval: xHi - xLo > 14 ? 4 : 2,
        nameTextStyle: {
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          fontSize: 10.5,
          color: '#5a605e',
        },
        axisLine: { lineStyle: { color: '#bec3c1' } },
        axisTick: { lineStyle: { color: '#bec3c1' } },
        splitLine: { lineStyle: { color: '#ecefed', width: 1 } },
        axisLabel: {
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          fontSize: 10.5,
          color: '#5a605e',
        },
      },
      yAxis: {
        type: 'value',
        name: lensMeta().axisLabel,
        nameLocation: 'end',
        nameGap: 10,
        min: yLo,
        max: yHi,
        interval: lens === 'negChurn' ? 0.5 : 0.2,
        nameTextStyle: {
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          fontSize: 10.5,
          color: '#5a605e',
          align: 'left',
        },
        axisLine: { lineStyle: { color: '#bec3c1' } },
        splitLine: { lineStyle: { color: '#ecefed', width: 1 } },
        axisLabel: {
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          fontSize: 10.5,
          color: '#5a605e',
          formatter: (v: number) => v.toFixed(1),
        },
      },
      series: [
        {
          name: 'Excluded',
          type: 'scatter',
          symbolSize: 4,
          data: ghostDots,
          itemStyle: {
            color: 'transparent',
            borderColor: '#cfd4d2',
            borderWidth: 1,
          },
          z: 1,
        },
        {
          name: 'Eligible',
          type: 'scatter',
          symbolSize: 5,
          data: eligibleDots,
          itemStyle: { color: '#6b7370' },
          z: 2,
        },
        {
          name: 'No tension floor',
          type: 'scatter',
          symbolSize: 6.5,
          data: zeroTensionDots,
          itemStyle: {
            color: '#f6efe2',
            borderColor: '#7a4c00',
            borderWidth: 1.2,
          },
          markPoint: zeroTensionSample
            ? {
                symbol: 'none',
                silent: true,
                data: [
                  {
                    coord: [zeroTensionSample.value[0], zeroTensionSample.value[1]],
                    label: {
                      show: true,
                      formatter: 'no tension floor (hollow)',
                      position: 'top',
                      distance: 8,
                      fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
                      fontSize: 9.5,
                      color: '#7a4c00',
                    },
                  },
                ],
              }
            : undefined,
          z: 3,
        },
        {
          name: 'Frontier step',
          type: 'line',
          data: stepCoords,
          symbol: 'none',
          silent: true,
          lineStyle: { color: '#1a1e1d', width: 1.5 },
          z: 4,
        },
        {
          name: 'Pareto frontier',
          type: 'scatter',
          data: frontierPts,
          emphasis: { scale: 1.3 },
          z: 6,
        },
        ...(baselinePt
          ? [
              {
                name: 'Baseline',
                type: 'scatter',
                symbol: 'diamond',
                symbolSize: 13,
                data: [baselinePt],
                itemStyle: {
                  color: '#f5ede6',
                  borderColor: '#8a4f1f',
                  borderWidth: 2,
                },
                z: 5,
              },
            ]
          : []),
        ...(selectedPt && !frontierMap.has(selectedKey)
          ? [
              {
                name: 'Selected',
                type: 'scatter',
                symbolSize: 14,
                data: [selectedPt],
                itemStyle: {
                  color: '#1b5e7a',
                  borderColor: '#ffffff',
                  borderWidth: 2,
                },
                z: 7,
              },
            ]
          : []),
      ],
    };
  });

  const eligibleCount = createMemo(
    () => props.records.filter((r) => !classifyEligibility(r, props.filter).excluded).length,
  );
  const excludedCount = createMemo(() => props.records.length - eligibleCount());

  function handleClick(params: ECElementEvent) {
    const val = Array.isArray(params.value) ? params.value : null;
    const key = typeof val?.[2] === 'string' ? val[2] : null;
    if (key) props.onSelect(key);
  }

  return (
    <div class={styles.scatterWrap}>
      <EChart
        option={option()}
        height={props.height ?? '450px'}
        ariaLabel="AI Balance Score vs BGG Coalition Rating scatterplot with Pareto step frontier"
        onPointClick={handleClick}
      />
      <div class={styles.legendStrip}>
        <span>
          <i class={`${styles.sw} ${styles.swDot}`} /> Eligible ({eligibleCount().toLocaleString()})
        </span>
        <span>
          <i class={`${styles.sw} ${styles.swGhost}`} /> Excluded (
          {excludedCount().toLocaleString()})
        </span>
        <span>
          <i class={`${styles.sw} ${styles.swTension}`} /> Zero-stakes / void-only
        </span>
        <span>
          <i class={`${styles.sw} ${styles.swFrontier}`} /> Pareto #{props.frontier.length}
        </span>
        <span>
          <i class={`${styles.sw} ${styles.swSelected}`} /> Selected
        </span>
        <Show when={props.baselineKey}>
          <span>
            <i class={`${styles.sw} ${styles.swBaseline}`} /> Baseline
          </span>
        </Show>
        <span class={styles.opacityNote}>Dot opacity tracks sample N (brighter ≥ 120)</span>
      </div>
    </div>
  );
}
