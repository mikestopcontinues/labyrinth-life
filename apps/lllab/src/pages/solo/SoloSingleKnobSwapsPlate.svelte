<script lang="ts">
  import type { SoloSingleKnobSwap } from '~/lib/domain/solo';
  import { formatSoloSigned2, formatSoloSignedPct1 } from '~/lib/domain/soloCharts';
  import { formatSoloSwapValue, humanSoloSwapAxis } from '~/lib/domain/soloPareto';
  import type { SoloTunerAxis, SoloTunerOption } from '~/lib/domain/soloTunerSchemas';
  import {
    Badge,
    Button,
    DataTable,
    Plate,
    PlateBody,
    PlateHeader,
    TableScroll,
  } from '~/ui/svelte';
  import styles from './SoloSingleKnobSwapsPlate.module.css';
  import type { SoloTunerMetric } from './soloTunerTypes';

  interface Props {
    readonly swaps: readonly SoloSingleKnobSwap[];
    readonly tunerAxes?: readonly SoloTunerAxis[];
    readonly metric?: SoloTunerMetric;
    readonly onChangeMetric?: (metric: SoloTunerMetric) => void;
    readonly onSelectConfig: (configId: string) => void;
    readonly onSelectTunerOption?: (axisName: string, opt: SoloTunerOption) => void;
  }

  let {
    swaps,
    tunerAxes,
    metric = 'soloScore',
    onChangeMetric,
    onSelectConfig,
    onSelectTunerOption,
  }: Props = $props();

  interface LadderRow {
    readonly axisName: string;
    readonly axisLabel: string;
    readonly fromLabel: string;
    readonly option: SoloTunerOption;
  }

  const tunerRows = $derived.by<readonly LadderRow[]>(() => {
    if (!tunerAxes || tunerAxes.length === 0) return [];
    const rows: LadderRow[] = [];
    for (const ax of tunerAxes) {
      const curOpt = ax.options.find((o) => o.isCurrent);
      const fromLabel = curOpt?.label ?? ax.currentValue;
      for (const opt of ax.options) {
        if (opt.isCurrent || !opt.coherent) continue;
        rows.push({ axisName: ax.name, axisLabel: ax.label, fromLabel, option: opt });
      }
    }
    return rows.toSorted((a, b) => {
      const da =
        metric === 'soloBgg'
          ? (a.option.deltaSoloBgg ?? -Infinity)
          : (a.option.deltaSoloScore ?? -Infinity);
      const db =
        metric === 'soloBgg'
          ? (b.option.deltaSoloBgg ?? -Infinity)
          : (b.option.deltaSoloScore ?? -Infinity);
      return db - da || a.axisLabel.localeCompare(b.axisLabel);
    });
  });

  const usingTuner = $derived(tunerRows.length > 0 && Boolean(onSelectTunerOption));
  const rowCount = $derived(usingTuner ? tunerRows.length : swaps.length);
</script>

