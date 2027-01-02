<script lang="ts">
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import Check from '@lucide/svelte/icons/check';
  import Cpu from '@lucide/svelte/icons/cpu';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Save from '@lucide/svelte/icons/save';
  import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point';
  import type { EChartsCoreOption } from 'echarts/core';
  import { untrack } from 'svelte';
  import { saveSweepConfig } from '~/lib/client/api';
  import {
    loopsQuerySpec,
    revalidateQueries,
    sweepQuerySpec,
    useQuery,
  } from '~/lib/client/queries.svelte';
  import EChart from '~/lib/components/EChart.svelte';
  import {
    detectConvergenceRegimeShifts,
    formatConvergenceWindowLabel,
    rebaseConvergenceShifts,
    sliceConvergenceWindow,
  } from '~/lib/domain/convergence';
  import {
    computeBoardWeightSplit,
    computeSweepStats,
    resolveTargetRange,
    SWEEP_AXIS_META,
    sweepConfigDraftEqual,
    type NonTargetSweepAxisKey,
    type SweepConfig,
  } from '~/lib/domain/sweep';
  import {
    Badge,
    type BadgeTone,
    Button,
    EmptyState,
    LinkButton,
    PageHeader,
    PageShell,
    Plate,
    PlateBody,
    PlateHeader,
  } from '~/ui';
  import { buildConvergenceChartOption, readAxisValues } from './progress/progressCharts';
  import SweepGridEditorPlate from './progress/SweepGridEditorPlate.svelte';
  import styles from './ProgressPage.module.css';

  const loopsQuery = useQuery(() => loopsQuerySpec());
  const sweepQuery = useQuery(() => sweepQuerySpec());

  let localDraft = $state.raw<SweepConfig | null>(null);
  let savedOverride = $state.raw<SweepConfig | null>(null);
  let preSaveSweepData = $state.raw<typeof sweepQuery.data | undefined>(undefined);
  let saving = $state(false);
  let saveError = $state<string | null>(null);
  let savedBanner = $state<string | null>(null);

  const serverConfig = $derived.by(() => {
    const curData = sweepQuery.data;
    const s = curData?.config ?? null;
    if (!savedOverride) return s;
    if (!s || curData === preSaveSweepData) return savedOverride;
    if (s.updatedAt === savedOverride.updatedAt) return s;
    const serverMs = Date.parse(s.updatedAt);
    const savedMs = Date.parse(savedOverride.updatedAt);
    if (Number.isFinite(serverMs) && Number.isFinite(savedMs)) {
      return serverMs >= savedMs ? s : savedOverride;
    }
    return savedOverride;
  });
  const status = $derived(sweepQuery.data?.status ?? null);
  const draft = $derived(localDraft ?? serverConfig);
  const targetRange = $derived(draft ? resolveTargetRange(draft) : null);

  const activeConvergenceLoop = $derived.by(() => {
    const loops = loopsQuery.data?.loops;
    if (!loops) return null;
    const sorted = loops.loops.toSorted((a, b) => b.loop - a.loop);
    return sorted.find((l) => l.convergenceHistory && l.convergenceHistory.length >= 2) ?? null;
  });

  const convergenceWindow = $derived.by(() => {
    const history = activeConvergenceLoop?.convergenceHistory;
    if (!history || history.length < 2) return [];
    return sliceConvergenceWindow(history);
  });

  const convergenceWindowLabel = $derived.by(() => {
    const history = activeConvergenceLoop?.convergenceHistory;
    if (!history || convergenceWindow.length < 2) return null;
    return formatConvergenceWindowLabel(history, convergenceWindow);
  });

  const convergenceShifts = $derived.by(() => {
    const history = activeConvergenceLoop?.convergenceHistory;
    if (!history || history.length < 2 || convergenceWindow.length < 2) return [];
    // Detect on full history first so a regime shift right on the left edge is preserved.
    return rebaseConvergenceShifts(detectConvergenceRegimeShifts(history), convergenceWindow);
  });

  const notedConvergenceShifts = $derived(convergenceShifts.filter((s) => s.eventNote !== null));

  const convergenceOption = $derived.by<EChartsCoreOption | null>(() => {
    if (convergenceWindow.length < 2) return null;
    return buildConvergenceChartOption(convergenceWindow, convergenceShifts);
  });

  const isDirty = $derived.by(() => {
    if (!localDraft || !serverConfig) return false;
    return !sweepConfigDraftEqual(localDraft, serverConfig);
  });

  const stats = $derived(draft ? computeSweepStats(draft) : null);
  const boardWeights = $derived(
    draft ? computeBoardWeightSplit(draft.axes.board, draft.sampler.openWeight) : [],
  );

  const runningGridSize = $derived(status?.activeGridSize ?? null);
  const gridDelta = $derived.by(() => {
    if (runningGridSize === null || !stats) return null;
    return stats.totalConfigs - runningGridSize;
  });

  const syncBadge = $derived.by<{
    readonly badgeTone: BadgeTone;
    readonly label: string;
    readonly detail: string;
  }>(() => {
    if (isDirty) {
      return {
        badgeTone: 'caution',
        label: 'Unsaved edits',
        detail: 'Click Save & Apply to send this grid to the GPU daemon.',
      };
    }
    if (!status) {
      return {
        badgeTone: 'neutral',
        label: 'Config saved',
        detail: 'Waiting for GPU daemon telemetry (sweep-status.json).',
      };
    }
    if (status.status === 'error') {
      return {
        badgeTone: 'caution',
        label: 'Daemon error',
        detail: status.warning ?? status.lastBatchSummary,
      };
    }
    const cfgAt = serverConfig ? Date.parse(serverConfig.updatedAt) : Number.NaN;
    const appliedAt = Date.parse(status.configUpdatedAt);
    const isApplied =
      Number.isFinite(cfgAt) && Number.isFinite(appliedAt)
        ? appliedAt >= cfgAt - 1000
        : status.configUpdatedAt === serverConfig?.updatedAt;
    if (!isApplied) {
      return {
        badgeTone: 'caution',
        label: 'Pending next batch (~3–6m)',
        detail: `Saved config will hot-reload automatically at the end of batch #${status.iteration}.`,
      };
    }
    return {
      badgeTone: 'accent',
      label: status.status === 'running' ? 'Live on GPU' : `GPU ${status.status}`,
      detail: status.lastBatchSummary,
    };
  });

  const gridDeltaBadge = $derived.by<{ readonly tone: BadgeTone; readonly label: string } | null>(
    () => {
      if (gridDelta === null || runningGridSize === null) return null;
      if (gridDelta === 0) return { tone: 'neutral', label: 'Matches GPU' };
      return {
        tone: gridDelta > 0 ? 'caution' : 'accent',
        label: `${gridDelta > 0 ? '+' : '−'}${Math.abs(gridDelta).toLocaleString()} vs GPU (${runningGridSize.toLocaleString()})`,
      };
    },
  );

  function updateDraft(updater: (prev: SweepConfig) => SweepConfig): void {
    const baseSource = localDraft ?? untrack(() => serverConfig);
    if (!baseSource) return;
    localDraft = updater(structuredClone(baseSource));
  }

  function updateAxes(
    axis: NonTargetSweepAxisKey,
    updater: (prev: readonly string[]) => readonly string[],
  ): void {
    savedBanner = null;
    saveError = null;
    updateDraft((prev) => ({
      ...prev,
      axes: {
        ...prev.axes,
        [axis]: updater(readAxisValues(prev.axes, axis)),
      },
    }));
  }

  function toggleAxisOption(axis: NonTargetSweepAxisKey, value: string): void {
    updateAxes(axis, (list) => {
      if (list.includes(value)) {
        return list.filter((item) => item !== value);
      }
      const meta = SWEEP_AXIS_META.find((m) => m.key === axis);
      const order = meta ? meta.options.map((o) => o.value) : [];
      const next = [...list, value];
      next.sort((a, b) => order.indexOf(a) - order.indexOf(b));
      return next;
    });
  }

  function updateTargetRange(
    patch: Partial<{ min: number; max: number; coarseStep: number }>,
  ): void {
    savedBanner = null;
    saveError = null;
    updateDraft((prev) => {
      const cur = resolveTargetRange(prev);
      const nextMin =
        patch.min !== undefined && Number.isFinite(patch.min) ? Math.round(patch.min) : cur.min;
      const nextMax =
        patch.max !== undefined && Number.isFinite(patch.max) ? Math.round(patch.max) : cur.max;
      const nextStep =
        patch.coarseStep !== undefined && Number.isFinite(patch.coarseStep)
          ? Math.max(1, Math.min(10, Math.round(patch.coarseStep)))
          : cur.coarseStep;
      return {
        ...prev,
        targetRange: {
          min: nextMin,
          max: nextMax,
          coarseStep: nextStep,
        },
      };
    });
  }

  function updateSampler(patch: Partial<SweepConfig['sampler']>): void {
    savedBanner = null;
    updateDraft((prev) => ({
      ...prev,
      sampler: { ...prev.sampler, ...patch },
    }));
  }

  function resetDraft(): void {
    savedBanner = null;
    saveError = null;
    localDraft = null;
  }

  async function handleSave(): Promise<void> {
    if (saving || !draft || !stats || stats.validationErrors.length > 0) return;
    saving = true;
    saveError = null;
    savedBanner = null;
    try {
      const snapshotBeforeSave = sweepQuery.data;
      const res = await saveSweepConfig({
        ...draft,
        constraints: { requireCoherent: true },
      });
      preSaveSweepData = snapshotBeforeSave;
      savedOverride = res.config;
      localDraft = null;
      revalidateQueries(['lllab:sweep']);
      savedBanner = `Saved ${res.totalConfigs.toLocaleString()} rulesets — GPU daemon will hot-reload on the next batch.`;
    } catch (err) {
      saveError = err instanceof Error ? err.message : String(err);
    } finally {
      saving = false;
    }
  }
