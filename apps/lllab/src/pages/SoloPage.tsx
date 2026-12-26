import { useSearchParams } from '@solidjs/router';
import type { ECElementEvent, EChartsCoreOption } from 'echarts/core';
import { createDeferred, createMemo, createSignal, For, Show } from 'solid-js';
import * as v from 'valibot';
import { cx } from '~/lib/client/cx';
import { getSoloQuery } from '~/lib/client/queries';
import { EChart } from '~/lib/components/EChart';
import { SoloRulesModeCard } from '~/lib/components/SoloRulesModeCard';
import {
  computeSoloParetoFrontier,
  formatSoloModeMetric,
  formatSoloVariantLabel,
  getOracleEvalTier,
  getPrimaryEvalTier,
  humanAblationKind,
  humanDefeatReason,
  humanModeMetricKey,
  humanSoloArchetype,
  humanSoloTier,
  isSoloOracleTier,
  mapAblationSummariesByConfig,
  mapControlsByArchetype,
  pickArchetypeChampions,
  SOLO_COHORT_ORDER,
  SOLO_DATASET_META,
  SOLO_PILLARS,
  SOLO_POWER_ORDER,
  SOLO_SHARED_BOX_COHORTS,
  SoloDatasetKeySchema,
  type SoloDatasetKey,
} from '~/lib/domain/solo';
import { POWER_HUES } from '~/lib/domain/ruleset';
import { paths } from '~/router';
import {
  Badge,
  Button,
  Cluster,
  DataTable,
  DefinitionGrid,
  DefinitionItem,
  EmptyState,
  FilterBar,
  PageHeader,
  PageShell,
  Plate,
  PlateBody,
  PlateHeader,
  PowerSwatch,
  Select,
  TableScroll,
} from '~/ui';
import styles from './SoloPage.module.css';

function pct(val: number): string {
  return `${(val * 100).toFixed(0)}%`;
}

function pct1(val: number): string {
  return `${(val * 100).toFixed(1)}%`;
}

function signed1(val: number): string {
  return `${val >= 0 ? '+' : '−'}${Math.abs(val).toFixed(1)}`;
}

function signed2(val: number): string {
  return `${val >= 0 ? '+' : '−'}${Math.abs(val).toFixed(2)}`;
}

function signedPct1(val: number): string {
  return `${val >= 0 ? '+' : '−'}${Math.abs(val * 100).toFixed(1)}%`;
}

