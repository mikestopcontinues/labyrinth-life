<script lang="ts">
  import type { ECElementEvent } from 'echarts/core';
  import EChart from '~/lib/components/EChart.svelte';
  import {
    humanSoloArchetype,
    type SoloParetoFrontierResult,
    type SoloWavePoint,
  } from '~/lib/domain/solo';
  import {
    buildSoloConvergenceChartOption,
    buildSoloParetoChartOption,
  } from '~/lib/domain/soloCharts';
  import { Badge, Cluster, Plate, PlateBody, PlateHeader } from '~/ui/svelte';
  import styles from '../SoloPage.module.css';

  interface Props {
    readonly archetype: string;
    readonly selectedConfigId: string;
    readonly variantCount: number;
    readonly pareto: SoloParetoFrontierResult;
    readonly convergence: readonly SoloWavePoint[];
    readonly bggShortLabel: string;
    readonly onSelectConfig: (configId: string) => void;
  }

  let {
    archetype,
    selectedConfigId,
    variantCount,
    pareto,
    convergence,
    bggShortLabel,
    onSelectConfig,
  }: Props = $props();

  const paretoChartOption = $derived(buildSoloParetoChartOption(pareto, selectedConfigId));
  const convergenceChartOption = $derived(
    buildSoloConvergenceChartOption(convergence, bggShortLabel),
  );

  function handleParetoPointClick(params: ECElementEvent): void {
    const datum = params.data;
    if (
      typeof datum === 'object' &&
      datum !== null &&
      'configId' in datum &&
      typeof datum.configId === 'string'
    ) {
      onSelectConfig(datum.configId);
    }
  }
</script>

<Plate aria-label="Per-game Pareto frontier and wave convergence">
  <PlateHeader title={`${humanSoloArchetype(archetype)} · Trade-Off Frontier & Convergence`}>
    {#snippet controls()}
      <Cluster gap="xs">
        <Badge>{pareto.frontierLine.length} Pareto</Badge>
        <Badge>{variantCount} variants</Badge>
        {#if convergence.length > 0}
          <Badge>{convergence.length} {convergence.length === 1 ? 'wave' : 'waves'}</Badge>
        {/if}
      </Cluster>
    {/snippet}
  </PlateHeader>
  <PlateBody>
    <div class={styles.analyticsGrid}>
      <div class={styles.chartCol}>
        <div class={styles.chartHead}>
          <span class="eyebrow">Pareto Frontier (SoloScore vs. {pareto.yLabel})</span>
          <div class={styles.legendRow}>
            <span class={styles.legendItem}><i class={styles.dotPareto}></i> Pareto</span>
            <span class={styles.legendItem}><i class={styles.dotDominated}></i> Dominated</span>
            {#if pareto.points.some((p) => p.isControl)}
              <span class={styles.legendItem}><i class={styles.dotControl}></i> Control</span>
            {/if}
          </div>
        </div>
        <EChart
          option={paretoChartOption}
          height="260px"
          ariaLabel={`${humanSoloArchetype(archetype)} Pareto frontier scatter plot`}
          onPointClick={handleParetoPointClick}
        />
      </div>

      <div class={styles.chartCol}>
        <div class={styles.chartHead}>
          <span class="eyebrow">Wave Convergence</span>
          <div class={styles.legendRow}>
            <span class={styles.legendItem}><i class={styles.legendWin}></i> SoloScore</span>
            {#if convergence.some((p) => p.bestBgg !== null)}
              <span class={styles.legendItem}>
                <i class={styles.legendBgg}></i> {bggShortLabel}
              </span>
            {/if}
            <span class={styles.legendItem}><i class={styles.legendProg}></i> SK</span>
            <span class={styles.legendItem}><i class={styles.legendOracle}></i> MN</span>
          </div>
        </div>
        {#if convergence.length >= 2}
          <EChart
            option={convergenceChartOption}
            height="260px"
            ariaLabel={`${humanSoloArchetype(archetype)} convergence across solo waves`}
          />
        {:else}
          <div class={styles.chartEmpty}>
            Single wave tested so far for {humanSoloArchetype(archetype)}.
          </div>
        {/if}
      </div>
    </div>
  </PlateBody>
</Plate>
