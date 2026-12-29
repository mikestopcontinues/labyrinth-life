import { createMemo, Show } from 'solid-js';
import type { ECElementEvent, EChartsCoreOption } from 'echarts/core';
import {
  aiMetricValue,
  bggRatingValue,
  classifyConfidence,
  classifyEligibility,
  computeFrontierViewport,
  jointScoreValue,
  type EligibilityFilter,
} from '~/lib/domain/landscape';
import { escapeHtml } from '~/lib/domain/html';
import { formatRulesetLines } from '~/lib/domain/ruleset';
import type { JointRecord } from '~/lib/domain/schemas';
import { formatTargetVector, hasActiveTargetAtBound } from '~/lib/domain/targetOverrides';
import { EChart } from './EChart';
import { LowConfMark } from '~/ui';
import styles from './ParetoScatter.module.css';

export interface ParetoScatterProps {
  records: readonly JointRecord[];
  frontier: readonly JointRecord[];
  selectedKey: string;
  baselineKey: string | null;
  filter: EligibilityFilter;
  height?: string;
  onSelect: (key: string) => void;
}

const FRONTIER_LABEL_OFFSETS: readonly (readonly [number, number])[] = [
  [-12, -16],
  [14, -14],
  [-16, 14],
  [16, 14],
  [0, -18],
  [0, 18],
  [-18, 0],
];

