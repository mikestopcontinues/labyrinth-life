<script lang="ts">
  import ArrowUpDown from '@lucide/svelte/icons/arrow-up-down';
  import Check from '@lucide/svelte/icons/check';
  import LoaderCircle from '@lucide/svelte/icons/loader-circle';
  import Search from '@lucide/svelte/icons/search';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import X from '@lucide/svelte/icons/x';
  import * as v from 'valibot';
  import {
    FilterKeySchema,
    SortKeySchema,
    type DimensionFilters,
    type FilterKey,
    type SortKey,
  } from '~/lib/client/roleStudioState';
  import type { RoleJob } from '~/lib/domain/jobs';
  import { DIMENSION_META, ROLE_DIMENSIONS, type RoleDimensionKey } from '~/lib/domain/roleHealth';
  import { Button, Plate, SegmentedControl, Select } from '~/ui';
  import styles from '../RolesPage.module.css';

  const SUBSET_OPTIONS: readonly { readonly key: FilterKey; readonly label: string }[] = [
    { key: 'all', label: 'Subset: All roles' },
    { key: 'bottom15', label: 'Weakest 15' },
    { key: 'queued', label: 'Queued' },
    { key: 'edited', label: 'Edited' },
    { key: 'unedited', label: 'Unedited' },
    { key: 'top_classic', label: 'Top Classics' },
  ];

  interface Props {
    readonly query: string;
    readonly sort: SortKey;
    readonly filter: FilterKey;
    readonly dimFilters: DimensionFilters;
    readonly stemFilter: string | null;
    readonly viewMode: 'grid' | 'table';
    readonly isSortStale: boolean;
    readonly shownCount: number;
    readonly totalCount: number;
    readonly counts: Readonly<Record<FilterKey, number>>;
    readonly dimensionDropdownOptions: Readonly<
      Record<RoleDimensionKey, readonly { value: string; label: string; count: string }[]>
    >;
    readonly hasActiveFilters: boolean;
    readonly allVisibleQueued: boolean;
    readonly isGenerating: boolean;
    readonly genActionBusy: boolean;
    readonly genNotice: string | null;
    readonly genError: string | null;
    readonly schemaError: string | null;
    readonly activeJobs: readonly RoleJob[];
    readonly onQueryInput: (next: string) => void;
    readonly onSortChange: (next: SortKey) => void;
    readonly onRerank: () => void;
    readonly onViewModeChange: (next: 'grid' | 'table') => void;
    readonly onFilterChange: (next: FilterKey) => void;
    readonly onDimensionFilterChange: (dim: RoleDimensionKey, val: string) => void;
    readonly onClearStemFilter: () => void;
    readonly onResetAllFilters: () => void;
    readonly onToggleQueueVisible: () => void;
    readonly onClearQueue: () => void;
    readonly onStartGenerateIdeas: () => void;
    readonly onDismissGenNotice: () => void;
    readonly onDismissGenError: () => void;
    readonly onDismissSchemaError: () => void;
    readonly onCancelJob: (jobId: string) => void;
  }

  let {
    query,
    sort,
    filter,
    dimFilters,
    stemFilter,
    viewMode,
    isSortStale,
    shownCount,
    totalCount,
    counts,
    dimensionDropdownOptions,
    hasActiveFilters,
    allVisibleQueued,
    isGenerating,
    genActionBusy,
    genNotice,
    genError,
    schemaError,
    activeJobs,
    onQueryInput,
    onSortChange,
    onRerank,
    onViewModeChange,
    onFilterChange,
    onDimensionFilterChange,
    onClearStemFilter,
    onResetAllFilters,
    onToggleQueueVisible,
    onClearQueue,
    onStartGenerateIdeas,
    onDismissGenNotice,
    onDismissGenError,
    onDismissSchemaError,
    onCancelJob,
  }: Props = $props();
</script>

