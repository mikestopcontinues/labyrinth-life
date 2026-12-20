<script lang="ts">
  import {
    columnFilteringFeature,
    createFilteredRowModel,
    createPaginatedRowModel,
    createSortedRowModel,
    createTable,
    filterFns,
    globalFilteringFeature,
    rowPaginationFeature,
    rowSortingFeature,
    sortFns,
    tableFeatures,
    type ColumnDef,
    type PaginationState,
    type SortingState,
  } from '@tanstack/svelte-table';
  import { ArrowUpDown, Search } from '@lucide/svelte';
  import { readStorage, writeStorage } from '$lib/client/persisted.svelte';
  import { isZeroTensionHazard } from '$lib/domain/ruleset';
  import type { JointRecord } from '$lib/domain/schemas';

  interface Props {
    records: readonly JointRecord[];
    selectedKey: string;
    baselineKey: string | null;
    onSelect: (key: string) => void;
    pageSize?: number;
  }

  let { records, selectedKey, baselineKey, onSelect, pageSize = 25 }: Props = $props();

  const features = tableFeatures({
    columnFilteringFeature,
    globalFilteringFeature,
    rowSortingFeature,
    rowPaginationFeature,
    filteredRowModel: createFilteredRowModel(),
    sortedRowModel: createSortedRowModel(),
    paginatedRowModel: createPaginatedRowModel(),
    filterFns,
    sortFns,
  });

  const columns: ColumnDef<typeof features, JointRecord>[] = [
    { id: 'label', header: 'Ruleset', accessorFn: (r) => r.label },
    { id: 'eb246', header: 'EB246', accessorFn: (r) => r.ai.eb246 },
    { id: 'raw', header: 'Raw', accessorFn: (r) => r.ai.raw },
    { id: 'avgN', header: 'N', accessorFn: (r) => r.ai.avgN },
    { id: 'coalition', header: 'BGG', accessorFn: (r) => r.audience.coalition },
    { id: 'lossPct', header: 'Loss%', accessorFn: (r) => r.ai.lossPct },
    { id: 'ded', header: 'DEd', accessorFn: (r) => r.ai.ded },
    { id: 'teachMin', header: 'Teach', accessorFn: (r) => r.audience.teachMin },
    { id: 'turns', header: 'Turns', accessorFn: (r) => r.ai.turns },
    { id: 'jointScore', header: 'Joint*', accessorFn: (r) => r.jointScore },
  ];

  const STORAGE_KEY = 'lllab-ledger-state-v1';

  let sorting = $state<SortingState>([{ id: 'eb246', desc: true }]);
  let globalFilter = $state<string>('');
  let pageIndex = $state<number>(0);
  let hydrated = $state(false);

  $effect(() => {
    if (hydrated || typeof window === 'undefined') return;
    hydrated = true;
    const saved = readStorage<{
      sorting?: SortingState;
      globalFilter?: string;
      pageIndex?: number;
    } | null>(STORAGE_KEY, null);
    if (saved) {
      if (Array.isArray(saved.sorting) && saved.sorting.length > 0) sorting = saved.sorting;
      if (typeof saved.globalFilter === 'string') globalFilter = saved.globalFilter;
      if (typeof saved.pageIndex === 'number' && saved.pageIndex >= 0) pageIndex = saved.pageIndex;
    }
  });

  $effect(() => {
    if (!hydrated || typeof window === 'undefined') return;
    writeStorage(STORAGE_KEY, { sorting, globalFilter, pageIndex });
  });

  const pagination = $derived<PaginationState>({ pageIndex, pageSize });

  const table = createTable({
    features,
    columns,
    get data() {
      return [...records];
    },
    state: {
      get sorting() {
        return sorting;
      },
      get globalFilter() {
        return globalFilter;
      },
      get pagination() {
        return pagination;
      },
    },
    onSortingChange: (updater) => {
      sorting = typeof updater === 'function' ? updater(sorting) : updater;
    },
    onGlobalFilterChange: (updater) => {
      globalFilter = typeof updater === 'function' ? updater(globalFilter) : updater;
      pageIndex = 0;
    },
    onPaginationChange: (updater) => {
      const next = typeof updater === 'function' ? updater(pagination) : updater;
      pageIndex = next.pageIndex;
    },
  });

  const pageCount = $derived(table.getPageCount());
  const curPage = $derived(pagination.pageIndex + 1);
  const totalFiltered = $derived(table.getFilteredRowModel().rows.length);
