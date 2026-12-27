import type { ECElementEvent } from 'echarts/core';
import { createMemo, Show } from 'solid-js';
import { EChart } from '~/lib/components/EChart';
import {
  humanSoloArchetype,
  type SoloParetoFrontierResult,
  type SoloWavePoint,
} from '~/lib/domain/solo';
import {
  buildSoloConvergenceChartOption,
  buildSoloParetoChartOption,
} from '~/lib/domain/soloCharts';
import { Badge, Cluster, Plate, PlateBody, PlateHeader } from '~/ui';
import styles from '../SoloPage.module.css';

export interface SoloFrontierPlateProps {
  readonly archetype: string;
  readonly selectedConfigId: string;
  readonly variantCount: number;
  readonly pareto: SoloParetoFrontierResult;
  readonly convergence: readonly SoloWavePoint[];
  readonly bggShortLabel: string;
  readonly onSelectConfig: (configId: string) => void;
}

export function SoloFrontierPlate(props: SoloFrontierPlateProps) {
  const paretoChartOption = createMemo(() =>
    buildSoloParetoChartOption(props.pareto, props.selectedConfigId),
  );
  const convergenceChartOption = createMemo(() =>
    buildSoloConvergenceChartOption(props.convergence, props.bggShortLabel),
  );

  function handleParetoPointClick(params: ECElementEvent) {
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
    <Plate aria-label="Per-game Pareto frontier and wave convergence">
      <PlateHeader
        number="#03"
        title={`${humanSoloArchetype(props.archetype)} · Trade-Off Frontier & Convergence`}
        controls={
          <Cluster gap="xs">
            <Badge>{props.pareto.frontierLine.length} Pareto</Badge>
            <Badge>{props.variantCount} variants</Badge>
            <Show when={props.convergence.length > 0}>
              <Badge>
                {props.convergence.length} {props.convergence.length === 1 ? 'wave' : 'waves'}
              </Badge>
            </Show>
          </Cluster>
        }
      />
      <PlateBody>
        <div class={styles.analyticsGrid}>
          <div class={styles.chartCol}>
            <div class={styles.chartHead}>
              <span class="eyebrow">Pareto Frontier (SoloScore vs. {props.pareto.yLabel})</span>
              <div class={styles.legendRow}>
                <span class={styles.legendItem}>
                  <i class={styles.dotPareto} /> Pareto
                </span>
                <span class={styles.legendItem}>
                  <i class={styles.dotDominated} /> Dominated
                </span>
                <Show when={props.pareto.points.some((p) => p.isControl)}>
                  <span class={styles.legendItem}>
                    <i class={styles.dotControl} /> Control
                  </span>
                </Show>
              </div>
            </div>
            <EChart
              option={paretoChartOption()}
              height="260px"
              ariaLabel={`${humanSoloArchetype(props.archetype)} Pareto frontier scatter plot`}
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
                <Show when={props.convergence.some((p) => p.bestBgg !== null)}>
                  <span class={styles.legendItem}>
                    <i class={styles.legendBgg} /> {props.bggShortLabel}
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
              when={props.convergence.length >= 2}
              fallback={
                <div class={styles.chartEmpty}>
                  Single wave tested so far for {humanSoloArchetype(props.archetype)}.
                </div>
              }
            >
              <EChart
                option={convergenceChartOption()}
                height="260px"
                ariaLabel={`${humanSoloArchetype(props.archetype)} convergence across solo waves`}
              />
            </Show>
          </div>
        </div>
      </PlateBody>
    </Plate>
  );
}
