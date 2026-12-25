import { useSearchParams } from '@solidjs/router';
import type { EChartsCoreOption } from 'echarts/core';
import { createDeferred, createMemo, createSignal, For, Show } from 'solid-js';
import * as v from 'valibot';
import { cx } from '~/lib/client/cx';
import { getSoloQuery } from '~/lib/client/queries';
import { EChart } from '~/lib/components/EChart';
import {
  formatSoloVariantLabel,
  getOracleEvalTier,
  getPrimaryEvalTier,
  humanDefeatReason,
  humanModeMetricKey,
  humanSoloArchetype,
  humanSoloTier,
  pickArchetypeChampions,
  SOLO_DATASET_META,
  SOLO_PILLARS,
  SoloDatasetKeySchema,
  type SoloDatasetKey,
} from '~/lib/domain/solo';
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

export default function SoloPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.solo);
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
    data().configs.some((c) => c.tiers.some((t) => t.agentTier === 'orc384')),
  );

  const maxTierCount = createMemo(() =>
    data().configs.reduce((acc, c) => Math.max(acc, c.tiers.length), 0),
  );

  const selectedAblations = createMemo(() => {
    const sel = selectedConfig();
    if (!sel) return [];
    return data().ablations.filter((a) => a.baseConfigId === sel.configId);
  });

  const skillChartOption = createMemo<EChartsCoreOption>(() => {
    const sel = selectedConfig();
    const tiers = sel?.tiers ?? [];
    const labels = tiers.map((t) => humanSoloTier(t.agentTier));
    const winSeries = tiers.map((t) => Number((t.winRate * 100).toFixed(1)));
    const progSeries = tiers.map((t) => Number((t.avgProgressNorm * 100).toFixed(1)));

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
          fontSize: 11,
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
                      db: parsed.output === 'phase1' ? undefined : parsed.output,
                      config: undefined,
                    },
                    { replace: true, scroll: false },
                  );
                }
              }}
            >
              <For each={data().availableDatasets} keyed={(k) => k}>
                {(k) => <option value={k()}>{SOLO_DATASET_META[k()].label}</option>}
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
                        <th class="num" title="Skill Gap (25%)">
                          SK
                        </th>
                        <th class="num" title="Decisions (20%)">
                          DR
                        </th>
                        <th class="num" title="Tension (20%)">
                          TN
                        </th>
                        <th class="num" title="Anti-Exploit (15%)">
                          AE
                        </th>
                        <th class="num" title="Solvability (10%)">
                          SF
                        </th>
                        <th class="num" title="Necessity (10%)">
                          MN
                        </th>
                        <th class="num">Win%</th>
                        <Show when={hasOracleTier()}>
                          <th class="num">Orc384</th>
                        </Show>
                        <th class="num">Turns</th>
                        <th class="num">Rotary</th>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={champions()} keyed={(c) => c.configId}>
                        {(champ) => {
                          const pTier = createMemo(() => getPrimaryEvalTier(champ().tiers));
                          const orc = createMemo(() => getOracleEvalTier(champ().tiers));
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
                              <td class="num">{champ().score.sk.toFixed(1)}</td>
                              <td class="num">{champ().score.dr.toFixed(1)}</td>
                              <td class="num">{champ().score.tn.toFixed(1)}</td>
                              <td class="num">{champ().score.ae.toFixed(1)}</td>
                              <td class="num">{champ().score.sf.toFixed(1)}</td>
                              <td class="num">{champ().score.mn.toFixed(1)}</td>
                              <td class="num">{pTier() ? pct(pTier()!.winRate) : '—'}</td>
                              <Show when={hasOracleTier()}>
                                <td class="num">{orc() ? pct(orc()!.winRate) : '—'}</td>
                              </Show>
                              <td class="num">{pTier() ? pTier()!.avgTurns.toFixed(1) : '—'}</td>
                              <td class="num">{pTier() ? pct1(pTier()!.pureRotaryRate) : '—'}</td>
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
                                  <span class="mono">{entry()[1].toFixed(2)}</span>
                                </DefinitionItem>
                              )}
                            </For>
                          </DefinitionGrid>
                        </div>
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
                              <th class="num">Δ Win%</th>
                              <th class="num">Δ Progress</th>
                              <th class="num">Policy JSD</th>
                              <th class="num">Seeds</th>
                            </tr>
                          </thead>
                          <tbody>
                            <For each={selectedAblations()} keyed={(a) => a.ablationConfigId}>
                              {(ab) => (
                                <tr>
                                  <td class="mono">{ab().ablationKind}</td>
                                  <td class="num">{pct1(ab().winRateDelta)}</td>
                                  <td class="num">{pct1(ab().progressDelta)}</td>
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

              <Plate>
                <PlateHeader number="#03" title="All Tested Configs" />
                <TableScroll>
                  <DataTable interactive>
                    <thead>
                      <tr>
                        <th class="num">#</th>
                        <th>Archetype</th>
                        <th>Variant</th>
                        <th class="num">SoloScore</th>
                        <th class="num">SK</th>
                        <th class="num">DR</th>
                        <th class="num">TN</th>
                        <th class="num">AE</th>
                        <th class="num">SF</th>
                        <th class="num">Win%</th>
                        <Show when={hasOracleTier()}>
                          <th class="num">Orc384</th>
                        </Show>
                        <th class="num">Turns</th>
                        <th class="num">Rotary</th>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={filteredConfigs()} keyed={(c) => c.configId}>
                        {(cfg, idx) => {
                          const pTier = createMemo(() => getPrimaryEvalTier(cfg().tiers));
                          const orc = createMemo(() => getOracleEvalTier(cfg().tiers));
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
                              <td class="num">{cfg().score.sk.toFixed(1)}</td>
                              <td class="num">{cfg().score.dr.toFixed(1)}</td>
                              <td class="num">{cfg().score.tn.toFixed(1)}</td>
                              <td class="num">{cfg().score.ae.toFixed(1)}</td>
                              <td class="num">{cfg().score.sf.toFixed(1)}</td>
                              <td class="num">{pTier() ? pct(pTier()!.winRate) : '—'}</td>
                              <Show when={hasOracleTier()}>
                                <td class="num">{orc() ? pct(orc()!.winRate) : '—'}</td>
                              </Show>
                              <td class="num">{pTier() ? pTier()!.avgTurns.toFixed(1) : '—'}</td>
                              <td class="num">{pTier() ? pct1(pTier()!.pureRotaryRate) : '—'}</td>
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