<Plate id="solo-single-knob-swaps" aria-label="Single-knob counterfactual swaps">
  <PlateHeader title="Single-Knob Swaps">
    {#snippet controls()}
      <div style="display: inline-flex; align-items: center; gap: 6px;">
        {#if usingTuner && onChangeMetric}
          <Button active={metric === 'soloScore'} onclick={() => onChangeMetric('soloScore')}>
            SoloScore
          </Button>
          <Button active={metric === 'soloBgg'} onclick={() => onChangeMetric('soloBgg')}>
            1P BGG
          </Button>
        {/if}
        {#if rowCount > 0}
          <Badge>{rowCount} {rowCount === 1 ? 'neighbor' : 'neighbors'}</Badge>
        {/if}
      </div>
    {/snippet}
  </PlateHeader>

  {#if usingTuner}
    <TableScroll>
      <DataTable interactive>
        <thead>
          <tr>
            <th>Axis</th>
            <th>Current → Option</th>
            <th>Evidence</th>
            <th class="num">Δ SoloScore</th>
            <th class="num">Δ 1P BGG</th>
            <th class="num">Δ Win%</th>
          </tr>
        </thead>
        <tbody>
          {#each tunerRows as row (`${row.axisName}:${row.option.value}`)}
            <tr
              tabindex={0}
              aria-label={`Jump to ${row.axisLabel} ${row.option.label}`}
              onclick={() => onSelectTunerOption?.(row.axisName, row.option)}
              onkeydown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  onSelectTunerOption?.(row.axisName, row.option);
                }
              }}
            >
              <td><strong>{row.axisLabel}</strong></td>
              <td class={styles.transitionCell}>
                <span class="mono">{row.fromLabel}</span>
                <span class={styles.arrow} aria-hidden="true">→</span>
                <span class="mono">{row.option.label}</span>
                {#if !row.option.activeInSweep}
                  {' '}
                  <Badge tone="caution">off grid</Badge>
                {/if}
              </td>
              <td>
                <Badge
                  tone={
                    row.option.fidelity === 'high'
                      ? 'accent'
                      : row.option.fidelity === 'surrogate'
                        ? 'caution'
                        : 'neutral'
                  }
                >
                  {row.option.fidelity === 'high'
                    ? 'High'
                    : row.option.fidelity === 'screen'
                      ? 'Screen'
                      : 'Surrogate'}
                </Badge>
              </td>
              <td class="num">
                {#if row.option.deltaSoloScore !== null && row.option.deltaSoloScore !== undefined}
                  <strong class={row.option.deltaSoloScore >= 0 ? 'delta-pos' : 'delta-neg'}>
                    {formatSoloSigned2(row.option.deltaSoloScore)}
                  </strong>
                {:else}
                  —
                {/if}
              </td>
              <td class="num">
                {#if row.option.deltaSoloBgg !== null && row.option.deltaSoloBgg !== undefined}
                  <span class={row.option.deltaSoloBgg >= 0 ? 'delta-pos' : 'delta-neg'}>
                    {formatSoloSigned2(row.option.deltaSoloBgg)}
                  </span>
                {:else}
                  —
                {/if}
              </td>
              <td class="num">
                {#if row.option.deltaWinRate !== null && row.option.deltaWinRate !== undefined}
                  <span class={row.option.deltaWinRate >= 0 ? 'delta-pos' : 'delta-neg'}>
                    {formatSoloSignedPct1(row.option.deltaWinRate)}
                  </span>
                {:else}
                  —
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </DataTable>
    </TableScroll>
  {:else if swaps.length > 0}
    <TableScroll>
      <DataTable interactive>
        <thead>
          <tr>
            <th>Axis</th>
            <th>Current → Neighbor</th>
            <th class="num">Δ SoloScore</th>
            <th class="num">Δ 1P BGG</th>
            <th class="num">Δ Win%</th>
          </tr>
        </thead>
        <tbody>
          {#each swaps as swap (`${swap.axis}:${swap.neighborConfigId}`)}
            <tr
              tabindex={0}
              aria-label={`Jump to ${humanSoloSwapAxis(swap.axis)} ${formatSoloSwapValue(swap.toValue)}`}
              onclick={() => onSelectConfig(swap.neighborConfigId)}
              onkeydown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  onSelectConfig(swap.neighborConfigId);
                }
              }}
            >
              <td title={swap.axis}><strong>{humanSoloSwapAxis(swap.axis)}</strong></td>
              <td class={styles.transitionCell}>
                <span class="mono">{formatSoloSwapValue(swap.fromValue)}</span>
                <span class={styles.arrow} aria-hidden="true">→</span>
                <span class="mono">{formatSoloSwapValue(swap.toValue)}</span>
                {#if swap.neighborIsControl}
                  {' '}
                  <Badge tone="caution">control</Badge>
                {/if}
              </td>
              <td class="num">
                <strong class={swap.deltaSoloScore >= 0 ? 'delta-pos' : 'delta-neg'}>
                  {formatSoloSigned2(swap.deltaSoloScore)}
                </strong>
              </td>
              <td class="num">
                {#if swap.deltaSoloBgg !== null}
                  <span class={swap.deltaSoloBgg >= 0 ? 'delta-pos' : 'delta-neg'}>
                    {formatSoloSigned2(swap.deltaSoloBgg)}
                  </span>
                {:else}
                  —
                {/if}
              </td>
              <td class="num">
                {#if swap.deltaWinRate !== null}
                  <span class={swap.deltaWinRate >= 0 ? 'delta-pos' : 'delta-neg'}>
                    {formatSoloSignedPct1(swap.deltaWinRate)}
                  </span>
                {:else}
                  —
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </DataTable>
    </TableScroll>
  {:else}
    <PlateBody>
      <p class={styles.emptyNote}>No exact 1-knob neighbors in this wave.</p>
    </PlateBody>
  {/if}
</Plate>