</script>

<div class="ledger-wrap">
  <div class="ledger-bar">
    <label class="search-box">
      <Search size={13} strokeWidth={1.8} />
      <input
        id="ledger-search"
        name="ledgerSearch"
        type="search"
        bind:value={globalFilter}
        placeholder="Filter rulesets (e.g. pm9, dead-end, deviance, W3)…"
      />
    </label>
    <span class="mono bar-meta">
      {totalFiltered.toLocaleString()} / {records.length.toLocaleString()} configs · *Joint is reference only
    </span>
  </div>

  <div class="tbl-scroll">
    <table class="ledger">
      <thead>
        {#each table.getHeaderGroups() as group (group.id)}
          <tr>
            {#each group.headers as header (header.id)}
              {@const numeric = header.id !== 'label'}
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
        {#each table.getRowModel().rows as row (row.original.key)}
          {@const r = row.original}
          {@const isSel = r.key === selectedKey}
          {@const isBase = baselineKey === r.key}
          {@const isGhost = !r.coherent || !r.okAll}
          <tr
            class:is-selected={isSel}
            class:is-baseline={isBase && !isSel}
            class:is-ghost={isGhost}
            onclick={() => onSelect(r.key)}
          >
            <td class="label-cell">
              <span class="lbl-main">{r.label}</span>
              <span class="lbl-flags">
                {#if r.jointParetoStd}
                  <span class="mark-tag mark-tag-select">Pareto</span>
                {/if}
                {#if isZeroTensionHazard(r.axes.hazards)}
                  <span class="mark-tag mark-tag-caution">no tension</span>
                {/if}
                {#if !r.coherent}
                  <span class="mark-tag mark-tag-caution">incoh</span>
                {:else if !r.okAll}
                  <span class="mark-tag mark-tag-caution">gate</span>
                {/if}
                {#if r.tags.length > 0}
                  <span class="mono tag-tiny">{r.tags.join(' ')}</span>
                {/if}
              </span>
            </td>
            <td class="num"><strong>{r.ai.eb246.toFixed(2)}</strong></td>
            <td class="num">{r.ai.raw.toFixed(1)}</td>
            <td class="num" class:low-n={r.ai.avgN <= 36}>{r.ai.avgN}</td>
            <td class="num">{r.audience.coalition.toFixed(3)}</td>
            <td class="num">{r.ai.lossPct.toFixed(1)}%</td>
            <td class="num">{r.ai.ded.toFixed(2)}</td>
            <td class="num">{r.audience.teachMin.toFixed(1)}m</td>
            <td class="num">{r.ai.turns.toFixed(1)}</td>
            <td class="num muted-col">{r.jointScore.toFixed(2)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>

  <div class="pager">
    <span class="mono">Page {curPage} of {Math.max(1, pageCount)}</span>
    <div class="pager-btns">
      <button
        type="button"
        class="btn"
        disabled={!table.getCanPreviousPage()}
        onclick={() => table.previousPage()}
      >
        Prev
      </button>
      <button
        type="button"
        class="btn"
        disabled={!table.getCanNextPage()}
        onclick={() => table.nextPage()}
      >
        Next
      </button>
    </div>
  </div>
</div>

<style>
  .ledger-wrap {
    display: grid;
  }

  .ledger-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding: 10px 16px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .search-box {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 4px 9px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    min-width: 0;
    width: 100%;
    flex: 1 1 220px;
    max-width: 440px;
  }

  .search-box input {
    border: 0;
    background: transparent;
    width: 100%;
    font-size: 12.5px;
    outline: none;
  }

  .bar-meta {
    font-size: 11px;
    color: var(--ink-muted);
  }

  .tbl-scroll {
    overflow-x: auto;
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

  .label-cell {
    min-width: 290px;
    max-width: 480px;
  }

  .lbl-main {
    display: block;
    font-size: 12px;
    line-height: 1.3;
  }

  .lbl-flags {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-top: 2px;
  }

  .tag-tiny {
    font-size: 10px;
    color: var(--ink-subtle);
  }

  .low-n {
    color: var(--accent-caution);
  }

  .muted-col {
    color: var(--ink-muted);
  }

  .pager {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 16px;
    border-top: 1px solid var(--border-subtle);
    font-size: 11.5px;
    color: var(--ink-muted);
  }

  .pager-btns {
    display: flex;
    gap: 6px;
  }
</style>