export default function SoloPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.rules.solo);
  const requestedDb = createMemo<SoloDatasetKey | null>(() => searchParams.db ?? null);
  const data = createDeferred(() => getSoloQuery(requestedDb()));

  const [hideControls, setHideControls] = createSignal(false);

  const archetypeFilter = createMemo(() => searchParams.archetype ?? 'all');

  const archetypes = createMemo(() => {
    const seen = new Set<string>();
    for (const c of data().configs) seen.add(c.archetype);
    return [...seen].toSorted((a, b) => humanSoloArchetype(a).localeCompare(humanSoloArchetype(b)));
  });

  const champions = createMemo(() => pickArchetypeChampions(data().configs));
  const controlsByArchetype = createMemo(() => mapControlsByArchetype(data().configs));
  const ablationByConfig = createMemo(() => mapAblationSummariesByConfig(data().ablations));
  const hasControls = createMemo(() => controlsByArchetype().size > 0);
  const hasAblations = createMemo(() => data().ablations.length > 0);
  const hasAudienceOverlay = createMemo(() => Object.keys(data().audienceByArchetype).length > 0);

  const filteredConfigs = createMemo(() => {
    const arch = archetypeFilter();
    const noCtrl = hideControls();
    return data().configs.filter((c) => {
      if (arch !== 'all' && c.archetype !== arch) return false;
      if (noCtrl && c.isControl) return false;
      return true;
    });
  });

  const selectedConfig = createMemo(() => {
    const id = searchParams.config;
    const all = data().configs;
    if (id) {
      const hit = all.find((c) => c.configId === id);
      if (hit) return hit;
    }
    return filteredConfigs()[0] ?? all[0] ?? null;
  });

  const hasOracleTier = createMemo(() =>
    data().configs.some((c) => c.tiers.some((t) => isSoloOracleTier(t.agentTier))),
  );

  const oracleTierColLabel = createMemo(() => {
    for (const c of data().configs) {
      const orc = getOracleEvalTier(c.tiers);
      if (orc) return humanSoloTier(orc.agentTier);
    }
    return 'Oracle';
  });

  const hasStallRotary = createMemo(() =>
    data().configs.some((c) => c.tiers.some((t) => t.stallRotaryRate !== null)),
  );

  const maxTierCount = createMemo(() =>
    data().configs.reduce((acc, c) => Math.max(acc, c.tiers.length), 0),
  );

  const primaryTierColLabel = createMemo(() => {
    const sample = data().configs.find((c) => c.tiers.length > 0);
    const tier = sample ? getPrimaryEvalTier(sample.tiers) : null;
    return tier ? `${humanSoloTier(tier.agentTier)}%` : 'Win%';
  });

  const selectedAblations = createMemo(() => {
    const sel = selectedConfig();
    if (!sel) return [];
    return data()
      .ablations.filter((a) => a.baseConfigId === sel.configId)
      .toSorted(
        (a, b) =>
          Math.abs(b.winRateDelta) - Math.abs(a.winRateDelta) ||
          b.policyJsd - a.policyJsd ||
          a.ablationKind.localeCompare(b.ablationKind),
      );
  });

  const selectedControl = createMemo(() => {
    const sel = selectedConfig();
    if (!sel || sel.isControl) return null;
    return controlsByArchetype().get(sel.archetype) ?? null;
  });

  const selectedAudience = createMemo(() => {
    const sel = selectedConfig();
    if (!sel) return null;
    return data().audienceByVariant[sel.label] ?? data().audienceByArchetype[sel.archetype] ?? null;
  });

  const configIdByLabel = createMemo(() => {
    const map = new Map<string, string>();
    for (const c of data().configs) map.set(c.label, c.configId);
    return map;
  });

  const selectedArchetypeFinalistId = createMemo(() => {
    const sel = selectedConfig();
    const cal = data().audienceCalibration;
    if (!sel || !cal) return null;
    const fin = cal.finalists.find((f) => f.archetype === sel.archetype);
    if (!fin || fin.engineLabel === sel.label) return null;
    return configIdByLabel().get(fin.engineLabel) ?? null;
  });

  const selectedOracleTier = createMemo(() => {
    const sel = selectedConfig();
    return sel ? getOracleEvalTier(sel.tiers) : null;
  });

  const selectedArchetypeConfigs = createMemo(() => {
    const sel = selectedConfig();
    if (!sel) return [];
    return data().configs.filter((c) => c.archetype === sel.archetype);
  });

  const selectedPareto = createMemo(() =>
    computeSoloParetoFrontier(
      selectedArchetypeConfigs(),
      data().audienceByVariant,
      data().audienceStudyLabel,
    ),
  );

  const bggShortLabel = createMemo(() =>
    data().audienceStudyLabel === 'SoloCQR v3' ? 'BGG v3' : 'BGG v2',
  );

  const selectedConvergence = createMemo(() => {
    const sel = selectedConfig();
    if (!sel) return [];
    return data().convergenceByArchetype[sel.archetype] ?? [];
  });

  const selectedRulesMode = createMemo(() => {
    const sel = selectedConfig();
    const report = data().rulesReport;
    if (!sel || !report) return null;
    return report.modes.find((m) => m.archetype === sel.archetype) ?? null;
  });

  const paretoChartOption = createMemo<EChartsCoreOption>(() => {
    const pareto = selectedPareto();
    const selId = selectedConfig()?.configId ?? '';
    const pts = pareto.points;
    const xs = pts.map((p) => p.x);
    const ys = pts.map((p) => p.y);
    const xMinRaw = xs.length > 0 ? Math.min(...xs) : 60;
    const xMaxRaw = xs.length > 0 ? Math.max(...xs) : 90;
    const xPad = Math.max(1.5, (xMaxRaw - xMinRaw) * 0.14);
    const yMinRaw = ys.length > 0 ? Math.min(...ys) : pareto.yMode === 'bgg' ? 7 : 0;
    const yMaxRaw = ys.length > 0 ? Math.max(...ys) : pareto.yMode === 'bgg' ? 8 : 100;
    const yPad =
      pareto.yMode === 'bgg'
        ? Math.max(0.06, (yMaxRaw - yMinRaw) * 0.22)
        : Math.max(4, (yMaxRaw - yMinRaw) * 0.18);

    const toDatum = (p: (typeof pts)[number]) => ({
      value: [p.x, p.y],
      configId: p.configId,
      shortLabel: p.shortLabel,
      isPareto: p.isPareto,
      isControl: p.isControl,
      symbolSize: p.configId === selId ? 14 : p.isPareto ? 11 : 9,
      itemStyle: p.configId === selId ? { borderColor: '#1a1e1d', borderWidth: 2.2 } : undefined,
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
          const yFmt = pareto.yMode === 'bgg' ? yVal.toFixed(3) : `${yVal.toFixed(1)}%`;
          return `<strong>${String(item.shortLabel)}</strong><br/>${tag}<br/>SoloScore: ${xVal.toFixed(2)}<br/>${pareto.yLabel}: ${yFmt}`;
        },
      },
      xAxis: {
        type: 'value',
        name: 'SoloScore',
        nameLocation: 'middle',
        nameGap: 24,
        nameTextStyle: { color: '#5a605e', fontSize: 10.5 },
        min: Number((xMinRaw - xPad).toFixed(1)),
        max: Number((xMaxRaw + xPad).toFixed(1)),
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
        min:
          pareto.yMode === 'bgg'
            ? Number((yMinRaw - yPad).toFixed(2))
            : Math.max(0, Math.floor((yMinRaw - yPad) / 5) * 5),
        max:
          pareto.yMode === 'bgg'
            ? Number((yMaxRaw + yPad).toFixed(2))
            : Math.min(100, Math.ceil((yMaxRaw + yPad) / 5) * 5),
        axisLine: { show: false },
        splitLine: { lineStyle: { color: '#ecefed' } },
        axisLabel: {
          color: '#5a605e',
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          fontSize: 10.5,
          formatter: (val: number) => (pareto.yMode === 'bgg' ? val.toFixed(2) : `${val}%`),
        },
      },
      series: [
        ...(frontierCoords.length >= 2
          ? [
              {
                name: 'Frontier',
                type: 'line',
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
          data: paretoData,
          itemStyle: { color: '#1b5e7a' },
          cursor: 'pointer',
          z: 4,
        },
        {
          name: 'Dominated',
          type: 'scatter',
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
  });

  const convergenceChartOption = createMemo<EChartsCoreOption>(() => {
    const pts = selectedConvergence();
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
              ? `<br/>Best ${bggShortLabel()}: <strong>${pt.bestBgg.toFixed(3)}</strong>`
              : '';
          const vlapLine =
            pt.victoryLapFrac !== null
              ? `<br/>Victory Lap: ${(pt.victoryLapFrac * 100).toFixed(1)}%`
              : '';
          const winLine =
            pt.primaryWinRate !== null
              ? `<br/>Primary Win: ${(pt.primaryWinRate * 100).toFixed(0)}%`
              : '';
          return `<strong>${pt.waveLabel}</strong> (${pt.evalFamily === 'neural' ? 'Neural' : 'CPU'}, N=${pt.gamesPerTier}, ${pt.configCount} cfgs)<br/>Best: ${formatSoloVariantLabel(pt.bestConfigLabel)}<br/>SoloScore: <strong>${pt.bestTotal.toFixed(2)}</strong>${bggLine}<br/>SK ${pt.sk.toFixed(1)} · MN ${pt.mn.toFixed(1)} · TN ${pt.tn.toFixed(1)}${winLine}${vlapLine}`;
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
                name: `Best ${bggShortLabel()}`,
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
  });

  function handleParetoPointClick(params: ECElementEvent) {
    const datum = params.data;
    if (
      typeof datum === 'object' &&
      datum !== null &&
      'configId' in datum &&
      typeof datum.configId === 'string'
    ) {
      selectConfig(datum.configId);
    }
  }

  const skillChartOption = createMemo<EChartsCoreOption>(() => {
    const sel = selectedConfig();
    const ctrl = selectedControl();
    const oracle = selectedOracleTier();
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
  });

  function selectConfig(configId: string) {
    setSearchParams({ config: configId }, { replace: false, scroll: false });
  }

  return (
    <PageShell>
      <PageHeader
        title="Solo (1P)"
        actions={
          <Show when={data().availableDatasets.length > 1}>
            <Select
              id="solo-dataset-select"
              name="soloDataset"
              aria-label="Solo sweep dataset"
              value={data().dataset}
              onChange={(e) => {
                const parsed = v.safeParse(SoloDatasetKeySchema, e.currentTarget.value);
                if (parsed.success) {
                  setSearchParams(
                    {
                      db: parsed.output === data().availableDatasets[0] ? undefined : parsed.output,
                      config: undefined,
                    },
                    { replace: true, scroll: false },
                  );
                }
              }}
            >
              <For each={data().availableDatasets} keyed={(k) => k}>
                {(k) => (
                  <option value={k()}>
                    {data().datasetLabels[k()] ?? SOLO_DATASET_META[k()].label}
                  </option>
                )}
              </For>
            </Select>
          </Show>
        }
      />

      <Show
        when={data().ready && selectedConfig()}
        fallback={
          <EmptyState
            eyebrow="Solo telemetry unavailable"
            title="No 1P Solo sweep database found"
            description={
              <>
                Expected <code>solo-phase1.sqlite</code> or <code>solo-sweep.sqlite</code> in{' '}
                <code>LLLAB_SOLO_DATA_DIR</code>.
              </>
            }
          />
        }
      >
        {(sel) => {
          const primaryTier = createMemo(() => getPrimaryEvalTier(sel().tiers));
          const defeatEntries = createMemo(() => {
            const tier = primaryTier();
            if (!tier) return [];
            return Object.entries(tier.defeatReasons).toSorted((a, b) => b[1] - a[1]);
          });
          const modeMetricEntries = createMemo(() => {
            const tier = primaryTier();
            if (!tier) return [];
            return Object.entries(tier.modeMetrics).toSorted((a, b) => a[0].localeCompare(b[0]));
          });
          const powerPickEntries = createMemo(() => {
            const tier = primaryTier();
            if (!tier || tier.powerOffered.length < 16 || tier.powerPicked.length < 16) return [];
            return SOLO_POWER_ORDER.map((power, i) => {
              const offered = tier.powerOffered[i] ?? 0;
              const picked = tier.powerPicked[i] ?? 0;
              return {
                power,
                offered,
                picked,
                rate: offered > 0 ? picked / offered : 0,
              };
            });
          });

          return (
            <>
              <FilterBar
                aria-label="Solo filters"
                meta={
                  <>
                    {filteredConfigs().length} configs · {archetypes().length} archetypes ·{' '}
                    {maxTierCount()} tiers
                    <Show
                      when={
                        data().run && data().run!.host && data().run!.host !== 'unknown'
                          ? data().run!.host
                          : null
                      }
                    >
                      {(host) => <> · {host()}</>}
                    </Show>
                  </>
                }
              >
                <Select
                  id="solo-archetype-filter"
                  name="soloArchetype"
                  aria-label="Filter by archetype"
                  value={archetypeFilter()}
                  onChange={(e) => {
                    const next = e.currentTarget.value;
                    setSearchParams(
                      { archetype: next === 'all' ? undefined : next },
                      { replace: true, scroll: false },
                    );
                  }}
                >
                  <option value="all">All archetypes ({archetypes().length})</option>
                  <For each={archetypes()} keyed={(a) => a}>
                    {(a) => <option value={a()}>{humanSoloArchetype(a())}</option>}
                  </For>
                </Select>

                <Button
                  active={hideControls()}
                  aria-pressed={hideControls() ? 'true' : 'false'}
                  onClick={() => setHideControls((prev) => !prev)}
                >
                  Hide controls
                </Button>
              </FilterBar>

              <Plate>
                <PlateHeader number="#01" title="Archetype Champions" />
                <TableScroll>
                  <DataTable interactive>
                    <thead>
                      <tr>
                        <th>Archetype</th>
                        <th>Champion</th>
                        <th class="num">SoloScore</th>
                        <Show when={hasControls()}>
                          <th class="num" title="Champion SoloScore minus strip91 control">
                            vs Ctrl
                          </th>
                        </Show>
                        <Show when={hasAudienceOverlay()}>
                          <th
                            class="num"
                            title={
                              data().audienceStudyLabel
                                ? `${data().audienceStudyLabel} 1P BGG forecast`
                                : '1P BGG forecast'
                            }
                          >
                            1P BGG
                          </th>
                          <th
                            class="num"
                            title={
                              data().audienceStudyLabel
                                ? `${data().audienceStudyLabel} 1P Recommended+ share`
                                : '1P Recommended+ share'
                            }
                          >
                            1P Ok
                          </th>
                        </Show>
                        <th class="num" title="Skill (25%)">
                          SK
                        </th>
                        <th class="num" title="Deck Reuse (20%)">
                          DR
                        </th>
                        <th class="num" title="Tension (20%)">
                          TN
                        </th>
                        <th class="num" title="Anti-Exploit (15%)">
                          AE
                        </th>
                        <th class="num" title="Spatial Flow (10%)">
                          SF
                        </th>
                        <th class="num" title="Meaningfulness (10%)">
                          MN
                        </th>
                        <th class="num">{primaryTierColLabel()}</th>
                        <Show when={hasAblations()}>
                          <th
                            class="num"
                            title="Largest paired ablation win-rate shift (base Win% minus ablated Win%; hover cell for all ablations)"
                          >
                            Abl ΔWin
                          </th>
                        </Show>
                        <Show when={hasOracleTier()}>
                          <th class="num" title="Matched-budget omniscient Oracle ceiling win rate">
                            {oracleTierColLabel()}
                          </th>
                        </Show>
                        <th class="num">Turns</th>
                        <th class="num" title="Single-hex rotary turn rate">
                          Rotary
                        </th>
                        <Show when={hasStallRotary()}>
                          <th
                            class="num"
                            title="Stall rotary rate: 2+ consecutive in-hex turns without hazard"
                          >
                            Stall
                          </th>
                        </Show>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={champions()} keyed={(c) => c.configId}>
                        {(champ) => {
                          const pTier = createMemo(() => getPrimaryEvalTier(champ().tiers));
                          const orc = createMemo(() => getOracleEvalTier(champ().tiers));
                          const abl = createMemo(
                            () => ablationByConfig().get(champ().configId) ?? null,
                          );
                          const ctrl = createMemo(
                            () => controlsByArchetype().get(champ().archetype) ?? null,
                          );
                          const ctrlDelta = createMemo(() =>
                            ctrl() ? champ().score.total - ctrl()!.score.total : null,
                          );
                          const aud = createMemo(
                            () =>
                              data().audienceByVariant[champ().label] ??
                              data().audienceByArchetype[champ().archetype] ??
                              null,
                          );
                          return (
                            <tr
                              class={cx(champ().configId === sel().configId && 'is-selected')}
                              onClick={() => selectConfig(champ().configId)}
                            >
                              <td>
                                <strong>{humanSoloArchetype(champ().archetype)}</strong>
                              </td>
                              <td class="mono">{formatSoloVariantLabel(champ().label)}</td>
                              <td class="num">
                                <strong>{champ().score.total.toFixed(2)}</strong>
                              </td>
                              <Show when={hasControls()}>
                                <td class="num">
                                  <Show when={ctrlDelta() !== null} fallback="—">
                                    <span class={ctrlDelta()! >= 0 ? 'delta-pos' : 'delta-neg'}>
                                      {signed1(ctrlDelta()!)}
                                    </span>
                                  </Show>
                                </td>
                              </Show>
                              <Show when={hasAudienceOverlay()}>
                                <td class="num">
                                  <strong>{aud() ? aud()!.unifiedSoloBgg.toFixed(2) : '—'}</strong>
                                </td>
                                <td class="num">
                                  {aud() ? `${Math.round(aud()!.unified1PApprovalPct)}%` : '—'}
                                </td>
                              </Show>
                              <td class="num">{champ().score.sk.toFixed(1)}</td>
                              <td class="num">{champ().score.dr.toFixed(1)}</td>
                              <td class="num">{champ().score.tn.toFixed(1)}</td>
                              <td class="num">{champ().score.ae.toFixed(1)}</td>
                              <td class="num">{champ().score.sf.toFixed(1)}</td>
                              <td class="num">{champ().score.mn.toFixed(1)}</td>
                              <td class="num">
                                {pTier() ? pct(pTier()!.winRate) : '—'}
                                <Show when={aud()?.r10PolicyUndertrained}>
                                  <span
                                    class={styles.lowConfDot}
                                    title={aud()?.r10Note ?? 'R10 neural policy undertrained'}
                                  >
                                    {' '}
                                    ◌
                                  </span>
                                </Show>
                              </td>
                              <Show when={hasAblations()}>
                                <td class="num" title={abl()?.tooltip}>
                                  <Show when={abl()} fallback="—">
                                    {(summary) => (
                                      <strong
                                        class={
                                          summary().primaryDelta >= 0 ? 'delta-pos' : 'delta-neg'
                                        }
                                      >
                                        {signedPct1(summary().primaryDelta)}
                                      </strong>
                                    )}
                                  </Show>
                                </td>
                              </Show>
                              <Show when={hasOracleTier()}>
                                <td class="num">{orc() ? pct(orc()!.winRate) : '—'}</td>
                              </Show>
                              <td class="num">{pTier() ? pTier()!.avgTurns.toFixed(1) : '—'}</td>
                              <td class="num">{pTier() ? pct1(pTier()!.pureRotaryRate) : '—'}</td>
                              <Show when={hasStallRotary()}>
                                <td class="num">
                                  {pTier()?.stallRotaryRate !== null &&
                                  pTier()?.stallRotaryRate !== undefined
                                    ? pct1(pTier()!.stallRotaryRate!)
                                    : '—'}
                                </td>
                              </Show>
                            </tr>
                          );
                        }}
                      </For>
                    </tbody>
                  </DataTable>
                </TableScroll>
              </Plate>

              <Plate aria-label="Selected solo config details">
                <PlateHeader
                  number="#02"
                  title={`${humanSoloArchetype(sel().archetype)} · ${formatSoloVariantLabel(sel().label)}`}
                  controls={
                    <Cluster gap="xs">
                      <Badge tone="accent">SoloScore {sel().score.total.toFixed(2)}</Badge>
                      <Show when={selectedControl()}>
                        {(ctrl) => {
                          const delta = () => sel().score.total - ctrl().score.total;
                          return (
                            <Badge tone={delta() >= 0 ? 'accent' : 'caution'}>
                              {signed1(delta())} vs {formatSoloVariantLabel(ctrl().label)}
                            </Badge>
                          );
                        }}
                      </Show>
                      <Show when={selectedAudience()}>
                        {(aud) => (
                          <Badge>
                            1P BGG {aud().unifiedSoloBgg.toFixed(2)} ·{' '}
                            {Math.round(aud().unified1PApprovalPct)}% ok
                          </Badge>
                        )}
                      </Show>
                      <Show when={selectedAudience()?.r10PolicyUndertrained}>
                        <Badge
                          tone="caution"
                          title={
                            selectedAudience()?.r10Note ??
                            'solo-v6 cold-start R10 policy undertrained'
                          }
                        >
                          ◌ R10 undertrained
                        </Badge>
                      </Show>
                      <Show when={sel().isControl}>
                        <Badge tone="caution">Control</Badge>
                      </Show>
                      <Show when={sel().score.passPhase0}>
                        <Badge tone="accent">Pass</Badge>
                      </Show>
                    </Cluster>
                  }
                />

                <PlateBody>
                  <Show when={sel().commonAxes.length > 0}>
                    <Cluster gap="xs">
                      <For each={sel().commonAxes} keyed={(chip) => chip}>
                        {(chip) => <Badge>{chip()}</Badge>}
                      </For>
                    </Cluster>
                  </Show>

                  <div class={styles.pillarsBar}>
                    <For each={SOLO_PILLARS} keyed={(p) => p.key}>
                      {(pillar) => (
                        <div class={styles.pillar}>
                          <span class="eyebrow">
                            {pillar().label} ({pillar().weightPct}%)
                          </span>
                          <span class="mono">{sel().score[pillar().key].toFixed(1)}</span>
                        </div>
                      )}
                    </For>
                  </div>

                  <div class={styles.detailGrid}>
                    <div class={styles.chartCol}>
                      <div class={styles.chartHead}>
                        <span class="eyebrow">Skill Ladder</span>
                        <div class={styles.legendRow}>
                          <span class={styles.legendItem}>
                            <i class={styles.legendWin} /> Win Rate
                          </span>
                          <span class={styles.legendItem}>
                            <i class={styles.legendProg} /> Progress
                          </span>
                          <Show when={selectedControl()}>
                            <span class={styles.legendItem}>
                              <i class={styles.legendCtrl} /> Control Win%
                            </span>
                          </Show>
                          <Show when={selectedOracleTier()}>
                            {(orc) => (
                              <span class={styles.legendItem}>
                                <i class={styles.legendOracle} /> {humanSoloTier(orc().agentTier)}{' '}
                                {pct(orc().winRate)}
                              </span>
                            )}
                          </Show>
                        </div>
                      </div>
                      <EChart
                        option={skillChartOption()}
                        height="260px"
                        ariaLabel="Solo skill ladder win rate and progress by AI tier"
                      />
                    </div>

                    <div class={styles.tierCol}>
                      <span class="eyebrow">Tier Breakdown</span>
                      <TableScroll>
                        <DataTable>
                          <thead>
                            <tr>
                              <th>Tier</th>
                              <th class="num">Games</th>
                              <th class="num">Win%</th>
                              <th class="num">Prog</th>
                              <th class="num">Turns</th>
                              <th class="num">Clutch</th>
                              <th class="num">Rotary</th>
                              <Show when={hasStallRotary()}>
                                <th class="num" title="2+ consecutive in-hex turns without hazard">
                                  Stall
                                </th>
                              </Show>
                              <th class="num">Q-Gap</th>
                              <th class="num">Dead%</th>
                            </tr>
                          </thead>
                          <tbody>
                            <For each={sel().tiers} keyed={(t) => t.agentTier}>
                              {(tier) => (
                                <tr>
                                  <td class="mono">
                                    <strong>{humanSoloTier(tier().agentTier)}</strong>
                                  </td>
                                  <td class="num">{tier().numGames}</td>
                                  <td class="num">
                                    <strong>{pct(tier().winRate)}</strong>
                                  </td>
                                  <td class="num">{pct(tier().avgProgressNorm)}</td>
                                  <td class="num">{tier().avgTurns.toFixed(1)}</td>
                                  <td class="num">{pct(tier().clutchRate)}</td>
                                  <td class="num">{pct1(tier().pureRotaryRate)}</td>
                                  <Show when={hasStallRotary()}>
                                    <td class="num">
                                      {tier().stallRotaryRate !== null
                                        ? pct1(tier().stallRotaryRate!)
                                        : '—'}
                                    </td>
                                  </Show>
                                  <td class="num">{tier().avgQGap.toFixed(3)}</td>
                                  <td class="num">{pct(tier().walkingDeadFrac)}</td>
                                </tr>
                              )}
                            </For>
                          </tbody>
                        </DataTable>
                      </TableScroll>
                    </div>
                  </div>

                  <Show when={defeatEntries().length > 0 || modeMetricEntries().length > 0}>
                    <div class={styles.subMetricsGrid}>
                      <Show when={defeatEntries().length > 0}>
                        <div class={styles.subBlock}>
                          <span class="eyebrow">
                            Defeat Reasons ({humanSoloTier(primaryTier()!.agentTier)})
                          </span>
                          <Cluster gap="xs">
                            <For each={defeatEntries()} keyed={(e) => e[0]}>
                              {(entry) => (
                                <Badge>
                                  {humanDefeatReason(entry()[0])}: {entry()[1]}
                                </Badge>
                              )}
                            </For>
                          </Cluster>
                        </div>
                      </Show>

                      <Show when={modeMetricEntries().length > 0}>
                        <div class={styles.subBlock}>
                          <span class="eyebrow">
                            Mode Telemetry ({humanSoloTier(primaryTier()!.agentTier)})
                          </span>
                          <DefinitionGrid columns={3}>
                            <For each={modeMetricEntries()} keyed={(e) => e[0]}>
                              {(entry) => (
                                <DefinitionItem label={humanModeMetricKey(entry()[0])}>
                                  <span class="mono">
                                    {formatSoloModeMetric(entry()[0], entry()[1])}
                                  </span>
                                </DefinitionItem>
                              )}
                            </For>
                          </DefinitionGrid>
                        </div>
                      </Show>
                    </div>
                  </Show>

                  <Show when={powerPickEntries().length > 0 || selectedAudience()}>
                    <div class={styles.subMetricsGrid}>
                      <Show when={powerPickEntries().length > 0}>
                        <div class={styles.subBlock}>
                          <span class="eyebrow">
                            16-Power Pick Rate ({humanSoloTier(primaryTier()!.agentTier)})
                          </span>
                          <div class={styles.powerGrid}>
                            <For each={powerPickEntries()} keyed={(p) => p.power}>
                              {(entry) => (
                                <div
                                  class={styles.powerCell}
                                  title={`${entry().power}: picked ${entry().picked} / offered ${entry().offered}`}
                                >
                                  <span class={styles.powerName}>
                                    <PowerSwatch color={POWER_HUES[entry().power] ?? '#ccc'} />
                                    <span>{entry().power}</span>
                                  </span>
                                  <span class="mono">{pct(entry().rate)}</span>
                                </div>
                              )}
                            </For>
                          </div>
                        </div>
                      </Show>

                      <Show when={selectedAudience()}>
                        {(aud) => {
                          const hasSharedBoxCohorts = createMemo(() =>
                            SOLO_SHARED_BOX_COHORTS.some(
                              (c) => aud().byCohort[c.key] !== undefined,
                            ),
                          );
                          const hasLegacyCohorts = createMemo(() =>
                            SOLO_COHORT_ORDER.some((c) => aud().byCohort[c.key] !== undefined),
                          );
                          return (
                            <div class={styles.subBlock}>
                              <div class={styles.chartHead}>
                                <span class="eyebrow">
                                  {hasSharedBoxCohorts()
                                    ? `${data().audienceStudyLabel ?? 'SoloCQR v2'} · Shared-Box Cohorts`
                                    : hasLegacyCohorts()
                                      ? `${data().audienceStudyLabel ?? '1P'} Audience (5 Cohorts)`
                                      : `${data().audienceStudyLabel ?? 'SoloCQR v2'} · Quant Forecast`}
                                </span>
                                <span class={`mono ${styles.audMeta}`}>
                                  <Show
                                    when={aud().wave2}
                                    fallback={
                                      <>
                                        BGG <strong>{aud().unifiedSoloBgg.toFixed(2)}</strong>
                                        <Show when={aud().quantCqr80}>
                                          {(ci) => (
                                            <>
                                              {' '}
                                              [{ci()[0].toFixed(2)}, {ci()[1].toFixed(2)}]
                                            </>
                                          )}
                                        </Show>
                                      </>
                                    }
                                  >
                                    {(w2) => (
                                      <>
                                        Base{' '}
                                        {(aud().baselineSoloBgg ?? aud().unifiedSoloBgg).toFixed(2)}
                                        {' → Enhanced '}
                                        <strong class="delta-pos">
                                          {w2().unifiedSoloBgg.toFixed(2)}
                                        </strong>{' '}
                                        [{w2().unifiedCi80[0].toFixed(2)},{' '}
                                        {w2().unifiedCi80[1].toFixed(2)}]{' '}
                                        <span
                                          class={
                                            w2().structuralLiftBgg >= 0 ? 'delta-pos' : 'delta-neg'
                                          }
                                        >
                                          ({signed2(w2().structuralLiftBgg)})
                                        </span>
                                      </>
                                    )}
                                  </Show>
                                </span>
                              </div>

                              <Show when={hasSharedBoxCohorts()}>
                                <div class={styles.cohortLegend}>
                                  <span class={styles.legendItem}>
                                    <i class={styles.legendBaseBar} /> Baseline
                                  </span>
                                  <Show when={aud().wave2}>
                                    <span class={styles.legendItem}>
                                      <i class={styles.legendW2Bar} /> Enhanced
                                    </span>
                                  </Show>
                                </div>
                                <div class={styles.cohortList}>
                                  <For each={SOLO_SHARED_BOX_COHORTS} keyed={(c) => c.key}>
                                    {(cohort) => {
                                      const baseScore = () => aud().byCohort[cohort().key];
                                      const w2Score = () =>
                                        aud().wave2?.byCohortD1To5[cohort().key] ?? null;
                                      return (
                                        <Show when={baseScore()}>
                                          {(sc) => {
                                            const basePct = () =>
                                              Math.max(
                                                4,
                                                Math.min(100, (sc().score1To5 / 5) * 100),
                                              );
                                            const w2Pct = () => {
                                              const w = w2Score();
                                              return w !== null
                                                ? Math.max(4, Math.min(100, (w / 5) * 100))
                                                : null;
                                            };
                                            return (
                                              <div
                                                class={styles.cohortRowDual}
                                                title={`${cohort().label} (${cohort().sharePct}% solo share)`}
                                              >
                                                <span class={styles.cohortLabel}>
                                                  {cohort().label}{' '}
                                                  <span class={styles.cohortShare}>
                                                    {Math.round(cohort().sharePct)}%
                                                  </span>
                                                </span>
                                                <div class={styles.cohortTrack}>
                                                  <Show when={w2Pct() !== null}>
                                                    <span
                                                      class={styles.cohortFillW2}
                                                      style={{ width: `${w2Pct()!}%` }}
                                                    />
                                                  </Show>
                                                  <span
                                                    class={styles.cohortFill}
                                                    style={{ width: `${basePct()}%` }}
                                                  />
                                                </div>
                                                <span class={`mono ${styles.cohortScoreDual}`}>
                                                  {sc().score1To5.toFixed(2)}
                                                  <Show when={w2Score() !== null}>
                                                    {' → '}
                                                    <strong
                                                      class={
                                                        w2Score()! >= sc().score1To5
                                                          ? 'delta-pos'
                                                          : 'delta-neg'
                                                      }
                                                    >
                                                      {w2Score()!.toFixed(2)}
                                                    </strong>
                                                  </Show>
                                                </span>
                                              </div>
                                            );
                                          }}
                                        </Show>
                                      );
                                    }}
                                  </For>
                                </div>
                              </Show>

                              <Show when={!hasSharedBoxCohorts() && hasLegacyCohorts()}>
                                <div class={styles.cohortList}>
                                  <For each={SOLO_COHORT_ORDER} keyed={(c) => c.key}>
                                    {(cohort) => {
                                      const score = () => aud().byCohort[cohort().key];
                                      return (
                                        <Show when={score()}>
                                          {(sc) => {
                                            const widthPct = () =>
                                              Math.max(
                                                4,
                                                Math.min(100, (sc().score1To5 / 5) * 100),
                                              );
                                            return (
                                              <div class={styles.cohortRow}>
                                                <span class={styles.cohortLabel}>
                                                  {cohort().label}
                                                </span>
                                                <div class={styles.cohortTrack}>
                                                  <span
                                                    class={styles.cohortFill}
                                                    style={{ width: `${widthPct()}%` }}
                                                  />
                                                </div>
                                                <span class={`mono ${styles.cohortScore}`}>
                                                  <strong>{sc().score1To5.toFixed(2)}</strong>/5 ·{' '}
                                                  {Math.round(sc().actionApp)}%
                                                </span>
                                              </div>
                                            );
                                          }}
                                        </Show>
                                      );
                                    }}
                                  </For>
                                </div>
                              </Show>

                              <Show when={!hasSharedBoxCohorts() && !hasLegacyCohorts()}>
                                <DefinitionGrid columns={3}>
                                  <DefinitionItem label="1P Rec+">
                                    <span class="mono">
                                      {Math.round(aud().unified1PApprovalPct)}%
                                    </span>
                                  </DefinitionItem>
                                  <DefinitionItem label="1P Best">
                                    <span class="mono">
                                      {Math.round(aud().pollBestPct ?? aud().topChoiceSharePct)}%
                                    </span>
                                  </DefinitionItem>
                                  <Show
                                    when={
                                      aud().mechDeltaBgg !== null &&
                                      aud().mechDeltaBgg !== undefined
                                    }
                                  >
                                    <DefinitionItem label="Mech Health Δ">
                                      <span
                                        class={`mono ${aud().mechDeltaBgg! >= 0 ? 'delta-pos' : 'delta-neg'}`}
                                      >
                                        {signed2(aud().mechDeltaBgg!)}
                                      </span>
                                    </DefinitionItem>
                                  </Show>
                                </DefinitionGrid>
                                <Show when={selectedArchetypeFinalistId()}>
                                  {(finId) => (
                                    <div>
                                      <Button onClick={() => selectConfig(finId())}>
                                        Inspect archetype finalist &amp; Wave 2 lift
                                      </Button>
                                    </div>
                                  )}
                                </Show>
                              </Show>
                            </div>
                          );
                        }}
                      </Show>
                    </div>
                  </Show>

                  <Show when={selectedAblations().length > 0}>
                    <div class={styles.subBlock}>
                      <span class="eyebrow">Mechanism Ablations</span>
                      <TableScroll>
                        <DataTable>
                          <thead>
                            <tr>
                              <th>Ablation</th>
                              <th
                                class="num"
                                title="Base Win% minus ablated Win% (positive = mechanism helps)"
                              >
                                Δ Win%
                              </th>
                              <th class="num">Δ Progress</th>
                              <th class="num">Policy JSD</th>
                              <th class="num">Seeds</th>
                            </tr>
                          </thead>
                          <tbody>
                            <For each={selectedAblations()} keyed={(a) => a.ablationConfigId}>
                              {(ab) => (
                                <tr>
                                  <td>
                                    <strong>{humanAblationKind(ab().ablationKind)}</strong>
                                  </td>
                                  <td class="num">
                                    <strong
                                      class={ab().winRateDelta >= 0 ? 'delta-pos' : 'delta-neg'}
                                    >
                                      {signedPct1(ab().winRateDelta)}
                                    </strong>
                                  </td>
                                  <td class="num">{signedPct1(ab().progressDelta)}</td>
                                  <td class="num">{ab().policyJsd.toFixed(4)}</td>
                                  <td class="num">{ab().numSeeds}</td>
                                </tr>
                              )}
                            </For>
                          </tbody>
                        </DataTable>
                      </TableScroll>
                    </div>
                  </Show>
                </PlateBody>
              </Plate>

              <Show when={selectedPareto().points.length >= 2 || selectedConvergence().length >= 2}>
                <Plate aria-label="Per-game Pareto frontier and wave convergence">
                  <PlateHeader
                    number="#03"
                    title={`${humanSoloArchetype(sel().archetype)} · Trade-Off Frontier & Convergence`}
                    controls={
                      <Cluster gap="xs">
                        <Badge>{selectedPareto().frontierLine.length} Pareto</Badge>
                        <Badge>{selectedArchetypeConfigs().length} variants</Badge>
                        <Show when={selectedConvergence().length > 0}>
                          <Badge>
                            {selectedConvergence().length}{' '}
                            {selectedConvergence().length === 1 ? 'wave' : 'waves'}
                          </Badge>
                        </Show>
                      </Cluster>
                    }
                  />
                  <PlateBody>
                    <div class={styles.analyticsGrid}>
                      <div class={styles.chartCol}>
                        <div class={styles.chartHead}>
                          <span class="eyebrow">
                            Pareto Frontier (SoloScore vs. {selectedPareto().yLabel})
                          </span>
                          <div class={styles.legendRow}>
                            <span class={styles.legendItem}>
                              <i class={styles.dotPareto} /> Pareto
                            </span>
                            <span class={styles.legendItem}>
                              <i class={styles.dotDominated} /> Dominated
                            </span>
                            <Show when={selectedPareto().points.some((p) => p.isControl)}>
                              <span class={styles.legendItem}>
                                <i class={styles.dotControl} /> Control
                              </span>
                            </Show>
                          </div>
                        </div>
                        <EChart
                          option={paretoChartOption()}
                          height="260px"
                          ariaLabel={`${humanSoloArchetype(sel().archetype)} Pareto frontier scatter plot`}
                          onPointClick={handleParetoPointClick}
                        />
                      </div>

                      <div class={styles.chartCol}>
                        <div class={styles.chartHead}>
                          <span class="eyebrow">Wave Convergence</span>
                          <div class={styles.legendRow}>
                            <span class={styles.legendItem}>
                              <i class={styles.legendWin} /> SoloScore
                            </span>
                            <Show when={selectedConvergence().some((p) => p.bestBgg !== null)}>
                              <span class={styles.legendItem}>
                                <i class={styles.legendBgg} /> {bggShortLabel()}
                              </span>
                            </Show>
                            <span class={styles.legendItem}>
                              <i class={styles.legendProg} /> SK
                            </span>
                            <span class={styles.legendItem}>
                              <i class={styles.legendOracle} /> MN
                            </span>
                          </div>
                        </div>
                        <Show
                          when={selectedConvergence().length >= 2}
                          fallback={
                            <div class={styles.chartEmpty}>
                              Single wave tested so far for {humanSoloArchetype(sel().archetype)}.
                            </div>
                          }
                        >
                          <EChart
                            option={convergenceChartOption()}
                            height="260px"
                            ariaLabel={`${humanSoloArchetype(sel().archetype)} convergence across solo waves`}
                          />
                        </Show>
                      </div>
                    </div>
                  </PlateBody>
                </Plate>
              </Show>

              <Show when={data().audienceCalibration}>
                {(cal) => (
                  <Plate aria-label="SoloCQR Baseline versus Enhanced">
                    <PlateHeader
                      number="#04"
                      title={`${data().audienceStudyLabel ?? 'SoloCQR'} · Baseline vs. Enhanced`}
                      controls={
                        <Cluster gap="xs">
                          <Badge
                            title={`Nested 10-fold split-conformal coverage across ${cal().sharedBoxValidation.n} shared-box games`}
                          >
                            80% Cov {pct1(cal().sharedBoxValidation.coverage80)}
                          </Badge>
                          <Badge
                            title={`Empirical Decision-2 LOOCV MAE across ${cal().benchmarkAnchor.n} BGG solo benchmarks (r=${cal().benchmarkAnchor.pearsonR.toFixed(2)})`}
                          >
                            LOOCV MAE {cal().benchmarkAnchor.mae.toFixed(2)} (N=
                            {cal().benchmarkAnchor.n})
                          </Badge>
                          <Badge
                            tone={cal().hypeAudit.belowAllFinalists ? 'accent' : 'caution'}
                            title={`Hype-immunity negative control on strip91: neutral ${cal().hypeAudit.neutralBgg.toFixed(2)} vs hyped ${cal().hypeAudit.hypedBgg.toFixed(2)}`}
                          >
                            Hype Δ {signed2(cal().hypeAudit.hypeDeltaBgg)}
                          </Badge>
                          <Badge>{cal().pollValidation.simplexViolations} Simplex Err</Badge>
                        </Cluster>
                      }
                    />
                    <TableScroll>
                      <DataTable interactive>
                        <thead>
                          <tr>
                            <th>Archetype</th>
                            <th>Finalist</th>
                            <th class="num">Base BGG</th>
                            <th class="num">Base 80% CI</th>
                            <th class="num" title="Simplex Multinomial 1P Recommended+ share">
                              1P Rec+
                            </th>
                            <th class="num" title="Shared-box C1..C6 avatar approval share">
                              Avatar Ok
                            </th>
                            <th class="num" title="Zero-component enhanced Wave 2/3 forecast">
                              Enhanced BGG
                            </th>
                            <th class="num">Enhanced 80% CI</th>
                            <th
                              class="num"
                              title="Enhanced shared-box C1..C6 avatar approval share"
                            >
                              Enhanced Ok
                            </th>
                            <th class="num">Lift</th>
                          </tr>
                        </thead>
                        <tbody>
                          <For each={cal().finalists} keyed={(f) => f.engineLabel}>
                            {(row) => {
                              const cfgId = createMemo(() => {
                                const exact = configIdByLabel().get(row().engineLabel);
                                if (exact) return exact;
                                const archChamp = champions().find(
                                  (c) => c.archetype === row().archetype,
                                );
                                return archChamp?.configId ?? null;
                              });
                              return (
                                <tr
                                  class={cx(cfgId() === sel().configId && 'is-selected')}
                                  onClick={() => {
                                    const id = cfgId();
                                    if (id) selectConfig(id);
                                  }}
                                >
                                  <td>
                                    <strong>{humanSoloArchetype(row().archetype)}</strong>
                                  </td>
                                  <td class="mono">{formatSoloVariantLabel(row().engineLabel)}</td>
                                  <td class="num">{row().baselineBgg.toFixed(2)}</td>
                                  <td class="num mono">
                                    [{row().baselineCi80[0].toFixed(2)},{' '}
                                    {row().baselineCi80[1].toFixed(2)}]
                                  </td>
                                  <td class="num">{Math.round(row().baselineRecPlusPct)}%</td>
                                  <td class="num">{Math.round(row().baselineAvatarRecPct)}%</td>
                                  <td class="num">
                                    <strong>{row().wave2Bgg.toFixed(2)}</strong>
                                  </td>
                                  <td class="num mono">
                                    [{row().wave2Ci80[0].toFixed(2)},{' '}
                                    {row().wave2Ci80[1].toFixed(2)}]
                                  </td>
                                  <td class="num">{Math.round(row().wave2AvatarRecPct)}%</td>
                                  <td class="num">
                                    <strong class={row().liftBgg >= 0 ? 'delta-pos' : 'delta-neg'}>
                                      {signed2(row().liftBgg)}
                                    </strong>
                                  </td>
                                </tr>
                              );
                            }}
                          </For>
                        </tbody>
                      </DataTable>
                    </TableScroll>

                    <Show
                      when={cal().btLeaderboard.length > 0 || cal().portfolioPackages.length > 0}
                    >
                      <PlateBody>
                        <div class={styles.v3ExtrasGrid}>
                          <Show when={cal().btLeaderboard.length > 0}>
                            <div class={styles.subBlock}>
                              <span class="eyebrow">
                                Play-Trace Bradley-Terry Tournament (K
                                {cal().btLeaderboard.length} AB/BA)
                              </span>
                              <TableScroll>
                                <DataTable interactive>
                                  <thead>
                                    <tr>
                                      <th class="num">#</th>
                                      <th>Archetype</th>
                                      <th>Variant</th>
                                      <th
                                        class="num"
                                        title="Mean pairwise win rate across K8 AB/BA"
                                      >
                                        BT Win%
                                      </th>
                                      <th class="num" title="Bradley-Terry log-strength">
                                        Log Str
                                      </th>
                                      <th class="num" title="Bradley-Terry shrinkage avatar BGG">
                                        BT BGG
                                      </th>
                                    </tr>
                                  </thead>
                                  <tbody>
                                    <For each={cal().btLeaderboard} keyed={(r) => r.code}>
                                      {(row, idx) => {
                                        const cfgId = createMemo(() => {
                                          const exact = configIdByLabel().get(row().engineLabel);
                                          if (exact) return exact;
                                          const archChamp = champions().find(
                                            (c) => c.archetype === row().archetype,
                                          );
                                          return archChamp?.configId ?? null;
                                        });
                                        return (
                                          <tr
                                            class={cx(cfgId() === sel().configId && 'is-selected')}
                                            onClick={() => {
                                              const id = cfgId();
                                              if (id) selectConfig(id);
                                            }}
                                          >
                                            <td class="num mono">{idx() + 1}</td>
                                            <td>{humanSoloArchetype(row().archetype)}</td>
                                            <td class="mono">
                                              {formatSoloVariantLabel(row().engineLabel)}
                                            </td>
                                            <td class="num">
                                              <strong>{pct1(row().meanPairwiseWinRate)}</strong>
                                            </td>
                                            <td class="num mono">
                                              <span
                                                class={
                                                  row().btLogStrength >= 0
                                                    ? 'delta-pos'
                                                    : 'delta-neg'
                                                }
                                              >
                                                {signed2(row().btLogStrength)}
                                              </span>
                                            </td>
                                            <td class="num">
                                              {row().btShrinkageAvatarBgg.toFixed(2)}
                                            </td>
                                          </tr>
                                        );
                                      }}
                                    </For>
                                  </tbody>
                                </DataTable>
                              </TableScroll>
                            </div>
                          </Show>

                          <Show when={cal().portfolioPackages.length > 0}>
                            <div class={styles.subBlock}>
                              <span class="eyebrow">
                                Solo Rulebook Portfolio (1 vs. 2 vs. 4 Modes)
                              </span>
                              <TableScroll>
                                <DataTable>
                                  <thead>
                                    <tr>
                                      <th>Package</th>
                                      <th class="num">Pages</th>
                                      <th class="num" title="First-night smooth start probability">
                                        Smooth
                                      </th>
                                      <th class="num" title="Portfolio 1P Solo BGG (v3)">
                                        1P BGG
                                      </th>
                                      <th class="num" title="Projected overall 1-6P box BGG">
                                        Box BGG
                                      </th>
                                      <th class="num" title="Empirical rulebook bloat drag (BGG)">
                                        Drag
                                      </th>
                                    </tr>
                                  </thead>
                                  <tbody>
                                    <For each={cal().portfolioPackages} keyed={(p) => p.packageId}>
                                      {(pkg) => (
                                        <tr>
                                          <td title={pkg().label}>
                                            <strong>
                                              {pkg().label.split(' · ')[0] ?? pkg().label}
                                            </strong>
                                            <Show when={pkg().label.includes(' · ')}>
                                              <div class={styles.pkgSub}>
                                                {pkg().label.split(' · ').slice(1).join(' · ')}
                                              </div>
                                            </Show>
                                          </td>
                                          <td class="num mono">
                                            {pkg().soloRulebookPages.toFixed(1)}
                                          </td>
                                          <td class="num">
                                            {pct(pkg().firstNightSmoothStartProb)}
                                          </td>
                                          <td class="num">
                                            <strong>{pkg().portfolio1PSoloBggV3.toFixed(2)}</strong>
                                          </td>
                                          <td class="num">
                                            {pkg().projectedOverall1To6PBoxBgg.toFixed(2)}
                                          </td>
                                          <td class="num mono">
                                            {pkg().empiricalRulebookBloatDragBgg.toFixed(3)}
                                          </td>
                                        </tr>
                                      )}
                                    </For>
                                  </tbody>
                                </DataTable>
                              </TableScroll>
                            </div>
                          </Show>
                        </div>
                      </PlateBody>
                    </Show>
                  </Plate>
                )}
              </Show>

              <Show when={selectedRulesMode()}>
                {(mode) => (
                  <SoloRulesModeCard
                    number={data().audienceCalibration ? '#05' : '#04'}
                    mode={mode()}
                    headerAction={
                      <a
                        href={paths.reports('solo-rules')}
                        class="mono"
                        style={{ 'font-size': '11px' }}
                      >
                        Full Report →
                      </a>
                    }
                  />
                )}
              </Show>

              <Plate>
                <PlateHeader
                  number={
                    data().audienceCalibration
                      ? selectedRulesMode()
                        ? '#06'
                        : '#05'
                      : selectedRulesMode()
                        ? '#05'
                        : '#04'
                  }
                  title="All Tested Configs"
                />
                <TableScroll>
                  <DataTable interactive>
                    <thead>
                      <tr>
                        <th class="num">#</th>
                        <th>Archetype</th>
                        <th>Variant</th>
                        <th class="num">SoloScore</th>
                        <Show when={hasControls()}>
                          <th class="num">vs Ctrl</th>
                        </Show>
                        <th class="num">SK</th>
                        <th class="num">DR</th>
                        <th class="num">TN</th>
                        <th class="num">AE</th>
                        <th class="num">SF</th>
                        <th class="num">{primaryTierColLabel()}</th>
                        <Show when={hasAblations()}>
                          <th
                            class="num"
                            title="Largest paired ablation win-rate shift (base Win% minus ablated Win%; hover cell for all ablations)"
                          >
                            Abl ΔWin
                          </th>
                        </Show>
                        <Show when={hasOracleTier()}>
                          <th class="num" title="Matched-budget omniscient Oracle ceiling win rate">
                            {oracleTierColLabel()}
                          </th>
                        </Show>
                        <th class="num">Turns</th>
                        <th class="num" title="Single-hex rotary turn rate">
                          Rotary
                        </th>
                        <Show when={hasStallRotary()}>
                          <th
                            class="num"
                            title="Stall rotary rate: 2+ consecutive in-hex turns without hazard"
                          >
                            Stall
                          </th>
                        </Show>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={filteredConfigs()} keyed={(c) => c.configId}>
                        {(cfg, idx) => {
                          const pTier = createMemo(() => getPrimaryEvalTier(cfg().tiers));
                          const orc = createMemo(() => getOracleEvalTier(cfg().tiers));
                          const abl = createMemo(
                            () => ablationByConfig().get(cfg().configId) ?? null,
                          );
                          const aud = createMemo(
                            () => data().audienceByVariant[cfg().label] ?? null,
                          );
                          return (
                            <tr
                              class={cx(cfg().configId === sel().configId && 'is-selected')}
                              onClick={() => selectConfig(cfg().configId)}
                            >
                              <td class="num mono">{idx() + 1}</td>
                              <td>{humanSoloArchetype(cfg().archetype)}</td>
                              <td class="mono">
                                {formatSoloVariantLabel(cfg().label)}
                                <Show when={cfg().isControl}>
                                  {' '}
                                  <Badge tone="caution">control</Badge>
                                </Show>
                              </td>
                              <td class="num">
                                <strong>{cfg().score.total.toFixed(2)}</strong>
                              </td>
                              <Show when={hasControls()}>
                                <td class="num">
                                  <Show
                                    when={
                                      !cfg().isControl && controlsByArchetype().get(cfg().archetype)
                                    }
                                    fallback="—"
                                  >
                                    {(ctrl) => {
                                      const delta = () => cfg().score.total - ctrl().score.total;
                                      return (
                                        <span class={delta() >= 0 ? 'delta-pos' : 'delta-neg'}>
                                          {signed1(delta())}
                                        </span>
                                      );
                                    }}
                                  </Show>
                                </td>
                              </Show>
                              <td class="num">{cfg().score.sk.toFixed(1)}</td>
                              <td class="num">{cfg().score.dr.toFixed(1)}</td>
                              <td class="num">{cfg().score.tn.toFixed(1)}</td>
                              <td class="num">{cfg().score.ae.toFixed(1)}</td>
                              <td class="num">{cfg().score.sf.toFixed(1)}</td>
                              <td class="num">
                                {pTier() ? pct(pTier()!.winRate) : '—'}
                                <Show when={aud()?.r10PolicyUndertrained}>
                                  <span
                                    class={styles.lowConfDot}
                                    title={aud()?.r10Note ?? 'R10 neural policy undertrained'}
                                  >
                                    {' '}
                                    ◌
                                  </span>
                                </Show>
                              </td>
                              <Show when={hasAblations()}>
                                <td class="num" title={abl()?.tooltip}>
                                  <Show when={abl()} fallback="—">
                                    {(summary) => (
                                      <strong
                                        class={
                                          summary().primaryDelta >= 0 ? 'delta-pos' : 'delta-neg'
                                        }
                                      >
                                        {signedPct1(summary().primaryDelta)}
                                      </strong>
                                    )}
                                  </Show>
                                </td>
                              </Show>
                              <Show when={hasOracleTier()}>
                                <td class="num">{orc() ? pct(orc()!.winRate) : '—'}</td>
                              </Show>
                              <td class="num">{pTier() ? pTier()!.avgTurns.toFixed(1) : '—'}</td>
                              <td class="num">{pTier() ? pct1(pTier()!.pureRotaryRate) : '—'}</td>
                              <Show when={hasStallRotary()}>
                                <td class="num">
                                  {pTier()?.stallRotaryRate !== null &&
                                  pTier()?.stallRotaryRate !== undefined
                                    ? pct1(pTier()!.stallRotaryRate!)
                                    : '—'}
                                </td>
                              </Show>
                            </tr>
                          );
                        }}
                      </For>
                    </tbody>
                  </DataTable>
                </TableScroll>
              </Plate>
            </>
          );
        }}
      </Show>
    </PageShell>
  );
}
