<script lang="ts">
  import type { EChartsCoreOption, ECElementEvent } from 'echarts';
  import EChart from './EChart.svelte';
  import {
    AUDIENCE_LENSES,
    audienceLensValue,
    classifyEligibility,
    type AudienceLensKey,
    type EligibilityFilter,
  } from '$lib/domain/landscape';
  import { isZeroTensionHazard } from '$lib/domain/ruleset';
  import type { JointRecord } from '$lib/domain/schemas';

  interface Props {
    records: readonly JointRecord[];
    frontier: readonly JointRecord[];
    selectedKey: string;
    baselineKey: string | null;
    filter: EligibilityFilter;
    useRawAi?: boolean;
    audienceLens?: AudienceLensKey;
    height?: string;
    onSelect: (key: string) => void;
  }

  let {
    records,
    frontier,
    selectedKey,
    baselineKey,
    filter,
    useRawAi = false,
    audienceLens = 'coalition',
    height = '450px',
    onSelect,
  }: Props = $props();

  const lensMeta = $derived(
    AUDIENCE_LENSES.find((l) => l.key === audienceLens) ?? AUDIENCE_LENSES[0]!,
  );

  const option = $derived.by<EChartsCoreOption>(() => {
    const frontierMap = new Map(frontier.map((r, i) => [r.key, i + 1]));
    const xVal = (r: JointRecord) => (useRawAi ? r.ai.raw : r.ai.eb246);
    const yVal = (r: JointRecord) => audienceLensValue(r, audienceLens);

    const eligibleDots: { value: [number, number, string, number]; itemStyle: { opacity: number } }[] = [];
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

      const elig = classifyEligibility(r, filter);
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
      // Collision-aware label offsets so tightly clustered frontier steps never overlap.
      const angleOrder = [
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
          offset = (angleOrder[(i + 2) % angleOrder.length] ?? [14, -10]) as [number, number];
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
    const yLo = audienceLens === 'negChurn' ? Math.floor((minY - padY) * 2) / 2 : Math.floor((minY - padY) * 5) / 5;
    const yHi = audienceLens === 'negChurn' ? Math.ceil((maxY + padY) * 2) / 2 : Math.ceil((maxY + padY) * 5) / 5;

    const zeroTensionSample = zeroTensionDots.reduce<typeof zeroTensionDots[number] | null>(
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
          const p = params as { value?: unknown[] };
          const key = typeof p.value?.[2] === 'string' ? p.value[2] : null;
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
          return [
            `<div style="max-width:300px;white-space:normal;font-family:Avenir,sans-serif;font-weight:600;margin-bottom:4px;">${rec.label}</div>`,
            `AI EB246 <b>${rec.ai.eb246.toFixed(2)}</b> · raw ${rec.ai.raw.toFixed(2)} · N=${rec.ai.avgN}`,
            `BGG <b>${rec.audience.coalition.toFixed(3)}</b> · Loss ${rec.ai.lossPct.toFixed(1)}% · Teach ${rec.audience.teachMin.toFixed(1)}m`,
            flags.length > 0 ? `<span style="color:#7a4c00;">${flags.join(' · ')}</span>` : '',
          ]
            .filter(Boolean)
            .join('<br/>');
        },
      },
      xAxis: {
        type: 'value',
        name: useRawAi ? 'AI Balance Score (raw)' : 'AI Balance Score (EB246 shrunk)',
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
        name: lensMeta.axisLabel,
        nameLocation: 'end',
        nameGap: 10,
        min: yLo,
        max: yHi,
        interval: audienceLens === 'negChurn' ? 0.5 : 0.2,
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

  const eligibleCount = $derived(
    records.filter((r) => !classifyEligibility(r, filter).excluded).length,
  );
  const excludedCount = $derived(records.length - eligibleCount);

  function handleClick(params: ECElementEvent) {
    const val = params.value as unknown[] | undefined;
    const key = typeof val?.[2] === 'string' ? val[2] : null;
    if (key) onSelect(key);
  }
</script>

<div class="scatter-wrap">
  <EChart
    {option}
    {height}
    ariaLabel="AI Balance Score vs BGG Coalition Rating scatterplot with Pareto step frontier"
    onPointClick={handleClick}
  />
  <div class="legend-strip">
    <span><i class="sw sw-dot"></i> Eligible ({eligibleCount.toLocaleString()})</span>
    <span><i class="sw sw-ghost"></i> Excluded ({excludedCount.toLocaleString()})</span>
    <span><i class="sw sw-tension"></i> Zero-stakes / void-only</span>
    <span><i class="sw sw-frontier"></i> Pareto #{frontier.length}</span>
    <span><i class="sw sw-selected"></i> Selected</span>
    {#if baselineKey}
      <span><i class="sw sw-baseline"></i> Baseline</span>
    {/if}
    <span class="opacity-note">Dot opacity tracks sample N (brighter ≥ 120)</span>
  </div>
</div>

<style>
  .scatter-wrap {
    padding: 8px 12px 10px;
  }

  .legend-strip {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
    padding: 6px 6px 0;
    border-top: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--ink-muted);
  }

  .legend-strip span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .sw {
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }

  .sw-dot {
    background: #6b7370;
    opacity: 0.65;
  }
  .sw-ghost {
    border: 1px solid #bec3c1;
    background: transparent;
  }
  .sw-tension {
    border: 1.2px solid #7a4c00;
    background: #f6efe2;
  }
  .sw-frontier {
    border: 1.6px solid #1a1e1d;
    background: #ffffff;
  }
  .sw-selected {
    background: #1b5e7a;
  }
  .sw-baseline {
    background: #f5ede6;
    border: 1.5px solid #8a4f1f;
    border-radius: 0;
    transform: rotate(45deg);
    width: 7px;
    height: 7px;
  }
  .opacity-note {
    margin-left: auto;
    color: var(--ink-subtle);
  }
</style>
