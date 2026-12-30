import { For, Show } from 'solid-js';
import type { SoloSingleKnobSwap } from '~/lib/domain/solo';
import { formatSoloSigned2, formatSoloSignedPct1 } from '~/lib/domain/soloCharts';
import { formatSoloSwapValue, humanSoloSwapAxis } from '~/lib/domain/soloPareto';
import { Badge, DataTable, Plate, PlateBody, PlateHeader, TableScroll } from '~/ui';
import styles from './SoloSingleKnobSwapsPlate.module.css';

export interface SoloSingleKnobSwapsPlateProps {
  readonly swaps: readonly SoloSingleKnobSwap[];
  readonly onSelectConfig: (configId: string) => void;
}

export function SoloSingleKnobSwapsPlate(props: SoloSingleKnobSwapsPlateProps) {
  return (
    <Plate id="solo-single-knob-swaps" aria-label="Single-knob counterfactual swaps">
      <PlateHeader
        title="Single-Knob Swaps"
        controls={
          <Show when={props.swaps.length > 0}>
            <Badge>
              {props.swaps.length} {props.swaps.length === 1 ? 'neighbor' : 'neighbors'}
            </Badge>
          </Show>
        }
      />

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
    </Plate>
  );
}
