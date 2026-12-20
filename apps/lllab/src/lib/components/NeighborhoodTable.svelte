<script lang="ts">
  import {
    createSortedRowModel,
    createTable,
    rowSortingFeature,
    sortFns,
    tableFeatures,
    type ColumnDef,
    type SortingState,
  } from '@tanstack/svelte-table';
  import { ArrowUpDown } from '@lucide/svelte';
  import { readStorage, writeStorage } from '$lib/client/persisted.svelte';
  import { formatSigned, type NeighborEdge } from '$lib/domain/landscape';
  import { formatCompactAxisValue } from '$lib/domain/ruleset';

  interface Props {
    edges: readonly NeighborEdge[];
    onSelect: (key: string) => void;
    onHover?: (key: string | null) => void;
  }

  let { edges, onSelect, onHover }: Props = $props();

  const features = tableFeatures({
    rowSortingFeature,
    sortedRowModel: createSortedRowModel(),
    sortFns,
  });

  const columns: ColumnDef<typeof features, NeighborEdge>[] = [
    {
      id: 'change',
      header: '1-Edit Change',
      accessorFn: (e) => `${e.axisLabel}: ${e.toValue}`,
      enableSorting: true,
    },
    { id: 'dEb', header: 'ΔEB246', accessorFn: (e) => e.dEb },
    { id: 'dBgg', header: 'ΔBGG', accessorFn: (e) => e.dBgg },
    { id: 'dLoss', header: 'ΔLoss%', accessorFn: (e) => e.dLoss },
    { id: 'dTeach', header: 'ΔTeach', accessorFn: (e) => e.dTeach },
    { id: 'avgN', header: 'N', accessorFn: (e) => e.target.ai.avgN },
    { id: 'status', header: 'Status', accessorFn: (e) => (e.target.coherent && e.target.okAll ? 1 : 0) },
  ];

  const STORAGE_KEY = 'lllab-neighbors-sort-v1';
  let sorting = $state<SortingState>([{ id: 'dEb', desc: true }]);
  let hydrated = $state(false);

  $effect(() => {
    if (hydrated || typeof window === 'undefined') return;
    hydrated = true;
    const saved = readStorage<SortingState | null>(STORAGE_KEY, null);
    if (Array.isArray(saved) && saved.length > 0) sorting = saved;
  });

  $effect(() => {
    if (!hydrated || typeof window === 'undefined') return;
    writeStorage(STORAGE_KEY, sorting);
  });

  const table = createTable({
    features,
    columns,
    get data() {
      return [...edges];
    },
    state: {
      get sorting() {
        return sorting;
      },
    },
    onSortingChange: (updater) => {
      sorting = typeof updater === 'function' ? updater(sorting) : updater;
    },
  });

  function dClass(val: number, lowerGood = false): string {
    if (Math.abs(val) < 0.005) return 'delta-flat';
    return (lowerGood ? val < 0 : val > 0) ? 'delta-pos' : 'delta-neg';
  }
</script>

<div class="tbl-scroll">
  <table class="ledger">
    <thead>
      {#each table.getHeaderGroups() as group (group.id)}
        <tr>
          {#each group.headers as header (header.id)}
            {@const numeric = header.id !== 'change' && header.id !== 'status'}
            <th class:num={numeric}>
              <button
                type="button"
                class="sort-btn"
                onclick={header.column.getToggleSortingHandler()}
              >
                <span>{String(header.column.columnDef.header ?? '')}</span>
                <ArrowUpDown size={10} strokeWidth={1.8} />
              </button>
            </th>
          {/each}
        </tr>
      {/each}
    </thead>
    <tbody>
      {#each table.getRowModel().rows as row (row.original.target.key)}
        {@const e = row.original}
        {@const ghost = !e.target.coherent || !e.target.okAll}
        <tr
          class:is-ghost={ghost}
          onclick={() => onSelect(e.target.key)}
          onmouseenter={() => onHover?.(e.target.key)}
          onmouseleave={() => onHover?.(null)}
        >
          <td>
            <span class="ax-name">{e.axisLabel}</span>
            <span class="mono ax-swap">
              {formatCompactAxisValue(e.axis, e.fromValue)} → <strong>{formatCompactAxisValue(e.axis, e.toValue)}</strong>
            </span>
          </td>
          <td class="num {dClass(e.dEb)}">{formatSigned(e.dEb, 2)}</td>
          <td class="num {dClass(e.dBgg)}">{formatSigned(e.dBgg, 3)}</td>
          <td class="num {dClass(e.dLoss, true)}">{formatSigned(e.dLoss, 1)}</td>
          <td class="num {dClass(e.dTeach, true)}">{formatSigned(e.dTeach, 2)}m</td>
          <td class="num">{e.target.ai.avgN}</td>
          <td>
            {#if !e.target.coherent}
              <span class="mark-tag mark-tag-caution">incoh</span>
            {:else if !e.target.okAll}
              <span class="mark-tag mark-tag-caution">gate</span>
            {:else if e.target.jointParetoStd}
              <span class="mark-tag mark-tag-select">Pareto</span>
            {:else}
              <span class="ok-txt mono">pass</span>
            {/if}
          </td>
        </tr>
      {/each}
      {#if edges.length === 0}
        <tr>
          <td colspan={7} class="empty-row">No observed 1-edit neighbors for this configuration.</td>
        </tr>
      {/if}
    </tbody>
  </table>
</div>

<style>
  .tbl-scroll {
    max-height: 360px;
    overflow: auto;
  }

  .sort-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    letter-spacing: inherit;
    text-transform: inherit;
    cursor: pointer;
  }

  .ax-name {
    color: var(--ink-muted);
    margin-right: 6px;
    font-size: 11.5px;
  }

  .ax-swap {
    font-size: 11.5px;
  }

  .ok-txt {
    font-size: 10.5px;
    color: var(--ink-muted);
  }

  .empty-row {
    padding: 18px;
    text-align: center;
    color: var(--ink-muted);
    font-style: italic;
  }
</style>