</script>

{#if sweepQuery.error && !draft}
  <PageShell>
    <EmptyState
      variant="danger"
      role="alert"
      eyebrow="Multi Progress unavailable"
      title="Could not load sweep configuration"
      description={
        sweepQuery.error instanceof Error ? sweepQuery.error.message : String(sweepQuery.error)
      }
    />
  </PageShell>
{:else if !draft || !stats || !targetRange}
  <PageShell>
    <Plate><PlateBody>Loading sweep progress…</PlateBody></Plate>
  </PageShell>
{:else}
  <PageShell>
    <PageHeader title="Multi Progress">
      {#snippet actions()}
        <LinkButton href="/rules" variant="quiet">
          <span>Multi Rules</span>
          <ArrowRight size={12} strokeWidth={1.8} aria-hidden="true" />
        </LinkButton>
        <Badge tone={syncBadge.badgeTone} title={syncBadge.detail}>
          {syncBadge.label}
        </Badge>
      {/snippet}
    </PageHeader>

    <Plate class={styles.impactBar} aria-label="Live sweep impact summary">
      <div class={styles.impactMain}>
        <div class={styles.impactStat}>
          <span class="eyebrow">Active Permutations</span>
          <div class={[styles.bigCount, 'mono']}>
            <strong>{stats.totalConfigs.toLocaleString()}</strong>
            <span class={styles.subCount}>
              rulesets · {stats.totalCells.toLocaleString()} cells
            </span>
            {#if gridDeltaBadge}
              <Badge tone={gridDeltaBadge.tone}>{gridDeltaBadge.label}</Badge>
            {/if}
          </div>
        </div>

        {#if status}
          <div class={[styles.telemetryInline, 'mono']}>
            <Cpu size={13} strokeWidth={1.8} aria-hidden="true" />
            <span>
              Batch #{status.iteration} ·{' '}
              <strong>
                {status.measuredConfigs.toLocaleString()}/{status.activeGridSize.toLocaleString()}
              </strong>{' '} tested ·
              <strong>{Math.round(status.evalsPerSec).toLocaleString()}</strong> evals/s ·{' '}
              <strong>{status.totalGames.toLocaleString()}</strong> games
            </span>
          </div>
        {/if}

        <div class={styles.impactActions}>
          <Button disabled={!isDirty || saving} onclick={resetDraft}>
            <RotateCcw size={13} strokeWidth={1.8} aria-hidden="true" />
            <span>Reset</span>
          </Button>
          <Button
            variant="primary"
            disabled={saving || !isDirty || stats.validationErrors.length > 0}
            onclick={() => void handleSave()}
          >
            <Save size={13} strokeWidth={1.8} aria-hidden="true" />
            <span>{saving ? 'Saving…' : 'Save & Apply to GPU'}</span>
          </Button>
        </div>
      </div>

      {#if stats.validationErrors.length > 0}
        <div class={[styles.alertStrip, styles.isBlocked]}>
          <TriangleAlert size={14} strokeWidth={2} aria-hidden="true" />
          <span>{stats.validationErrors[0]}</span>
        </div>
      {/if}

      {#if saveError}
        <div class={[styles.alertStrip, styles.isBlocked]}>
          <TriangleAlert size={14} strokeWidth={2} aria-hidden="true" />
          <span>{saveError}</span>
        </div>
      {/if}

      {#if savedBanner}
        <div class={[styles.alertStrip, styles.isSaved]}>
          <Check size={14} strokeWidth={2.2} aria-hidden="true" />
          <span>{savedBanner}</span>
        </div>
      {/if}
    </Plate>

    {#if activeConvergenceLoop && convergenceOption}
      <Plate>
        <PlateHeader title="Search Convergence">
          {#snippet controls()}
            <div class={[styles.convLegend, 'mono']}>
              {#if convergenceWindowLabel}
                <span style="color: var(--ink-subtle);">{convergenceWindowLabel}</span>
              {/if}
              <span
                class={styles.legendItem}
                title="2D AI × Appeal Pareto frontier hypervolume — can dip as optimistic estimates regress, gate pass crosses 50%, or options are disabled"
              >
                <i class={[styles.legendLine, styles.isCov]}></i>
                Frontier
              </span>
              <span class={styles.legendItem}>
                <i class={[styles.legendLine, styles.isComb]}></i>
                Combined
              </span>
              {#if convergenceShifts.length > 0}
                <span class={styles.legendItem}>
                  <i class={[styles.legendLine, styles.isShift]}></i>
                  Grid shift
                </span>
              {/if}
            </div>
          {/snippet}
        </PlateHeader>
        <div class={styles.chartPad}>
          <EChart
            option={convergenceOption}
            height="270px"
            ariaLabel="Search convergence chart showing Pareto frontier hypervolume, combined score, and active grid shifts over rounds"
          />
        </div>
        {#if notedConvergenceShifts.length > 0}
          <ul class={styles.regimeList} aria-label="Active grid regime changes">
            {#each notedConvergenceShifts as s (s.iteration)}
              <li class={styles.regimeItem}>
                <span class={[styles.regimeRound, 'mono']}>#{s.iteration}</span>
                <Badge tone={s.direction === 'narrowed' ? 'caution' : 'accent'}>
                  {s.shortLabel}
                </Badge>
                <span class={styles.regimeNote}>{s.eventNote}</span>
              </li>
            {/each}
          </ul>
        {/if}
      </Plate>
    {/if}

    <SweepGridEditorPlate
      {draft}
      {stats}
      {targetRange}
      {boardWeights}
      optionPerformance={sweepQuery.data?.optionPerformance ?? {}}
      onToggleAxisOption={toggleAxisOption}
      onUpdateTargetRange={updateTargetRange}
      onUpdateSampler={updateSampler}
    />
  </PageShell>
{/if}