export function ParetoScatter(props: ParetoScatterProps) {
  const recordsByKey = createMemo(() => {
    const map = new Map<string, JointRecord>();
    for (const r of props.records) map.set(r.key, r);
    return map;
  });

  // Only recompute background point clouds when records or eligibility filters change (not on selection clicks).
  const backgroundDots = createMemo(() => {
    const eligibleDots: {
      value: [number, number, string, number];
      itemStyle: { opacity: number };
    }[] = [];
    const ghostDots: { value: [number, number, string, string] }[] = [];

    for (const r of props.records) {
      const x = aiMetricValue(r);
      const y = bggRatingValue(r);
      const elig = classifyEligibility(r, props.filter);
      if (elig.excluded) {
        ghostDots.push({ value: [x, y, r.key, elig.reasons.join('; ')] });
      } else {
        const opacity = r.ai.avgN >= 120 ? 0.5 : r.ai.avgN >= 36 ? 0.36 : 0.22;
        eligibleDots.push({ value: [x, y, r.key, r.ai.avgN], itemStyle: { opacity } });
      }
    }

    return { eligibleDots, ghostDots };
  });

  // Precompute frontier step line, lookup map, and label offsets independently of selectedKey.
  const frontierGeometry = createMemo(() => {
    const frontier = props.frontier;
    const frontierMap = new Map<string, number>();
    const stepCoords: [number, number][] = [];
    const basePoints: {
      readonly key: string;
      readonly value: [number, number, string, number];
      readonly name: string;
      readonly isLowConf: boolean;
      readonly offset: [number, number];
    }[] = [];

    for (let i = 0; i < frontier.length; i++) {
      const r = frontier[i]!;
      const cx = aiMetricValue(r);
      const cy = bggRatingValue(r);
      frontierMap.set(r.key, i + 1);

      let offset: [number, number] = [0, -13];
      if (i > 0) {
        const prev = frontier[i - 1]!;
        const prevX = aiMetricValue(prev);
        const prevY = bggRatingValue(prev);
        stepCoords.push([cx, prevY]);
        const dx = Math.abs(cx - prevX);
        const dy = Math.abs(cy - prevY);
        if (dx < 0.8 && dy < 0.08) {
          const picked = FRONTIER_LABEL_OFFSETS[(i + 2) % FRONTIER_LABEL_OFFSETS.length];
          offset = picked ? [picked[0], picked[1]] : [14, -10];
        } else if (i % 2 === 1 && dy < 0.04) {
          offset = [0, 15];
        }
      }
      stepCoords.push([cx, cy]);

      basePoints.push({
        key: r.key,
        value: [cx, cy, r.key, i + 1],
        name: String(i + 1),
        isLowConf: classifyConfidence(r) !== 'confident',
        offset,
      });
    }

    return { frontierMap, stepCoords, basePoints };
  });

  const option = createMemo<EChartsCoreOption>(() => {
    const records = props.records;
    const frontier = props.frontier;
    const selectedKey = props.selectedKey;
    const baselineKey = props.baselineKey;
    const byKey = recordsByKey();
    const { eligibleDots, ghostDots } = backgroundDots();
    const { frontierMap, stepCoords, basePoints } = frontierGeometry();

    const selectedRec = byKey.get(selectedKey) ?? null;
    const baselineRec = baselineKey ? (byKey.get(baselineKey) ?? null) : null;
    const selectedPt = selectedRec
      ? {
          value: [
            aiMetricValue(selectedRec),
            bggRatingValue(selectedRec),
            selectedRec.key,
            selectedRec.ai.avgN,
          ] as [number, number, string, number],
        }
      : null;
    const baselinePt = baselineRec
      ? {
          value: [
            aiMetricValue(baselineRec),
            bggRatingValue(baselineRec),
            baselineRec.key,
            baselineRec.ai.avgN,
          ] as [number, number, string, number],
        }
      : null;

    const viewport = computeFrontierViewport({
      frontier,
      fallbackRecords: records,
      selected: selectedRec,
      baseline: baselineRec,
    });

    const frontierPts = basePoints.map((pt) => {
      const isSel = pt.key === selectedKey;
      return {
        value: pt.value,
        name: pt.name,
        symbolSize: isSel ? 17 : 12,
        itemStyle: isSel
          ? {
              color: '#1b5e7a',
              borderColor: pt.isLowConf ? '#e02424' : '#ffffff',
              borderWidth: 2,
            }
          : pt.isLowConf
            ? {
                color: '#ffffff',
                borderColor: '#e02424',
                borderWidth: 1.8,
                borderType: 'dashed',
              }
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
              offset: pt.offset,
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

    const { xLo, xHi, xStep, yLo, yHi, yStep } = viewport;
    const yDecimals = yStep < 0.1 ? 2 : 1;

    return {
      animation: false,
      backgroundColor: 'transparent',
      grid: { left: 56, right: 26, top: 24, bottom: 48 },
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
          const lowConf = classifyConfidence(rec) !== 'confident';
          if (fIdx) flags.push(`Top Trade-Off #${fIdx}`);
          if (!rec.coherent) flags.push('invalid combo');
          if (!rec.okAll) flags.push('failed check');
          const tOpt = rec.bayes?.targetOpt;
          const lines = formatRulesetLines(rec.axes);
          const turnLine = lines.turn.map((t) => t.text).join(' · ');
          const hzLine = lines.hazardsVoid.map((t) => t.text).join(' · ');
          const powLine = lines.powersEndgame.map((t) => t.text).join(' · ');
          const cqrBgg = bggRatingValue(rec);
          return [
            `<div style="max-width:320px;white-space:normal;font-family:Avenir,sans-serif;margin-bottom:5px;line-height:1.35;">`,
            `<div style="font-weight:600;color:#1a1e1d;">${escapeHtml(turnLine)}</div>`,
            `<div style="font-size:10.5px;color:#5a605e;">${escapeHtml(hzLine)}</div>`,
            `<div style="font-size:10.5px;color:#5a605e;">${escapeHtml(powLine)}</div>`,
            `</div>`,
            tOpt
              ? `Targets (2P–5P) <b>${escapeHtml(formatTargetVector(tOpt.optimal))}</b>${hasActiveTargetAtBound(tOpt) ? ' <span style="color:#7a4c00;">· bound hit</span>' : ''}`
              : '',
            `AI (2P–5P) <b>${aiMetricValue(rec).toFixed(2)}</b> · Combined <b>${jointScoreValue(rec).toFixed(2)}</b> · ${lowConf ? '<span style="color:#e02424;font-weight:700;">◌</span> ' : ''}${rec.ai.avgN} games`,
            rec.audience.cqr80 !== undefined
              ? `BGG <b>${cqrBgg.toFixed(3)}</b> · 80% [${rec.audience.cqr80[0].toFixed(2)}, ${rec.audience.cqr80[1].toFixed(2)}]`
              : `BGG <b>${cqrBgg.toFixed(3)}</b>`,
            `Setbacks ${rec.ai.lossPct.toFixed(1)}% · Teach ${rec.audience.teachMin.toFixed(1)}m`,
            flags.length > 0
              ? `<span style="color:#7a4c00;">${escapeHtml(flags.join(' · '))}</span>`
              : '',
          ]
            .filter(Boolean)
            .join('<br/>');
        },
      },
      xAxis: {
        type: 'value',
        name: 'AI Score (2P–5P)',
        nameLocation: 'middle',
        nameGap: 30,
        min: xLo,
        max: xHi,
        interval: xStep,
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
        name: 'BGG Rating',
        nameLocation: 'end',
        nameGap: 10,
        min: yLo,
        max: yHi,
        interval: yStep,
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
          formatter: (val: number) => val.toFixed(yDecimals),
        },
      },
      series: [
        {
          name: 'Excluded',
          type: 'scatter',
          clip: true,
          symbolSize: 5,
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
          clip: true,
          symbolSize: 6,
          data: eligibleDots,
          itemStyle: { color: '#6b7370' },
          z: 2,
        },
        {
          name: 'Frontier step',
          type: 'line',
          clip: true,
          data: stepCoords,
          symbol: 'none',
          silent: true,
          lineStyle: { color: '#1a1e1d', width: 1.8 },
          z: 4,
        },
        {
          name: 'Top trade-offs',
          type: 'scatter',
          clip: true,
          data: frontierPts,
          emphasis: { scale: 1.3 },
          z: 6,
        },
        ...(baselinePt
          ? [
              {
                name: 'Baseline',
                type: 'scatter',
                clip: true,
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
                clip: true,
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
        ariaLabel="AI Score vs BGG Rating scatterplot"
        onPointClick={handleClick}
      />
      <div class={styles.legendStrip}>
        <span>
          <i class={`${styles.sw} ${styles.swDot}`} /> Passing
        </span>
        <span>
          <i class={`${styles.sw} ${styles.swGhost}`} /> Filtered
        </span>
        <span>
          <i class={`${styles.sw} ${styles.swFrontier}`} /> Top trade-off
        </span>
        <span>
          <i class={`${styles.sw} ${styles.swSelected}`} /> Selected
        </span>
        <Show when={props.baselineKey}>
          <span>
            <i class={`${styles.sw} ${styles.swBaseline}`} /> Baseline
          </span>
        </Show>
        <span>
          <LowConfMark /> Low confidence
        </span>
      </div>
    </div>
  );
}