<Plate class={styles.controlsBar} aria-label="Role filters and sorting">
  <div class={styles.toolRow}>
    <label class={styles.searchBox} for="role-explorer-search">
      <Search size={13} strokeWidth={1.8} aria-hidden="true" />
      <input
        id="role-explorer-search"
        name="roleSearch"
        type="search"
        value={query}
        oninput={(e) => onQueryInput(e.currentTarget.value)}
        placeholder="Search id, current or original role, or power…"
      />
    </label>

    <Select
      id="role-sort"
      name="roleSort"
      aria-label="Sort roles"
      value={sort}
      onchange={(e) => {
        const parsed = v.safeParse(SortKeySchema, e.currentTarget.value);
        if (parsed.success) onSortChange(parsed.output);
      }}
    >
      <option value="weakest">Weakest first</option>
      <option value="strongest">Strongest first</option>
      <option value="grok_low">Lowest Grok score</option>
      <option value="fable_low">Lowest Fable score</option>
      <option value="punch_low">Lowest phrasing punch</option>
      <option value="id">Card ID</option>
    </Select>

    <Button
      class={styles.rerankBtn}
      active={isSortStale}
      onclick={onRerank}
      title="Re-sort cards using current working baseline scores"
    >
      <ArrowUpDown size={12} strokeWidth={1.8} aria-hidden="true" />
      <span>Re-rank</span>
    </Button>

    <SegmentedControl
      aria-label="Display layout"
      value={viewMode}
      options={[
        { value: 'grid' as const, label: 'Cards' },
        { value: 'table' as const, label: 'Table' },
      ]}
      onchange={onViewModeChange}
    />

    <span class={['mono', styles.shownMeta]}>{shownCount} / {totalCount} shown</span>
  </div>

  <div class={styles.filterDropdownRow}>
    <Select
      id="role-filter-subset"
      name="roleSubset"
      class={filter !== 'all' ? styles.selActive : undefined}
      aria-label="Filter by subset"
      value={filter}
      onchange={(e) => {
        const parsed = v.safeParse(FilterKeySchema, e.currentTarget.value);
        if (parsed.success) onFilterChange(parsed.output);
      }}
    >
      {#each SUBSET_OPTIONS as opt (opt.key)}
        <option value={opt.key} selected={filter === opt.key}>
          {opt.label} ({counts[opt.key]})
        </option>
      {/each}
    </Select>

    {#each ROLE_DIMENSIONS as dim (dim)}
      <Select
        id={`role-filter-${dim}`}
        name={`roleFilter_${dim}`}
        class={(dimFilters[dim] ?? 'all') !== 'all' ? styles.selActive : undefined}
        aria-label={`Filter by ${DIMENSION_META[dim].title}`}
        value={dimFilters[dim] ?? 'all'}
        onchange={(e) => onDimensionFilterChange(dim, e.currentTarget.value)}
      >
        <option value="all" selected={(dimFilters[dim] ?? 'all') === 'all'}>
          {DIMENSION_META[dim].title}: All
        </option>
        {#each dimensionDropdownOptions[dim] as opt (opt.value)}
          <option value={opt.value} selected={(dimFilters[dim] ?? 'all') === opt.value}>
            {opt.label} ({opt.count})
          </option>
        {/each}
      </Select>
    {/each}

    {#if stemFilter}
      <span class={styles.activeSlicePill}>
        <span>Repeated word: <strong class="mono">&ldquo;{stemFilter}&rdquo;</strong></span>
        <button
          type="button"
          class={styles.activeSliceClear}
          onclick={onClearStemFilter}
          aria-label={`Clear repeated word "${stemFilter}" filter`}
        >
          <X size={12} strokeWidth={2} aria-hidden="true" />
        </button>
      </span>
    {/if}

    {#if hasActiveFilters}
      <Button variant="quiet" onclick={onResetAllFilters}>Reset filters</Button>
    {/if}
  </div>

  <div class={styles.queueActionsRow}>
    <Button disabled={shownCount === 0} onclick={onToggleQueueVisible}>
      {allVisibleQueued ? `Dequeue visible (${shownCount})` : `Queue visible (${shownCount})`}
    </Button>

    {#if counts.queued > 0 && !isGenerating}
      <Button variant="quiet" onclick={onClearQueue}>Clear queue</Button>
    {/if}

    <Button
      active={counts.queued > 0 && !isGenerating}
      disabled={counts.queued === 0 || isGenerating || genActionBusy}
      onclick={onStartGenerateIdeas}
    >
      {#if isGenerating}
        <LoaderCircle size={13} strokeWidth={1.8} class={styles.spinIcon} aria-hidden="true" />
      {:else}
        <Sparkles size={13} strokeWidth={1.8} aria-hidden="true" />
      {/if}
      <span>
        {isGenerating ? 'Generating Ideas…' : `Generate Ideas (${counts.queued} queued)`}
      </span>
    </Button>

    {#if !isGenerating && genNotice}
      <div class={[styles.genStatusBanner, styles.genStatusSuccess]}>
        <Check size={13} strokeWidth={2} aria-hidden="true" />
        <span>{genNotice}</span>
        <button
          type="button"
          class={styles.activeSliceClear}
          onclick={onDismissGenNotice}
          aria-label="Dismiss status message"
        >
          <X size={12} strokeWidth={2} aria-hidden="true" />
        </button>
      </div>
    {/if}

    {#if schemaError}
      <div class={[styles.genStatusBanner, styles.genStatusError]} role="alert">
        <span>{schemaError}</span>
        <button
          type="button"
          class={styles.activeSliceClear}
          onclick={onDismissSchemaError}
          aria-label="Dismiss schema error message"
        >
          <X size={12} strokeWidth={2} aria-hidden="true" />
        </button>
      </div>
    {/if}

    {#if !isGenerating && genError}
      <div class={[styles.genStatusBanner, styles.genStatusError]}>
        <span>{genError}</span>
        <button
          type="button"
          class={styles.activeSliceClear}
          onclick={onDismissGenError}
          aria-label="Dismiss error message"
        >
          <X size={12} strokeWidth={2} aria-hidden="true" />
        </button>
      </div>
    {/if}

    {#if activeJobs.length > 0}
      <div class={styles.jobQueueList} aria-label="Background worker jobs">
        {#each activeJobs as job (job.id)}
          <div class={styles.jobQueueItem}>
            <div class={styles.jobQueueMain}>
              <span
                class={[styles.jobStatePill, job.status === 'running' && styles.jobStateRunning]}
              >
                {job.status}
              </span>
              {#if job.status === 'running'}
                <LoaderCircle
                  size={12}
                  strokeWidth={2}
                  class={styles.spinIcon}
                  aria-hidden="true"
                />
              {/if}
              {#if
                job.kind === 'generate_role_ideas' && job.progress && job.progress.totalUnits > 1
              }
                <span class="mono">{job.progress.completedUnits}/{job.progress.totalUnits}</span>
              {/if}
              <span>
                {job.progress?.phaseLabel ??
                  (job.kind === 'evaluate_custom_role'
                    ? `Evaluate "${job.payload.customText}" on ${job.payload.cardId}`
                    : `Generate ideas for ${job.payload.cardIds.length} cards`)}
              </span>
            </div>
            <Button variant="quiet" disabled={genActionBusy} onclick={() => onCancelJob(job.id)}>
              Cancel
            </Button>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</Plate>
