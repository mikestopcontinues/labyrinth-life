import { createMemo, For, Show } from 'solid-js';
import type { SoloSingleKnobSwap } from '~/lib/domain/solo';
import { formatSoloSigned2, formatSoloSignedPct1 } from '~/lib/domain/soloCharts';
import { formatSoloSwapValue, humanSoloSwapAxis } from '~/lib/domain/soloPareto';
import type { SoloTunerAxis, SoloTunerOption } from '~/lib/domain/soloTunerSchemas';
import { Badge, Button, DataTable, Plate, PlateBody, PlateHeader, TableScroll } from '~/ui';
import type { SoloTunerMetric } from './SoloRulesetSentence';
import styles from './SoloSingleKnobSwapsPlate.module.css';

export interface SoloSingleKnobSwapsPlateProps {
  readonly swaps: readonly SoloSingleKnobSwap[];
  readonly tunerAxes?: readonly SoloTunerAxis[];
  readonly metric?: SoloTunerMetric;
  readonly onChangeMetric?: (metric: SoloTunerMetric) => void;
  readonly onSelectConfig: (configId: string) => void;
  readonly onSelectTunerOption?: (axisName: string, opt: SoloTunerOption) => void;
}

interface LadderRow {
  readonly axisName: string;
  readonly axisLabel: string;
  readonly fromLabel: string;
  readonly option: SoloTunerOption;
}

