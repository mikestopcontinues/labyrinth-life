import type { ECElementEvent } from 'echarts/core';
import { createMemo, For, Show } from 'solid-js';
import { EChart } from '~/lib/components/EChart';
import {
  formatSoloDeckMode,
  humanSoloArchetype,
  type LiveSharedBoxPortfolio,
  type SoloConfigEntry,
} from '~/lib/domain/solo';
import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
import { formatSoloSigned2 } from '~/lib/domain/soloCharts';
import { buildAllModesSoloParetoOption, computeAllModesSoloPareto } from '~/lib/domain/soloPareto';
import { Badge, Cluster, Plate, PlateBody, PlateHeader } from '~/ui';
import styles from './SoloAllModesParetoPlate.module.css';

export interface SoloAllModesParetoPlateProps {
  readonly configs: readonly SoloConfigEntry[];
  readonly selectedConfigId: string;
  readonly portfolio: LiveSharedBoxPortfolio | null;
  readonly deckMode?: string | null;
  readonly onSelectConfig: (configId: string) => void;
}

export function SoloAllModesParetoPlate(props: SoloAllModesParetoPlateProps) {
  const pareto = createMemo(() => computeAllModesSoloPareto(props.configs));
  const chartOption = createMemo(() =>
    buildAllModesSoloParetoOption(pareto(), props.selectedConfigId),
  );

  function handlePointClick(params: ECElementEvent) {
    const datum = params.data;
    if (
      typeof datum === 'object' &&
      datum !== null &&
      'configId' in datum &&
      typeof datum.configId === 'string'
    ) {
      props.onSelectConfig(datum.configId);
    }
  }

  return (
    <Show when={pareto().points.length > 0}>
      <Plate id="solo-all-modes-pareto" aria-label="All-modes solo Pareto scatter">
        <PlateHeader
          title="All Modes · SoloScore vs. 1P BGG"
          controls={
            <Cluster gap="xs">
              <Show when={formatSoloDeckMode(props.deckMode)}>
                {(deckMode) => <Badge tone="baseline">{deckMode()}</Badge>}
              </Show>
              <Badge>{pareto().frontierLine.length} Pareto</Badge>
              <Badge>{pareto().points.length} tested</Badge>
              <Show when={props.portfolio?.bestPair}>
                {(pair) => (
                  <Badge tone={pair().recommendedTwoModes ? 'accent' : 'caution'}>
                    {pair().pairIncrementalUplift > 0
                      ? `${formatSoloSigned2(pair().pairIncrementalUplift)} pair uplift`
                      : '1-mode leads'}
                  </Badge>
                )}
              </Show>
            </Cluster>
          }
        />
        <PlateBody>
          <div class={styles.legendBar} role="list" aria-label="Solo mode legend">
            <For each={pareto().modesPresent} keyed={(m) => m.archetype}>
              {(mode) => (
                <span class={styles.legendItem} role="listitem">
                  <i class={styles.modeDot} style={{ background: mode().color }} />
                  {mode().label}
                </span>
              )}
            </For>
            <Show when={pareto().hasControls}>
              <span class={styles.legendItem} role="listitem">
                <i class={styles.controlSwatch} />
                Control
              </span>
            </Show>
            <Show when={pareto().frontierLine.length >= 2}>
              <span class={styles.legendItem} role="listitem">
                <i class={styles.frontierSwatch} />
                Cross-Mode Frontier
              </span>
            </Show>
          </div>
          <EChart
            option={chartOption()}
            height="320px"
            ariaLabel="All solo modes SoloScore versus 1P BGG Pareto scatter plot"
            onPointClick={handlePointClick}
          />
        </PlateBody>

        <Show when={props.portfolio}>
          {(port) => (
            <div class={styles.portfolioStrip} aria-label="Shared-box 1-mode versus 2-mode summary">
              <div class={styles.portfolioCell}>
                <div class={styles.portfolioHead}>
                  <span class={styles.portfolioLabel}>1-Mode Best</span>
                  <span class={`mono ${styles.portfolioMetrics}`}>
                    <strong>{port().bestSingle.soloBgg.toFixed(2)}</strong> 1P BGG · Box{' '}
                    {port().bestSingle.combinedBoxBgg.toFixed(2)}
                  </span>
                </div>
                <div class={styles.portfolioTitle}>
                  {humanSoloArchetype(port().bestSingle.archetype)}
                </div>
                <div class={styles.portfolioSub} title={port().bestSingle.label}>
                  {formatSoloVariationSpec(port().bestSingle.label).shortSummary}
                </div>
                <div class={styles.portfolioActions}>
                  <button
                    type="button"
                    class={styles.jumpLink}
                    onClick={() => props.onSelectConfig(port().bestSingle.configId)}
                  >
                    Inspect {humanSoloArchetype(port().bestSingle.archetype)}
                  </button>
                </div>
              </div>

              <Show
                when={port().bestPair}
                fallback={
                  <div class={styles.portfolioCell}>
                    <span class={styles.portfolioLabel}>Best 2-Mode Box Pair</span>
                    <span class={styles.overheadNote}>
                      At least 2 distinct solo modes are needed to compare a 2-mode box pair.
                    </span>
                  </div>
                }
              >
                {(pair) => (
                  <div class={styles.portfolioCell}>
                    <div class={styles.portfolioHead}>
                      <span class={styles.portfolioLabel}>Best 2-Mode Box Pair</span>
                      <span class={`mono ${styles.portfolioMetrics}`}>
                        <strong>{pair().pairSoloBgg.toFixed(2)}</strong> 1P BGG · Box{' '}
                        {pair().pairCombinedBoxBgg.toFixed(2)} ·{' '}
                        <span class={pair().pairIncrementalUplift >= 0 ? 'delta-pos' : 'delta-neg'}>
                          {formatSoloSigned2(pair().pairIncrementalUplift)} vs 1-mode
                        </span>
                      </span>
                    </div>
                    <div class={styles.portfolioTitle}>
                      {humanSoloArchetype(pair().firstArchetype)} +{' '}
                      {humanSoloArchetype(pair().secondArchetype)}
                    </div>
                    <div class={styles.portfolioSub}>
                      {formatSoloVariationSpec(pair().firstLabel).shortSummary} +{' '}
                      {formatSoloVariationSpec(pair().secondLabel).shortSummary}
                    </div>
                    <div class={styles.portfolioActions}>
                      <button
                        type="button"
                        class={styles.jumpLink}
                        onClick={() => props.onSelectConfig(pair().firstConfigId)}
                      >
                        Inspect {humanSoloArchetype(pair().firstArchetype)}
                      </button>
                      <button
                        type="button"
                        class={styles.jumpLink}
                        onClick={() => props.onSelectConfig(pair().secondConfigId)}
                      >
                        Inspect {humanSoloArchetype(pair().secondArchetype)}
                      </button>
                      <span class={`mono ${styles.overheadNote}`}>
                        −{pair().pairRulesOverheadBgg.toFixed(2)} rulebook cost
                      </span>
                    </div>
                  </div>
                )}
              </Show>
            </div>
          )}
        </Show>
      </Plate>
    </Show>
  );
}
