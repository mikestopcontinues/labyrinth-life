<script lang="ts">
  import type { SoloRulesModeSpec } from '~/lib/domain/solo';
  import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
  import { Badge, DataTable, Plate, PlateHeader, TableScroll } from '~/ui/svelte';
  import styles from './SoloVariationsPlates.module.css';

  interface Props {
    readonly mode: SoloRulesModeSpec;
    readonly id?: string;
    readonly title?: string;
  }

  let { mode, id, title = 'Evaluated Variations' }: Props = $props();

  function statusTone(status: string): 'accent' | 'caution' | undefined {
    const lower = status.toLowerCase();
    if (lower === 'champion' || lower === 'winner' || lower === 'active') return 'accent';
    if (lower === 'control' || lower === 'retired') return 'caution';
    return undefined;
  }
</script>

{#if mode.evaluatedVariations.length > 0}
  <Plate {id} aria-label={`${mode.name} evaluated variations`}>
    <PlateHeader {title} />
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
          {#each mode.evaluatedVariations as item (`${item.wave}:${item.label}`)}
            <tr>
              <td class={styles.variantCol} title={item.label}>
                <strong>{formatSoloVariationSpec(item.label).headline}</strong>
              </td>
              <td class={['mono', styles.waveCol]}>{item.wave || '—'}</td>
              <td><Badge tone={statusTone(item.status)}>{item.status}</Badge></td>
              <td>{item.change}</td>
              <td>{item.finding}</td>
            </tr>
          {/each}
        </tbody>
      </DataTable>
    </TableScroll>
  </Plate>
{/if}
