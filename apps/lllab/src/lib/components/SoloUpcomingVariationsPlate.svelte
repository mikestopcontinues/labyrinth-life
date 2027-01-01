<script lang="ts">
  import type { SoloRulesModeSpec } from '~/lib/domain/solo';
  import { DataTable, Plate, PlateHeader, TableScroll } from '~/ui/svelte';

  interface Props {
    readonly mode: SoloRulesModeSpec;
    readonly id?: string;
    readonly title?: string;
  }

  let { mode, id, title = 'Upcoming Variations' }: Props = $props();
</script>

{#if mode.upcomingWave3Variations.length > 0}
  <Plate {id} aria-label={`${mode.name} upcoming variations`}>
    <PlateHeader {title} />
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
          {#each mode.upcomingWave3Variations as item (item.name)}
            <tr>
              <td class="mono"><strong>{item.name}</strong></td>
              <td>{item.hypothesis}</td>
              <td>{item.targetMetric || '—'}</td>
            </tr>
          {/each}
        </tbody>
      </DataTable>
    </TableScroll>
  </Plate>
{/if}
