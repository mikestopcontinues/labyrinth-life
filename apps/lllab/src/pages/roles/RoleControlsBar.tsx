import { ArrowUpDown, Check, LoaderCircle, Search, Sparkles, X } from '@lucide/solid';
import { For, Show } from 'solid-js';
import * as v from 'valibot';
import { cx } from '~/lib/client/cx';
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

const SUBSET_OPTIONS: readonly { key: FilterKey; label: string }[] = [
  { key: 'all', label: 'Subset: All roles' },
  { key: 'bottom15', label: 'Weakest 15' },
  { key: 'queued', label: 'Queued' },
  { key: 'edited', label: 'Edited' },
  { key: 'unedited', label: 'Unedited' },
  { key: 'top_classic', label: 'Top Classics' },
];

export interface RoleControlsBarProps {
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
  readonly onCancelJob: (jobId: string) => void;
}

export function RoleControlsBar(props: RoleControlsBarProps) {
  return (
    <Plate class={styles.controlsBar} aria-label="Role filters and sorting">
      <div class={styles.toolRow}>
        <label class={styles.searchBox}>
          <Search size={13} strokeWidth={1.8} />
          <input
            id="role-explorer-search"
            name="roleSearch"
            type="search"
            value={props.query}
            onInput={(e) => props.onQueryInput(e.currentTarget.value)}
            placeholder="Search id, current or original role, or power…"
          />
        </label>

        <Select
          id="role-sort"
          name="roleSort"
          aria-label="Sort roles"
          value={props.sort}
          onChange={(e) => {
            const parsed = v.safeParse(SortKeySchema, e.currentTarget.value);
            if (parsed.success) props.onSortChange(parsed.output);
          }}
        >
          <option value="weakest">Weakest first (#120 → #1)</option>
          <option value="strongest">Strongest first (#1 → #120)</option>
          <option value="grok_low">Lowest Grok score</option>
          <option value="fable_low">Lowest Fable score</option>
          <option value="punch_low">Lowest phrasing punch</option>
          <option value="id">Card ID</option>
        </Select>

        <Button
          class={styles.rerankBtn}
          active={props.isSortStale}
          onClick={() => props.onRerank()}
          title="Re-sort cards using current working baseline scores"
        >
          <ArrowUpDown size={12} strokeWidth={1.8} />
          <span>Re-rank</span>
        </Button>

        <SegmentedControl
          aria-label="Display layout"
          value={props.viewMode}
          options={[
            { value: 'grid' as const, label: 'Cards' },
            { value: 'table' as const, label: 'Table' },
          ]}
          onChange={(next) => props.onViewModeChange(next)}
        />

        <span class={`mono ${styles.shownMeta}`}>
          {props.shownCount} / {props.totalCount} shown
        </span>
      </div>

      <div class={styles.filterDropdownRow}>
        <Select
          id="role-filter-subset"
          name="roleSubset"
          class={cx(props.filter !== 'all' && styles.selActive)}
          aria-label="Filter by subset"
          value={props.filter}
          onChange={(e) => {
            const parsed = v.safeParse(FilterKeySchema, e.currentTarget.value);
            if (parsed.success) props.onFilterChange(parsed.output);
          }}
        >
          <For each={SUBSET_OPTIONS}>
            {(opt) => (
              <option value={opt.key} selected={props.filter === opt.key}>
                {opt.label} ({props.counts[opt.key]})
              </option>
            )}
          </For>
        </Select>

        <For each={ROLE_DIMENSIONS}>
          {(dim) => {
            const meta = DIMENSION_META[dim];
            const val = () => props.dimFilters[dim] ?? 'all';
            return (
              <Select
                id={`role-filter-${dim}`}
                name={`roleFilter_${dim}`}
                class={cx(val() !== 'all' && styles.selActive)}
                aria-label={`Filter by ${meta.title}`}
                value={val()}
                onChange={(e) => props.onDimensionFilterChange(dim, e.currentTarget.value)}
              >
                <option value="all" selected={val() === 'all'}>
                  {meta.title}: All
                </option>
                <For each={props.dimensionDropdownOptions[dim]} keyed={(opt) => opt.value}>
                  {(opt) => (
                    <option value={opt().value} selected={val() === opt().value}>
                      {opt().label} ({opt().count})
                    </option>
                  )}
                </For>
              </Select>
            );
          }}
        </For>

        <Show when={props.stemFilter}>
          {(sf) => (
            <span class={styles.activeSlicePill}>
              <span>
                Repeated word: <strong class="mono">&ldquo;{sf()}&rdquo;</strong>
              </span>
              <button
                type="button"
                class={styles.activeSliceClear}
                onClick={() => props.onClearStemFilter()}
                aria-label={`Clear repeated word "${sf()}" filter`}
              >
                <X size={12} strokeWidth={2} />
              </button>
            </span>
          )}
        </Show>

        <Show when={props.hasActiveFilters}>
          <Button variant="quiet" onClick={() => props.onResetAllFilters()}>
            Reset filters
          </Button>
        </Show>
      </div>

      <div class={styles.queueActionsRow}>
        <Button disabled={props.shownCount === 0} onClick={() => props.onToggleQueueVisible()}>
          {props.allVisibleQueued
            ? `Dequeue visible (${props.shownCount})`
            : `Queue visible (${props.shownCount})`}
        </Button>

        <Show when={props.counts.queued > 0 && !props.isGenerating}>
          <Button variant="quiet" onClick={() => props.onClearQueue()}>
            Clear queue
          </Button>
        </Show>

        <Button
          active={props.counts.queued > 0 && !props.isGenerating}
          disabled={props.counts.queued === 0 || props.isGenerating || props.genActionBusy}
          onClick={() => props.onStartGenerateIdeas()}
        >
          <Show when={props.isGenerating} fallback={<Sparkles size={13} strokeWidth={1.8} />}>
            <LoaderCircle size={13} strokeWidth={1.8} class={styles.spinIcon} />
          </Show>
          <span>
            {props.isGenerating
              ? 'Generating Ideas…'
              : `Generate Ideas (${props.counts.queued} queued)`}
          </span>
        </Button>

        <Show when={!props.isGenerating && props.genNotice}>
          {(msg) => (
            <div class={cx(styles.genStatusBanner, styles.genStatusSuccess)}>
              <Check size={13} strokeWidth={2} />
              <span>{msg()}</span>
              <button
                type="button"
                class={styles.activeSliceClear}
                onClick={() => props.onDismissGenNotice()}
                aria-label="Dismiss status message"
              >
                <X size={12} strokeWidth={2} />
              </button>
            </div>
          )}
        </Show>

        <Show when={!props.isGenerating && props.genError}>
          {(err) => (
            <div class={cx(styles.genStatusBanner, styles.genStatusError)}>
              <span>{err()}</span>
              <button
                type="button"
                class={styles.activeSliceClear}
                onClick={() => props.onDismissGenError()}
                aria-label="Dismiss error message"
              >
                <X size={12} strokeWidth={2} />
              </button>
            </div>
          )}
        </Show>

        <Show when={props.activeJobs.length > 0}>
          <div class={styles.jobQueueList} aria-label="Background worker jobs">
            <For each={props.activeJobs}>
              {(job) => (
                <div class={styles.jobQueueItem}>
                  <div class={styles.jobQueueMain}>
                    <span
                      class={cx(
                        styles.jobStatePill,
                        job.status === 'running' && styles.jobStateRunning,
                      )}
                    >
                      {job.status}
                    </span>
                    <Show when={job.status === 'running'}>
                      <LoaderCircle size={12} strokeWidth={2} class={styles.spinIcon} />
                    </Show>
                    <Show
                      when={
                        job.kind === 'generate_role_ideas' &&
                        job.progress &&
                        job.progress.totalUnits > 1
                      }
                    >
                      <span class="mono">
                        {job.progress!.completedUnits}/{job.progress!.totalUnits}
                      </span>
                    </Show>
                    <span>
                      {job.progress?.phaseLabel ??
                        (job.kind === 'evaluate_custom_role'
                          ? `Evaluate "${job.payload.customText}" on ${job.payload.cardId}`
                          : `Generate ideas for ${job.payload.cardIds.length} cards`)}
                    </span>
                  </div>
                  <Button
                    variant="quiet"
                    disabled={props.genActionBusy}
                    onClick={() => props.onCancelJob(job.id)}
                  >
                    Cancel
                  </Button>
                </div>
              )}
            </For>
          </div>
        </Show>
      </div>
    </Plate>
  );
}
