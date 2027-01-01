<script lang="ts">
  import type { ECElementEvent } from 'echarts/core';
  import EChart from '~/lib/components/EChart.svelte';
  import {
    formatSoloDeckMode,
    humanSoloArchetype,
    type LiveSharedBoxPortfolio,
    type SoloConfigEntry,
  } from '~/lib/domain/solo';
  import { formatSoloSigned2 } from '~/lib/domain/soloCharts';
  import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
  import {
    buildAllModesSoloParetoOption,
    computeAllModesSoloPareto,
  } from '~/lib/domain/soloPareto';
  import { Badge, Cluster, Plate, PlateBody, PlateHeader } from '~/ui/svelte';
  import styles from './SoloAllModesParetoPlate.module.css';

  interface Props {
    readonly configs: readonly SoloConfigEntry[];
    readonly selectedConfigId: string;
    readonly portfolio: LiveSharedBoxPortfolio | null;
    readonly deckMode?: string | null;
    readonly onSelectConfig: (configId: string) => void;
  }

  let { configs, selectedConfigId, portfolio, deckMode = null, onSelectConfig }: Props = $props();

  const pareto = $derived(computeAllModesSoloPareto(configs));
  const chartOption = $derived(buildAllModesSoloParetoOption(pareto, selectedConfigId));
  const formattedDeckMode = $derived(formatSoloDeckMode(deckMode));

  function handlePointClick(params: ECElementEvent): void {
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

{#if pareto.points.length > 0}
  <Plate id="solo-all-modes-pareto" aria-label="All-modes solo Pareto scatter">
    <PlateHeader title="All Modes · SoloScore vs. 1P BGG">
      {#snippet controls()}
        <Cluster gap="xs">
          {#if formattedDeckMode}
            <Badge tone="baseline">{formattedDeckMode}</Badge>
          {/if}
          <Badge>{pareto.frontierLine.length} Pareto</Badge>
          <Badge>{pareto.points.length} tested</Badge>
          {#if portfolio?.bestPair}
            <Badge tone={portfolio.bestPair.recommendedTwoModes ? 'accent' : 'caution'}>
              {portfolio.bestPair.pairIncrementalUplift > 0
                ? `${formatSoloSigned2(portfolio.bestPair.pairIncrementalUplift)} pair uplift`
                : '1-mode leads'}
            </Badge>
          {/if}
        </Cluster>
      {/snippet}
    </PlateHeader>
    <PlateBody>
      <div class={styles.legendBar} role="list" aria-label="Solo mode legend">
        {#each pareto.modesPresent as mode (mode.archetype)}
          <span class={styles.legendItem} role="listitem">
            <i class={styles.modeDot} style:background={mode.color}></i>
            {mode.label}
          </span>
        {/each}
        {#if pareto.hasControls}
          <span class={styles.legendItem} role="listitem">
            <i class={styles.controlSwatch}></i>
            Control
          </span>
        {/if}
        {#if pareto.frontierLine.length >= 2}
          <span class={styles.legendItem} role="listitem">
            <i class={styles.frontierSwatch}></i>
            Cross-Mode Frontier
          </span>
        {/if}
      </div>
      <EChart
        option={chartOption}
        height="320px"
        ariaLabel="All solo modes SoloScore versus 1P BGG Pareto scatter plot"
        onPointClick={handlePointClick}
      />
    </PlateBody>

    {#if portfolio}
      <div class={styles.portfolioStrip} aria-label="Shared-box 1-mode versus 2-mode summary">
        <div class={styles.portfolioCell}>
          <div class={styles.portfolioHead}>
            <span class={styles.portfolioLabel}>1-Mode Best</span>
            <span class={['mono', styles.portfolioMetrics]}>
              <strong>{portfolio.bestSingle.soloBgg.toFixed(2)}</strong> 1P BGG · Box{' '}
              {portfolio.bestSingle.combinedBoxBgg.toFixed(2)}
            </span>
          </div>
          <div class={styles.portfolioTitle}>
            {humanSoloArchetype(portfolio.bestSingle.archetype)}
          </div>
          <div class={styles.portfolioSub} title={portfolio.bestSingle.label}>
            {formatSoloVariationSpec(portfolio.bestSingle.label).shortSummary}
          </div>
          <div class={styles.portfolioActions}>
            <button
              type="button"
              class={styles.jumpLink}
              onclick={() => onSelectConfig(portfolio.bestSingle.configId)}
            >
              Inspect {humanSoloArchetype(portfolio.bestSingle.archetype)}
            </button>
          </div>
        </div>

        {#if portfolio.bestPair}
          <div class={styles.portfolioCell}>
            <div class={styles.portfolioHead}>
              <span class={styles.portfolioLabel}>Best 2-Mode Box Pair</span>
              <span class={['mono', styles.portfolioMetrics]}>
                <strong>{portfolio.bestPair.pairSoloBgg.toFixed(2)}</strong> 1P BGG · Box{' '}
                {portfolio.bestPair.pairCombinedBoxBgg.toFixed(2)} ·{' '}
                <span
                  class={portfolio.bestPair.pairIncrementalUplift >= 0 ? 'delta-pos' : 'delta-neg'}
                >
                  {formatSoloSigned2(portfolio.bestPair.pairIncrementalUplift)} vs 1-mode
                </span>
              </span>
            </div>
            <div class={styles.portfolioTitle}>
              {humanSoloArchetype(portfolio.bestPair.firstArchetype)} +{' '}
              {humanSoloArchetype(portfolio.bestPair.secondArchetype)}
            </div>
            <div class={styles.portfolioSub}>
              {formatSoloVariationSpec(portfolio.bestPair.firstLabel).shortSummary} +{' '}
              {formatSoloVariationSpec(portfolio.bestPair.secondLabel).shortSummary}
            </div>
            <div class={styles.portfolioActions}>
              <button
                type="button"
                class={styles.jumpLink}
                onclick={() => onSelectConfig(portfolio.bestPair!.firstConfigId)}
              >
                Inspect {humanSoloArchetype(portfolio.bestPair.firstArchetype)}
              </button>
              <button
                type="button"
                class={styles.jumpLink}
                onclick={() => onSelectConfig(portfolio.bestPair!.secondConfigId)}
              >
                Inspect {humanSoloArchetype(portfolio.bestPair.secondArchetype)}
              </button>
              <span class={['mono', styles.overheadNote]}>
                −{portfolio.bestPair.pairRulesOverheadBgg.toFixed(2)} rulebook cost
              </span>
            </div>
          </div>
        {:else}
          <div class={styles.portfolioCell}>
            <span class={styles.portfolioLabel}>Best 2-Mode Box Pair</span>
            <span class={styles.overheadNote}>
              At least 2 distinct solo modes are needed to compare a 2-mode box pair.
            </span>
          </div>
        {/if}
      </div>
    {/if}
  </Plate>
{/if}