export function SoloSingleKnobSwapsPlate(props: SoloSingleKnobSwapsPlateProps) {
  const activeMetric = () => props.metric ?? 'soloScore';

  const tunerRows = createMemo<readonly LadderRow[]>(() => {
    const axes = props.tunerAxes;
    if (!axes || axes.length === 0) return [];
    const rows: LadderRow[] = [];
    for (const ax of axes) {
      const curOpt = ax.options.find((o) => o.isCurrent);
      const fromLabel = curOpt?.label ?? ax.currentValue;
      for (const opt of ax.options) {
        if (opt.isCurrent || !opt.coherent) continue;
        rows.push({ axisName: ax.name, axisLabel: ax.label, fromLabel, option: opt });
      }
    }
    return rows.toSorted((a, b) => {
      const da =
        activeMetric() === 'soloBgg'
          ? (a.option.deltaSoloBgg ?? -Infinity)
          : (a.option.deltaSoloScore ?? -Infinity);
      const db =
        activeMetric() === 'soloBgg'
          ? (b.option.deltaSoloBgg ?? -Infinity)
          : (b.option.deltaSoloScore ?? -Infinity);
      return db - da || a.axisLabel.localeCompare(b.axisLabel);
    });
  });

  const usingTuner = () => tunerRows().length > 0 && Boolean(props.onSelectTunerOption);

  return (
    <Plate id="solo-single-knob-swaps" aria-label="Single-knob counterfactual swaps">
      <PlateHeader
        title="Single-Knob Swaps"
        controls={
          <div style={{ display: 'inline-flex', 'align-items': 'center', gap: '6px' }}>
            <Show when={usingTuner() && props.onChangeMetric}>
              <Button
                active={activeMetric() === 'soloScore'}
                onClick={() => props.onChangeMetric?.('soloScore')}
              >
                SoloScore
              </Button>
              <Button
                active={activeMetric() === 'soloBgg'}
                onClick={() => props.onChangeMetric?.('soloBgg')}
              >
                1P BGG
              </Button>
            </Show>
            <Show when={usingTuner() || props.swaps.length > 0}>
              <Badge>
                {usingTuner() ? tunerRows().length : props.swaps.length}{' '}
                {(usingTuner() ? tunerRows().length : props.swaps.length) === 1
                  ? 'neighbor'
                  : 'neighbors'}
              </Badge>
            </Show>
          </div>
        }
      />

      <Show
        when={usingTuner()}
        fallback={
          <Show
            when={props.swaps.length > 0}
            fallback={
              <PlateBody>
                <p class={styles.emptyNote}>No exact 1-knob neighbors in this wave.</p>
              </PlateBody>
            }
          >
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
                  <For each={props.swaps} keyed={(swap) => `${swap.axis}:${swap.neighborConfigId}`}>
                    {(swap) => (
                      <tr
                        tabindex={0}
                        aria-label={`Jump to ${humanSoloSwapAxis(swap().axis)} ${formatSoloSwapValue(swap().toValue)}`}
                        onClick={() => props.onSelectConfig(swap().neighborConfigId)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter' || e.key === ' ') {
                            e.preventDefault();
                            props.onSelectConfig(swap().neighborConfigId);
                          }
                        }}
                      >
                        <td title={swap().axis}>
                          <strong>{humanSoloSwapAxis(swap().axis)}</strong>
                        </td>
                        <td class={styles.transitionCell}>
                          <span class="mono">{formatSoloSwapValue(swap().fromValue)}</span>
                          <span class={styles.arrow} aria-hidden="true">
                            →
                          </span>
                          <span class="mono">{formatSoloSwapValue(swap().toValue)}</span>
                          <Show when={swap().neighborIsControl}>
                            {' '}
                            <Badge tone="caution">control</Badge>
                          </Show>
                        </td>
                        <td class="num">
                          <strong class={swap().deltaSoloScore >= 0 ? 'delta-pos' : 'delta-neg'}>
                            {formatSoloSigned2(swap().deltaSoloScore)}
                          </strong>
                        </td>
                        <td class="num">
                          <Show when={swap().deltaSoloBgg !== null} fallback="—">
                            <span class={swap().deltaSoloBgg! >= 0 ? 'delta-pos' : 'delta-neg'}>
                              {formatSoloSigned2(swap().deltaSoloBgg!)}
                            </span>
                          </Show>
                        </td>
                        <td class="num">
                          <Show when={swap().deltaWinRate !== null} fallback="—">
                            <span class={swap().deltaWinRate! >= 0 ? 'delta-pos' : 'delta-neg'}>
                              {formatSoloSignedPct1(swap().deltaWinRate!)}
                            </span>
                          </Show>
                        </td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </DataTable>
            </TableScroll>
          </Show>
        }
      >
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
              <For each={tunerRows()} keyed={(r) => `${r.axisName}:${r.option.value}`}>
                {(row) => (
                  <tr
                    tabindex={0}
                    aria-label={`Jump to ${row().axisLabel} ${row().option.label}`}
                    onClick={() => props.onSelectTunerOption?.(row().axisName, row().option)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault();
                        props.onSelectTunerOption?.(row().axisName, row().option);
                      }
                    }}
                  >
                    <td>
                      <strong>{row().axisLabel}</strong>
                    </td>
                    <td class={styles.transitionCell}>
                      <span class="mono">{row().fromLabel}</span>
                      <span class={styles.arrow} aria-hidden="true">
                        →
                      </span>
                      <span class="mono">{row().option.label}</span>
                      <Show when={!row().option.activeInSweep}>
                        {' '}
                        <Badge tone="caution">off grid</Badge>
                      </Show>
                    </td>
                    <td>
                      <Badge
                        tone={
                          row().option.fidelity === 'high'
                            ? 'accent'
                            : row().option.fidelity === 'surrogate'
                              ? 'caution'
                              : 'neutral'
                        }
                      >
                        {row().option.fidelity === 'high'
                          ? 'High'
                          : row().option.fidelity === 'screen'
                            ? 'Screen'
                            : 'Surrogate'}
                      </Badge>
                    </td>
                    <td class="num">
                      <Show
                        when={
                          row().option.deltaSoloScore !== null &&
                          row().option.deltaSoloScore !== undefined
                        }
                        fallback="—"
                      >
                        <strong
                          class={row().option.deltaSoloScore! >= 0 ? 'delta-pos' : 'delta-neg'}
                        >
                          {formatSoloSigned2(row().option.deltaSoloScore!)}
                        </strong>
                      </Show>
                    </td>
                    <td class="num">
                      <Show
                        when={
                          row().option.deltaSoloBgg !== null &&
                          row().option.deltaSoloBgg !== undefined
                        }
                        fallback="—"
                      >
                        <span class={row().option.deltaSoloBgg! >= 0 ? 'delta-pos' : 'delta-neg'}>
                          {formatSoloSigned2(row().option.deltaSoloBgg!)}
                        </span>
                      </Show>
                    </td>
                    <td class="num">
                      <Show
                        when={
                          row().option.deltaWinRate !== null &&
                          row().option.deltaWinRate !== undefined
                        }
                        fallback="—"
                      >
                        <span class={row().option.deltaWinRate! >= 0 ? 'delta-pos' : 'delta-neg'}>
                          {formatSoloSignedPct1(row().option.deltaWinRate!)}
                        </span>
                      </Show>
                    </td>
                  </tr>
                )}
              </For>
            </tbody>
          </DataTable>
        </TableScroll>
      </Show>
    </Plate>
  );
}
