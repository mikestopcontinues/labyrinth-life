import { For, Show } from 'solid-js';
import type { SoloRulesModeSpec } from '~/lib/domain/solo';
import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
import { Badge, DataTable, Plate, PlateHeader, TableScroll } from '~/ui';
import styles from './SoloVariationsPlates.module.css';

function statusTone(status: string): 'accent' | 'caution' | undefined {
  const lower = status.toLowerCase();
  if (lower === 'champion' || lower === 'winner' || lower === 'active') return 'accent';
  if (lower === 'control' || lower === 'retired') return 'caution';
  return undefined;
}

export interface SoloVariationsPlateProps {
  readonly mode: SoloRulesModeSpec;
  readonly id?: string;
  readonly title?: string;
}

export function SoloEvaluatedVariationsPlate(props: SoloVariationsPlateProps) {
  return (
    <Show when={props.mode.evaluatedVariations.length > 0}>
      <Plate id={props.id} aria-label={`${props.mode.name} evaluated variations`}>
        <PlateHeader title={props.title ?? 'Evaluated Variations'} />
        <TableScroll>
          <DataTable>
            <thead>
              <tr>
                <th>Variant</th>
                <th>Wave</th>
                <th>Status</th>
                <th>Change</th>
                <th>Finding</th>
              </tr>
            </thead>
            <tbody>
              <For each={props.mode.evaluatedVariations} keyed={(v) => `${v.wave}:${v.label}`}>
                {(item) => {
                  const spec = formatSoloVariationSpec(item().label);
                  return (
                    <tr>
                      <td class={styles.variantCol} title={item().label}>
                        <strong>{spec.headline}</strong>
                      </td>
                      <td class={`mono ${styles.waveCol}`}>{item().wave || '—'}</td>
                      <td>
                        <Badge tone={statusTone(item().status)}>{item().status}</Badge>
                      </td>
                      <td>{item().change}</td>
                      <td>{item().finding}</td>
                    </tr>
                  );
                }}
              </For>
            </tbody>
          </DataTable>
        </TableScroll>
      </Plate>
    </Show>
  );
}

export function SoloUpcomingVariationsPlate(props: SoloVariationsPlateProps) {
  return (
    <Show when={props.mode.upcomingWave3Variations.length > 0}>
      <Plate id={props.id} aria-label={`${props.mode.name} upcoming variations`}>
        <PlateHeader title={props.title ?? 'Upcoming Variations'} />
        <TableScroll>
          <DataTable>
            <thead>
              <tr>
                <th>Variation</th>
                <th>Hypothesis</th>
                <th>Target</th>
              </tr>
            </thead>
            <tbody>
              <For each={props.mode.upcomingWave3Variations} keyed={(u) => u.name}>
                {(item) => (
                  <tr>
                    <td class="mono">
                      <strong>{item().name}</strong>
                    </td>
                    <td>{item().hypothesis}</td>
                    <td>{item().targetMetric || '—'}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </DataTable>
        </TableScroll>
      </Plate>
    </Show>
  );
}
