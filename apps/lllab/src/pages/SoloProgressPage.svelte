<script lang="ts">
  import { page } from '$app/state';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import Check from '@lucide/svelte/icons/check';
  import Cpu from '@lucide/svelte/icons/cpu';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Save from '@lucide/svelte/icons/save';
  import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point';
  import { untrack } from 'svelte';
  import * as v from 'valibot';
  import { saveSoloSweepConfig, syncSoloFromCosmo } from '~/lib/client/api';
  import {
    revalidateQueries,
    soloQuerySpec,
    soloSweepConfigQuerySpec,
    useQuery,
  } from '~/lib/client/queries.svelte';
  import { parseSoloSearch, updateSearchParams } from '~/lib/client/searchParams';
  import {
    computeSoloParetoFrontier,
    formatSoloDeckMode,
    isSoloBayesDataset,
    pickArchetypeChampions,
    SOLO_DATASET_META,
    SoloDatasetKeySchema,
    type SoloDatasetKey,
  } from '~/lib/domain/solo';
  import { summarizeBayesStatus } from '~/lib/domain/soloPareto';
  import {
    computeSoloSweepStats,
    soloSweepConfigDraftEqual,
    type SoloSweepConfig,
  } from '~/lib/domain/soloTunerSchemas';
  import {
    Badge,
    type BadgeTone,
    Button,
    EmptyState,
    LinkButton,
    MetricGrid,
    MetricTile,
    PageHeader,
    PageShell,
    Plate,
    PlateBody,
    PlateHeader,
    Select,
  } from '~/ui';
  import progressStyles from './ProgressPage.module.css';
  import SoloCalibrationPlate from './solo/SoloCalibrationPlate.svelte';
  import SoloFrontierPlate from './solo/SoloFrontierPlate.svelte';
  import SoloSweepGridEditorPlate from './solo/SoloSweepGridEditorPlate.svelte';

  const searchParams = $derived(parseSoloSearch(page.url.searchParams));
  const requestedDb = $derived<SoloDatasetKey | null>(searchParams.db ?? null);
  const soloQuery = useQuery(() => soloQuerySpec(requestedDb));
  const sweepQuery = useQuery(() => soloSweepConfigQuerySpec(requestedDb));

  const data = $derived(soloQuery.data ?? null);
  const sweepData = $derived(sweepQuery.data ?? null);

  let localDraft = $state.raw<SoloSweepConfig | null>(null);
  let savedOverride = $state.raw<SoloSweepConfig | null>(null);
  let saving = $state(false);
  let syncing = $state(false);
  let actionError = $state<string | null>(null);
  let savedBanner = $state<{ readonly tone: 'saved' | 'caution'; readonly text: string } | null>(
    null,
  );

  const serverConfig = $derived.by(() => {
    if (!sweepData) return null;
    const s = sweepData.config;
    return savedOverride && s.updatedAt < savedOverride.updatedAt ? savedOverride : s;
  });
  const draft = $derived(localDraft ?? serverConfig);
  const sweepStats = $derived(
    draft && sweepData ? computeSoloSweepStats(draft, sweepData.spaceMeta) : null,
  );

  const isDirty = $derived.by(() => {
    if (!localDraft || !serverConfig) return false;
    return !soloSweepConfigDraftEqual(localDraft, serverConfig);
  });

  function updateDraft(updater: (prev: SoloSweepConfig) => SoloSweepConfig): void {
    const baseSource = localDraft ?? untrack(() => serverConfig);
    if (!baseSource) return;
    localDraft = updater(structuredClone(baseSource));
  }

  function toggleMode(modeId: string): void {
    savedBanner = null;
    actionError = null;
    updateDraft((prev) => {
      const enabled = prev.enabledModes.includes(modeId)
        ? prev.enabledModes.filter((id) => id !== modeId)
        : [...prev.enabledModes, modeId];
      return { ...prev, enabledModes: enabled };
    });
  }

  function toggleAxisOption(modeId: string, axisName: string, value: string): void {
    if (!sweepData) return;
    savedBanner = null;
    actionError = null;
    updateDraft((prev) => {
      const modeMeta = sweepData.spaceMeta.modes.find((m) => m.modeId === modeId);
      const axMeta = modeMeta?.axes.find((a) => a.name === axisName);
      const order = axMeta ? axMeta.options.map((o) => o.value) : [];
      const modeMap = prev.modes[modeId] ?? {};
      const cur = modeMap[axisName] ?? [];
      const next = cur.includes(value)
        ? cur.filter((item) => item !== value)
        : [...cur, value].toSorted((a, b) => order.indexOf(a) - order.indexOf(b));
      return {
        ...prev,
        modes: {
          ...prev.modes,
          [modeId]: { ...modeMap, [axisName]: next },
        },
      };
    });
  }

  function updateSampler(patch: Partial<SoloSweepConfig['sampler']>): void {
    savedBanner = null;
    actionError = null;
    updateDraft((prev) => ({
      ...prev,
      sampler: { ...prev.sampler, ...patch },
    }));
  }

  function resetDraft(): void {
    savedBanner = null;
    actionError = null;
    localDraft = null;
  }

  async function handleSave(): Promise<void> {
    if (saving || !draft || !sweepStats || sweepStats.validationErrors.length > 0) return;
    const submitted = draft;
    saving = true;
    actionError = null;
    savedBanner = null;
    try {
      const res = await saveSoloSweepConfig(submitted);
      savedOverride = res.config;
      revalidateQueries(['lllab:solo-sweep-config']);
      if (localDraft && soloSweepConfigDraftEqual(localDraft, submitted)) {
        localDraft = null;
      }
      if (res.cosmoSynced) {
        savedBanner = {
          tone: 'saved',
          text: `Saved ${res.activeGridSize.toLocaleString()} active cells and pushed live to Cosmo.`,
        };
      } else if (res.cosmoError) {
        savedBanner = {
          tone: 'caution',
          text: `Saved ${res.activeGridSize.toLocaleString()} active cells locally (Cosmo push warning: ${res.cosmoError}).`,
        };
      } else {
        savedBanner = {
          tone: 'saved',
          text: `Saved ${res.activeGridSize.toLocaleString()} active cells locally (Cosmo sync disabled).`,
        };
      }
    } catch (err) {
      actionError = err instanceof Error ? err.message : String(err);
    } finally {
      saving = false;
    }
  }

  async function handleSyncFromCosmo(): Promise<void> {
    if (syncing) return;
    syncing = true;
    actionError = null;
    savedBanner = null;
    try {
      await syncSoloFromCosmo();
      revalidateQueries(['lllab:solo', 'lllab:solo-sweep-config']);
      savedBanner = {
        tone: 'saved',
        text: 'Synced latest Solo Wave-6 database and status sidecar from Cosmo.',
      };
    } catch (err) {
      actionError = err instanceof Error ? err.message : String(err);
    } finally {
      syncing = false;
    }
  }

  const champions = $derived(data ? pickArchetypeChampions(data.configs) : []);
  const selectedConfig = $derived.by(() => {
    if (!data) return null;
    if (searchParams.config) {
      const hit = data.configs.find((c) => c.configId === searchParams.config);
      if (hit) return hit;
    }
    return data.configs[0] ?? null;
  });

  const configIdByLabel = $derived.by(() => {
    const map = new Map<string, string>();
    for (const c of data?.configs ?? []) map.set(c.label, c.configId);
    return map;
  });

  const selectedArchetypeConfigs = $derived.by(() => {
    if (!data || !selectedConfig) return [];
    return data.configs.filter((c) => c.archetype === selectedConfig.archetype);
  });

  const selectedPareto = $derived(
    computeSoloParetoFrontier(
      selectedArchetypeConfigs,
      data?.audienceByVariant ?? {},
      data?.audienceStudyLabel ?? null,
    ),
  );

  const bggShortLabel = $derived(data?.audienceStudyLabel === 'SoloCQR v3' ? 'BGG v3' : 'BGG v2');

  const selectedConvergence = $derived.by(() => {
    if (!data || !selectedConfig) return [];
    return data.convergenceByArchetype[selectedConfig.archetype] ?? [];
  });

  const activeBayesStatus = $derived(
    data && isSoloBayesDataset(data.dataset) ? (data.bayesStatus ?? null) : null,
  );
  const bayesDeckModeLabel = $derived(formatSoloDeckMode(activeBayesStatus?.deckMode));
  const bayesStatusItems = $derived(
    activeBayesStatus ? summarizeBayesStatus(activeBayesStatus) : [],
  );

  const statusTelemetry = $derived.by(() => {
    const st = activeBayesStatus ?? sweepData?.status;
    if (!st) return null;
    const screened = st.modes.reduce((sum, m) => sum + m.screened, 0);
    const promoted = st.modes.reduce((sum, m) => sum + m.promoted, 0);
    return {
      iteration: st.iteration,
      screened,
      promoted,
      totalCells:
        st.activeGridSize && st.activeGridSize > 0 ? st.activeGridSize : st.totalCoherentCells,
      host: st.host ?? sweepData?.cosmoHost ?? 'local',
      state: st.state ?? 'idle',
      warning: st.warning ?? null,
    };
  });

  const runningGridSize = $derived(statusTelemetry?.totalCells ?? sweepData?.activeGridSize ?? 0);
  function formatSyncClock(iso: string | undefined): string | null {
    if (!iso) return null;
    const ms = Date.parse(iso);
    if (!Number.isFinite(ms)) return null;
    return new Date(ms).toLocaleTimeString([], {
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
  }
  const autoSyncNote = $derived.by<{
    readonly text: string;
    readonly title: string;
  } | null>(() => {
    const as = sweepData?.autoSync;
    if (!as || !as.enabled) return null;
    const checked = formatSyncClock(as.lastCheckedAt);
    const synced = formatSyncClock(as.lastSyncedAt);
    if (as.state === 'syncing') {
      return {
        text: 'Auto-sync · syncing…',
        title: `Pulling newer Solo batches from Cosmo (every ${as.pollIntervalSecs}s)`,
      };
    }
    if (as.state === 'checking') {
      return {
        text: 'Auto-sync · checking…',
        title: `Checking Cosmo for newer Solo batches (every ${as.pollIntervalSecs}s)`,
      };
    }
    if (as.state === 'offline' || as.state === 'error') {
      return {
        text: as.state === 'offline' ? 'Auto-sync · offline' : 'Auto-sync · sync error',
        title: as.lastError ?? 'Last automatic Cosmo check failed',
      };
    }
    if (synced) {
      return {
        text: `Auto-sync · ${synced}`,
        title: `Last synced at ${synced}${checked ? ` · checked ${checked}` : ''} · polls every ${as.pollIntervalSecs}s`,
      };
    }
    if (checked) {
      return {
        text: `Auto-sync · checked ${checked}`,
        title: `Up to date on Cosmo · polls every ${as.pollIntervalSecs}s`,
      };
    }
    return {
      text: `Auto-sync · every ${as.pollIntervalSecs}s`,
      title: 'Automatic background Cosmo sync armed',
    };
  });
  const gridDelta = $derived(sweepStats ? sweepStats.totalActiveCells - runningGridSize : 0);
  const gridDeltaBadge = $derived.by<{ readonly tone: BadgeTone; readonly label: string } | null>(
    () => {
      if (!sweepData || (!sweepData.configExists && !isDirty && !statusTelemetry)) return null;
      const targetName = statusTelemetry ? 'Cosmo' : 'saved';
      if (gridDelta === 0) return { tone: 'neutral', label: `Matches ${targetName} grid` };
      return {
        tone: gridDelta > 0 ? 'caution' : 'accent',
        label: `${gridDelta > 0 ? '+' : '−'}${Math.abs(gridDelta).toLocaleString()} vs ${targetName} (${runningGridSize.toLocaleString()})`,
      };
    },
  );

  const syncBadge = $derived.by<{
    readonly badgeTone: BadgeTone;
    readonly label: string;
    readonly detail: string;
  }>(() => {
    if (isDirty) {
      return {
        badgeTone: 'caution',
        label: 'Unsaved edits',
        detail: 'Save & Apply to update solo-sweep-config.json.',
      };
    }
    if (sweepData?.configError) {
      return {
        badgeTone: 'caution',
        label: 'Config warning',
        detail: sweepData.configError,
      };
    }
    if (statusTelemetry?.warning) {
      return {
        badgeTone: 'caution',
        label: 'Cosmo warning',
        detail: statusTelemetry.warning,
      };
    }
    if (!sweepData?.cosmoHost) {
      return {
        badgeTone: 'neutral',
        label: 'Local only',
        detail: 'Cosmo SSH push is disabled for this data directory.',
      };
    }
    if (!statusTelemetry) {
      return {
        badgeTone: 'neutral',
        label: 'Config saved',
        detail: 'Waiting for Cosmo status sidecar.',
      };
    }
    if (statusTelemetry.state === 'idle') {
      return {
        badgeTone: 'baseline',
        label: 'Idle · Grid Complete',
        detail: `Active grid complete on ${statusTelemetry.host} — enable more options to continue.`,
      };
    }
    if (statusTelemetry.state === 'running') {
      return {
        badgeTone: 'accent',
        label: 'Live on Cosmo',
        detail: `Batch #${statusTelemetry.iteration} running on ${statusTelemetry.host}.`,
      };
    }
    return {
      badgeTone: 'neutral',
      label: `Cosmo ${statusTelemetry.state}`,
      detail: `Latest batch #${statusTelemetry.iteration} on ${statusTelemetry.host}.`,
    };
  });

  const soloHref = $derived(
    searchParams.db ? `/rules/solo?db=${encodeURIComponent(searchParams.db)}` : '/rules/solo',
  );

  function selectConfig(configId: string): void {
    void updateSearchParams(page.url, { config: configId }, { replace: false, reset: false });
  }
</script>

{#if sweepQuery.error && !sweepData}
  <PageShell>
    <EmptyState
      variant="danger"
      role="alert"
      eyebrow="Solo progress unavailable"
      title="Could not load solo sweep config"
      description={
        sweepQuery.error instanceof Error ? sweepQuery.error.message : String(sweepQuery.error)
      }
    />
  </PageShell>
{:else if !data || !sweepData || !draft || !sweepStats}
  <PageShell>
    <Plate><PlateBody>Loading solo progress…</PlateBody></Plate>
  </PageShell>
{:else}
  <PageShell>
    <PageHeader title="Solo Progress">
      {#snippet actions()}
        <LinkButton href={soloHref} variant="quiet">
          <span>Solo Rules</span>
          <ArrowRight size={12} strokeWidth={1.8} aria-hidden="true" />
        </LinkButton>
        {#if data.availableDatasets.length > 1}
          <Select
            id="solo-progress-dataset-select"
            name="soloDataset"
            aria-label="Solo sweep dataset"
            value={data.dataset}
            onchange={(e) => {
              const parsed = v.safeParse(SoloDatasetKeySchema, e.currentTarget.value);
              if (parsed.success) {
                void updateSearchParams(
                  page.url,
                  {
                    db: parsed.output === data.availableDatasets[0] ? undefined : parsed.output,
                    config: undefined,
                  },
                  { replace: true, reset: false },
                );
              }
            }}
          >
            {#each data.availableDatasets as k (k)}
              <option value={k}>{data.datasetLabels[k] ?? SOLO_DATASET_META[k].label}</option>
            {/each}
          </Select>
        {/if}
        <Badge tone={syncBadge.badgeTone} title={syncBadge.detail}>
          {syncBadge.label}
        </Badge>
      {/snippet}
    </PageHeader>

    <Plate class={progressStyles.impactBar} aria-label="Live solo sweep impact summary">
      <div class={progressStyles.impactMain}>
        <div class={progressStyles.impactStat}>
          <span class="eyebrow">Active Permutations</span>
          <div class={[progressStyles.bigCount, 'mono']}>
            <strong>{sweepStats.totalActiveCells.toLocaleString()}</strong>
            <span class={progressStyles.subCount}>
              cells · {sweepStats.enabledModeCount}/{sweepData.spaceMeta.modes.length} modes
            </span>
            {#if gridDeltaBadge}
              <Badge tone={gridDeltaBadge.tone}>{gridDeltaBadge.label}</Badge>
            {/if}
          </div>
        </div>

        {#if statusTelemetry || autoSyncNote}
          <div class={[progressStyles.telemetryInline, 'mono']}>
            {#if statusTelemetry}
              <Cpu size={13} strokeWidth={1.8} aria-hidden="true" />
              <span>
                Batch #{statusTelemetry.iteration} ·{' '}
                <strong>
                  {`${statusTelemetry.screened.toLocaleString()}/${statusTelemetry.totalCells.toLocaleString()}`}
                </strong>{' '} screened ·
                <strong>{statusTelemetry.promoted.toLocaleString()}</strong> promoted ·{' '}
                {statusTelemetry.host}
              </span>
            {/if}
            {#if autoSyncNote}
              <span
                style="color: var(--ink-subtle); font-size: 11px; white-space: nowrap;"
                title={autoSyncNote.title}
                data-testid="solo-auto-sync-status"
              >
                {statusTelemetry ? `· ${autoSyncNote.text}` : autoSyncNote.text}
              </span>
            {/if}
          </div>
        {/if}

        <div class={progressStyles.impactActions}>
          <Button
            disabled={!sweepData.cosmoHost || syncing}
            onclick={() => void handleSyncFromCosmo()}
            title={
              sweepData.cosmoHost
                ? `Pull latest Solo Wave-6 DB & status from ${sweepData.cosmoHost}`
                : 'Cosmo sync disabled in isolated environment'
            }
          >
            <RefreshCw size={13} strokeWidth={1.8} aria-hidden="true" />
            <span>{syncing ? 'Syncing…' : 'Sync from Cosmo'}</span>
          </Button>
          <Button disabled={!isDirty || saving} onclick={resetDraft}>
            <RotateCcw size={13} strokeWidth={1.8} aria-hidden="true" />
            <span>Reset</span>
          </Button>
          <Button
            variant="primary"
            disabled={saving || !isDirty || sweepStats.validationErrors.length > 0}
            onclick={() => void handleSave()}
          >
            <Save size={13} strokeWidth={1.8} aria-hidden="true" />
            <span>{saving ? 'Saving…' : 'Save & Apply to Cosmo'}</span>
          </Button>
        </div>
      </div>

      {#if sweepStats.validationErrors.length > 0}
        <div class={[progressStyles.alertStrip, progressStyles.isBlocked]}>
          <TriangleAlert size={14} strokeWidth={2} aria-hidden="true" />
          <span>{sweepStats.validationErrors[0]}</span>
        </div>
      {/if}

      {#if actionError}
        <div class={[progressStyles.alertStrip, progressStyles.isBlocked]}>
          <TriangleAlert size={14} strokeWidth={2} aria-hidden="true" />
          <span>{actionError}</span>
        </div>
      {/if}

      {#if savedBanner}
        <div
          class={[
            progressStyles.alertStrip,
            savedBanner.tone === 'caution' ? progressStyles.isCaution : progressStyles.isSaved,
          ]}
        >
          {#if savedBanner.tone === 'caution'}
            <TriangleAlert size={14} strokeWidth={2} aria-hidden="true" />
          {:else}
            <Check size={14} strokeWidth={2.2} aria-hidden="true" />
          {/if}
          <span>{savedBanner.text}</span>
        </div>
      {/if}
    </Plate>

    {#if !data.ready || !selectedConfig}
      <EmptyState eyebrow="Solo progress unavailable" title="No 1P Solo sweep database found">
        {#snippet description()}
          Expected <code>solo-bayes-wave6.sqlite</code> or <code>solo-phase1.sqlite</code> in{' '}
          <code>LLLAB_SOLO_DATA_DIR</code>.
        {/snippet}
      </EmptyState>
    {:else}
      {#if bayesStatusItems.length > 0}
        <Plate id="solo-bayes-status" aria-label="Cross-mode Bayes explorer status">
          <PlateHeader title="Cross-Mode Bayes Status">
            {#snippet controls()}
              {#if bayesDeckModeLabel}
                <Badge tone="baseline">{bayesDeckModeLabel}</Badge>
              {/if}
            {/snippet}
          </PlateHeader>
          <PlateBody>
            <MetricGrid
              columns={
                bayesStatusItems.length >= 4 ? 4 : bayesStatusItems.length === 3 ? 3 : 'auto'
              }
            >
              {#each bayesStatusItems as item (item.label)}
                <MetricTile label={item.label} value={item.value} note={item.note} />
              {/each}
            </MetricGrid>
          </PlateBody>
        </Plate>
      {/if}

      {#if selectedPareto.points.length >= 2 || selectedConvergence.length >= 2}
        <SoloFrontierPlate
          archetype={selectedConfig.archetype}
          selectedConfigId={selectedConfig.configId}
          variantCount={selectedArchetypeConfigs.length}
          pareto={selectedPareto}
          convergence={selectedConvergence}
          {bggShortLabel}
          onSelectConfig={selectConfig}
        />
      {/if}

      {#if data.audienceCalibration}
        <SoloCalibrationPlate
          calibration={data.audienceCalibration}
          audienceStudyLabel={data.audienceStudyLabel}
          selectedConfigId={selectedConfig.configId}
          {configIdByLabel}
          {champions}
          onSelectConfig={selectConfig}
        />
      {/if}
    {/if}

    <SoloSweepGridEditorPlate
      {draft}
      spaceMeta={sweepData.spaceMeta}
      stats={sweepStats}
      optionPerformance={sweepData.optionPerformance}
      disabled={saving}
      onToggleMode={toggleMode}
      onToggleAxisOption={toggleAxisOption}
      onUpdateSampler={updateSampler}
    />
  </PageShell>
{/if}
