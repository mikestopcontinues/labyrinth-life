<script lang="ts">
  import { afterNavigate } from '$app/navigation';
  import { page } from '$app/state';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point';
  import { untrack } from 'svelte';
  import * as v from 'valibot';
  import { evaluateSoloTuner, fetchSoloConfigDetails } from '~/lib/client/api';
  import { soloQuerySpec, useQuery } from '~/lib/client/queries.svelte';
  import {
    buildUpdatedSearchHref,
    parseSoloSearch,
    updateSearchParams,
  } from '~/lib/client/searchParams';
  import SoloEvaluatedVariationsPlate from '~/lib/components/SoloEvaluatedVariationsPlate.svelte';
  import SoloRulesModeCard from '~/lib/components/SoloRulesModeCard.svelte';
  import SoloSharedBoxPlate from '~/lib/components/SoloSharedBoxPlate.svelte';
  import SoloUpcomingVariationsPlate from '~/lib/components/SoloUpcomingVariationsPlate.svelte';
  import { ownLookup } from '~/lib/domain/narrow';
  import { resolveSoloPlaytestTarget } from '~/lib/domain/playtestLink';
  import {
    getOracleEvalTier,
    getPrimaryEvalTier,
    humanSoloArchetype,
    humanSoloTier,
    isSoloBayesDataset,
    isSoloOracleTier,
    mapAblationSummariesByConfig,
    mapControlsByArchetype,
    pickArchetypeChampions,
    SOLO_DATASET_META,
    SoloDatasetKeySchema,
    type SoloDatasetKey,
  } from '~/lib/domain/solo';
  import type { SoloTierDiagnostics } from '~/lib/domain/soloSchemas';
  import type {
    SoloTunerEval,
    SoloTunerOption,
    SoloTunerResponse,
  } from '~/lib/domain/soloTunerSchemas';
  import {
    Button,
    buttonClassName,
    EmptyState,
    FilterBar,
    LinkButton,
    PageHeader,
    PageShell,
    Plate,
    PlateBody,
    SegmentedControl,
    Select,
  } from '~/ui';
  import { isEditableTarget } from './rules/rulesLandscapeHelpers';
  import SoloAllModesParetoPlate from './solo/SoloAllModesParetoPlate.svelte';
  import SoloConfigDetailPlate from './solo/SoloConfigDetailPlate.svelte';
  import SoloConfigsTablePlate from './solo/SoloConfigsTablePlate.svelte';
  import SoloDeepDiagnosticsPlate from './solo/SoloDeepDiagnosticsPlate.svelte';
  import SoloRulesetSentence from './solo/SoloRulesetSentence.svelte';
  import SoloSingleKnobSwapsPlate from './solo/SoloSingleKnobSwapsPlate.svelte';
  import type { SoloTunerMetric } from './solo/soloTunerTypes';

  const searchParams = $derived(parseSoloSearch(page.url.searchParams));
  const requestedDb = $derived<SoloDatasetKey | null>(searchParams.db ?? null);
  const query = useQuery(() => soloQuerySpec(requestedDb));
  const data = $derived(query.data ?? null);

  let tuner = $state.raw<SoloTunerResponse | null>(null);
  let tunerPending = $state(false);
  let tunerError = $state<string | null>(null);
  let tunerRetryTick = $state(0);
  let tunerMetric = $state<SoloTunerMetric>('soloScore');
  let previousTunerEval = $state.raw<SoloTunerEval | null>(null);
  let stepBackDepth = $state(0);

  const champions = $derived(data ? pickArchetypeChampions(data.configs) : []);
  const controlsByArchetype = $derived(data ? mapControlsByArchetype(data.configs) : new Map());
  const ablationByConfig = $derived(
    data ? mapAblationSummariesByConfig(data.ablations) : new Map(),
  );
  const hasControls = $derived(controlsByArchetype.size > 0);
  const hasAblations = $derived(Boolean(data && data.ablations.length > 0));
  const hasAudienceOverlay = $derived(
    Boolean(data && Object.keys(data.audienceByArchetype).length > 0),
  );

  const selectedConfig = $derived.by(() => {
    if (!data) return null;
    if (searchParams.cell) {
      const te = tuner?.selected;
      if (te?.configId) {
        const match = data.configs.find((c) => c.configId === te.configId);
        if (match) return match;
      }
      return null;
    }
    if (searchParams.config) {
      const hit = data.configs.find((c) => c.configId === searchParams.config);
      if (hit) return hit;
    }
    if (searchParams.archetype) {
      return champions.find((c) => c.archetype === searchParams.archetype) ?? null;
    }
    return champions[0] ?? data.configs[0] ?? null;
  });

  const activeArchetype = $derived(
    selectedConfig?.archetype ?? tuner?.modeId ?? searchParams.archetype ?? '',
  );

  let tunerSeq = 0;
  let lastTunerDataset: string | null = null;
  $effect(() => {
    const ready = Boolean(data?.ready);
    const dataset = data?.dataset ?? null;
    const updatedAt = data?.updatedAt ?? '';
    const cell = searchParams.cell;
    // When deep-linking via `?cell=...`, do not track `selectedConfig` (which depends on `tuner`),
    // otherwise resolving `tuner` flips `selectedConfig` and fires a redundant second POST.
    const configId = cell ? undefined : (selectedConfig?.configId ?? searchParams.config);
    const modeId = cell
      ? searchParams.archetype
      : (selectedConfig?.archetype ?? searchParams.archetype);
    const base = searchParams.base;
    const retry = tunerRetryTick;

    if (
      !ready ||
      !dataset ||
      typeof window === 'undefined' ||
      updatedAt === '__never__' ||
      retry < 0
    )
      return;
    if (lastTunerDataset !== null && lastTunerDataset !== dataset) {
      untrack(() => {
        tuner = null;
        tunerError = null;
        previousTunerEval = null;
        stepBackDepth = 0;
      });
    }
    lastTunerDataset = dataset;
    const seq = ++tunerSeq;
    untrack(() => {
      tunerPending = true;
      tunerError = null;
    });
    const isBaseCell = Boolean(base && base.includes(':'));
    void evaluateSoloTuner({
      dataset,
      cellKey: cell,
      configId: cell ? undefined : configId,
      modeId,
      baselineCellKey: isBaseCell ? base : undefined,
      baselineConfigId: base && !isBaseCell ? base : undefined,
    })
      .then((res) => {
        if (seq === tunerSeq) {
          tuner = res;
          tunerError = null;
          tunerPending = false;
        }
      })
      .catch((err: unknown) => {
        if (seq === tunerSeq) {
          tuner = null;
          tunerError = err instanceof Error ? err.message : String(err);
          tunerPending = false;
        }
      });
  });

  let selectedTierDetails = $state.raw<Readonly<Record<string, SoloTierDiagnostics>> | null>(null);
  let tierDetailsSeq = 0;
  let lastTierDetailsDatasetStamp = '';
  const tierDetailsCache = new Map<string, Readonly<Record<string, SoloTierDiagnostics>>>();
  $effect(() => {
    const deferred = Boolean(data?.tierDiagnosticsDeferred);
    const dataset = data?.dataset ?? null;
    const updatedAt = data?.updatedAt ?? '';
    const configId = selectedConfig?.configId ?? null;
    const seq = ++tierDetailsSeq;
    const datasetStamp = `${dataset ?? ''}|${updatedAt}`;
    if (datasetStamp !== lastTierDetailsDatasetStamp) {
      lastTierDetailsDatasetStamp = datasetStamp;
      tierDetailsCache.clear();
    }
    if (!deferred || !dataset || !configId || typeof window === 'undefined') {
      untrack(() => {
        selectedTierDetails = null;
      });
      return;
    }
    const cacheKey = `${dataset}|${updatedAt}|${configId}`;
    const cached = updatedAt ? tierDetailsCache.get(cacheKey) : undefined;
    if (cached) {
      untrack(() => {
        selectedTierDetails = cached;
      });
      return;
    }
    untrack(() => {
      selectedTierDetails = null;
    });
    void fetchSoloConfigDetails(dataset, configId)
      .then((res) => {
        if (res.dataset !== dataset || res.configId !== configId) {
          return;
        }
        if (updatedAt && res.updatedAt === updatedAt) {
          tierDetailsCache.set(cacheKey, res.tiers);
        }
        if (seq === tierDetailsSeq) {
          selectedTierDetails = res.tiers;
        }
      })
      .catch(() => {
        if (seq === tierDetailsSeq) {
          selectedTierDetails = null;
        }
      });
  });

  const tunerActive = $derived(Boolean(!tunerError && tuner?.supported && tuner?.axes?.length));
  const activeSurrogateEval = $derived(
    searchParams.cell && tuner?.selected?.source === 'surrogate' ? (tuner.selected ?? null) : null,
  );

  const soloPlayTarget = $derived.by(() => {
    if (!data || !activeArchetype) return null;
    return resolveSoloPlaytestTarget(activeArchetype, {
      configId: selectedConfig?.configId,
      dataset: data.dataset,
    });
  });

  const modeOptions = $derived(
    champions.map((c) => ({ value: c.configId, label: humanSoloArchetype(c.archetype) })),
  );

  const hasOracleTier = $derived(
    Boolean(data?.configs.some((c) => c.tiers.some((t) => isSoloOracleTier(t.agentTier)))),
  );

  const oracleTierColLabel = $derived.by(() => {
    for (const c of data?.configs ?? []) {
      const orc = getOracleEvalTier(c.tiers);
      if (orc) return humanSoloTier(orc.agentTier);
    }
    return 'Oracle';
  });

  const hasStallRotary = $derived(
    Boolean(data?.configs.some((c) => c.tiers.some((t) => t.stallRotaryRate !== null))),
  );

  const primaryTierColLabel = $derived.by(() => {
    const sample = data?.configs.find((c) => c.tiers.length > 0);
    const tier = sample ? getPrimaryEvalTier(sample.tiers) : null;
    return tier ? `${humanSoloTier(tier.agentTier)}%` : 'Win%';
  });

  const selectedAblations = $derived.by(() => {
    if (!data || !selectedConfig) return [];
    return data.ablations
      .filter((a) => a.baseConfigId === selectedConfig.configId)
      .toSorted(
        (a, b) =>
          Math.abs(b.winRateDelta) - Math.abs(a.winRateDelta) ||
          b.policyJsd - a.policyJsd ||
          a.ablationKind.localeCompare(b.ablationKind),
      );
  });

  const selectedControl = $derived.by(() => {
    if (!selectedConfig || selectedConfig.isControl) return null;
    return controlsByArchetype.get(selectedConfig.archetype) ?? null;
  });

  const selectedAudience = $derived.by(() => {
    if (!data || !selectedConfig) return null;
    const exact = data.audienceByVariant[selectedConfig.label];
    if (exact) return exact;
    if (isSoloBayesDataset(data.dataset)) return null;
    return data.audienceByArchetype[selectedConfig.archetype] ?? null;
  });

  const configIdByLabel = $derived.by(() => {
    const map = new Map<string, string>();
    for (const c of data?.configs ?? []) map.set(c.label, c.configId);
    return map;
  });

  const selectedArchetypeFinalistId = $derived.by(() => {
    const cal = data?.audienceCalibration;
    if (!selectedConfig || !cal) return null;
    const fin = cal.finalists.find((f) => f.archetype === selectedConfig.archetype);
    if (!fin || fin.engineLabel === selectedConfig.label) return null;
    return configIdByLabel.get(fin.engineLabel) ?? null;
  });

  const selectedOracleTier = $derived(
    selectedConfig ? getOracleEvalTier(selectedConfig.tiers) : null,
  );

  const selectedRulesMode = $derived.by(() => {
    const report = data?.rulesReport;
    if (!activeArchetype || !report) return null;
    return report.modes.find((m) => m.archetype === activeArchetype) ?? null;
  });

  const selectedSwaps = $derived.by(() => {
    if (!data || !selectedConfig) return [];
    return ownLookup(data.singleKnobSwapsByConfig, selectedConfig.configId) ?? [];
  });

  const progressHref = $derived(
    searchParams.db
      ? `/rules/solo/progress?db=${encodeURIComponent(searchParams.db)}`
      : '/rules/solo/progress',
  );

  let pendingPushStep = false;

  function pushSoloSearchPatch(patch: Readonly<Record<string, string | null | undefined>>): void {
    const currentHref = `${page.url.pathname}${page.url.search}${page.url.hash}`;
    const nextHref = buildUpdatedSearchHref(page.url, patch);
    if (nextHref === currentHref) return;
    previousTunerEval = tuner?.selected ?? null;
    pendingPushStep = true;
    void updateSearchParams(page.url, patch, { replace: false, reset: false }).catch(() => {
      pendingPushStep = false;
    });
  }

  function selectConfig(configId: string): void {
    pushSoloSearchPatch({ config: configId, cell: undefined, archetype: undefined });
  }

  function selectMode(modeId: string): void {
    const champ = champions.find((c) => c.archetype === modeId);
    pushSoloSearchPatch({ archetype: modeId, config: champ?.configId, cell: undefined });
  }

  function selectTunerOption(_axisName: string, opt: SoloTunerOption): void {
    if (!opt.coherent || opt.isCurrent) return;
    if (opt.source === 'measured' && opt.configId) {
      pushSoloSearchPatch({ config: opt.configId, cell: undefined, archetype: undefined });
    } else if (opt.cellKey) {
      pushSoloSearchPatch({ cell: opt.cellKey, config: undefined, archetype: undefined });
    }
  }

  function togglePinBaseline(): void {
    if (tunerPending) return;
    const nextRef = tuner?.selected?.cellKey ?? selectedConfig?.configId;
    if (!nextRef) return;
    const isSame =
      searchParams.base === nextRef ||
      Boolean(selectedConfig?.configId && searchParams.base === selectedConfig.configId);
    void updateSearchParams(
      page.url,
      { base: isSame ? undefined : nextRef },
      { replace: true, reset: false },
    );
  }

  function stepBack(): void {
    if (stepBackDepth <= 0 || typeof window === 'undefined') return;
    window.history.back();
  }

  afterNavigate((nav) => {
    if (nav.type === 'goto' && pendingPushStep) {
      pendingPushStep = false;
      stepBackDepth += 1;
    } else if (nav.type === 'popstate') {
      pendingPushStep = false;
      stepBackDepth = Math.max(0, stepBackDepth + (nav.delta ?? -1));
    } else {
      pendingPushStep = false;
    }
  });

  function onKeyDown(ev: KeyboardEvent): void {
    if (
      ev.key === 'Backspace' &&
      !ev.metaKey &&
      !ev.ctrlKey &&
      !ev.altKey &&
      !isEditableTarget(ev.target) &&
      stepBackDepth > 0
    ) {
      ev.preventDefault();
      stepBack();
    }
  }

  $effect(() => {
    if (typeof window === 'undefined') return undefined;
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('keydown', onKeyDown);
    };
  });
</script>

{#if query.error && !data}
  <PageShell>
    <EmptyState
      variant="danger"
      role="alert"
      eyebrow="Solo telemetry unavailable"
      title="Could not load 1P Solo sweep data"
      description={query.error instanceof Error ? query.error.message : String(query.error)}
    />
  </PageShell>
{:else if !data}
  <PageShell>
    <Plate><PlateBody>Loading solo rules…</PlateBody></Plate>
  </PageShell>
{:else}
  <PageShell>
    <PageHeader title="Solo Rules">
      {#snippet actions()}
        <LinkButton href={progressHref} variant="quiet">
          <span>Solo Progress</span>
          <ArrowRight size={12} strokeWidth={1.8} aria-hidden="true" />
        </LinkButton>
        {#if data.availableDatasets.length > 1}
          <Select
            id="solo-dataset-select"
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
                    cell: undefined,
                    base: undefined,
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
        {#if soloPlayTarget}
          <a
            class={buttonClassName('primary')}
            href={soloPlayTarget.href}
            target="_blank"
            rel="noopener noreferrer"
            title={
              soloPlayTarget.exactMatch
                ? `Open this exact ${soloPlayTarget.variant === 'wave1' ? 'Wave 1' : 'v7'} solo preset in the interactive Playtest browser app`
                : `This evaluated cell is not a compiled Playtest preset; opens the closest ${soloPlayTarget.variant === 'wave1' ? 'Wave 1' : 'v7'} preset for this mode`
            }
          >
            {soloPlayTarget.exactMatch
              ? `Play ${soloPlayTarget.variant === 'wave1' ? 'Wave 1' : 'v7'} in Playtest`
              : `Play ${soloPlayTarget.variant === 'wave1' ? 'Wave 1' : 'v7'} preset`}
          </a>
        {/if}
      {/snippet}
    </PageHeader>

    {#if !data.ready || data.configs.length === 0}
      <EmptyState eyebrow="Solo telemetry unavailable" title="No 1P Solo sweep database found">
        {#snippet description()}
          Expected <code>solo-phase1.sqlite</code> or <code>solo-sweep.sqlite</code> in{' '}
          <code>LLLAB_SOLO_DATA_DIR</code>.
        {/snippet}
      </EmptyState>
    {:else}
      {#if tunerError}
        <Plate role="alert">
          <div
            style="padding: 10px 14px; display: flex; align-items: center; justify-content: space-between; gap: 12px; color: var(--delta-neg);"
          >
            <span style="display: inline-flex; align-items: center; gap: 8px;">
              <TriangleAlert size={14} strokeWidth={2} aria-hidden="true" />
              <span>Live solo tuner unavailable: {tunerError}</span>
            </span>
            <Button onclick={() => (tunerRetryTick += 1)}>Retry</Button>
          </div>
        </Plate>
      {/if}

      {#if !tunerPending && !tunerError && searchParams.cell && tuner && !tuner.supported}
        <Plate role="alert">
          <div style="padding: 10px 14px; display: flex; align-items: center; gap: 8px;">
            <TriangleAlert size={14} strokeWidth={2} aria-hidden="true" />
            <span>{tuner.reason ?? 'Requested solo ruleset cell could not be resolved.'}</span>
          </div>
        </Plate>
      {/if}

      {#if tunerActive && tuner}
        <SoloRulesetSentence
          {tuner}
          metric={tunerMetric}
          pending={tunerPending}
          previousEval={previousTunerEval}
          isPinnedBaseline={Boolean(
            searchParams.base &&
            (searchParams.base === tuner.selected?.cellKey ||
              searchParams.base === selectedConfig?.configId),
          )}
          hasBaseline={Boolean(searchParams.base)}
          canGoBack={stepBackDepth > 0}
          onSelectMode={selectMode}
          onSelectOption={selectTunerOption}
          onTogglePin={togglePinBaseline}
          onBack={stepBack}
          onJumpTarget={(_cellKey, configId) => selectConfig(configId)}
        />
      {:else if modeOptions.length > 1 && selectedConfig}
        <FilterBar aria-label="Solo mode selector">
          {#snippet meta()}
            {champions.length} modes · {data.configs.length} tested
          {/snippet}
          <SegmentedControl
            aria-label="Select 1P solo mode"
            options={modeOptions}
            value={
              champions.find((c) => c.archetype === selectedConfig.archetype)?.configId ??
              selectedConfig.configId
            }
            onchange={selectConfig}
          />
        </FilterBar>
      {/if}

      {#if data.liveSharedBoxSummary}
        <SoloSharedBoxPlate
          summary={data.liveSharedBoxSummary}
          selectedEval={selectedConfig?.liveAudience ?? null}
          selectedConfigId={selectedConfig?.configId ?? ''}
          selectedLabel={selectedConfig?.label ?? activeSurrogateEval?.label ?? ''}
          onSelectBest={() => selectConfig(data.liveSharedBoxSummary!.bestConfigId)}
        />
      {/if}

      <SoloAllModesParetoPlate
        configs={data.configs}
        selectedConfigId={selectedConfig?.configId ?? ''}
        portfolio={data.livePortfolio ?? null}
        deckMode={isSoloBayesDataset(data.dataset) ? (data.bayesStatus?.deckMode ?? null) : null}
        onSelectConfig={selectConfig}
      />

      <SoloConfigsTablePlate
        mode="champions"
        distilled
        showPlayAction
        dataset={data.dataset}
        title="Archetype Champions"
        configs={champions}
        selectedConfigId={selectedConfig?.configId ?? ''}
        {hasControls}
        {hasAudienceOverlay}
        audienceStudyLabel={data.audienceStudyLabel}
        {hasAblations}
        {hasOracleTier}
        {hasStallRotary}
        {primaryTierColLabel}
        {oracleTierColLabel}
        {controlsByArchetype}
        {ablationByConfig}
        audienceByVariant={data.audienceByVariant}
        audienceByArchetype={data.audienceByArchetype}
        onSelectConfig={selectConfig}
      />

      <SoloConfigDetailPlate
        config={selectedConfig}
        surrogateEval={activeSurrogateEval}
        modeLabel={tuner?.modeLabel ?? null}
        control={selectedControl}
        oracleTier={selectedOracleTier}
        audience={selectedAudience}
      />

      <SoloSingleKnobSwapsPlate
        swaps={selectedSwaps}
        tunerAxes={tunerActive ? tuner?.axes : undefined}
        metric={tunerMetric}
        onChangeMetric={(m) => (tunerMetric = m)}
        onSelectConfig={selectConfig}
        onSelectTunerOption={tunerActive ? selectTunerOption : undefined}
      />

      {#if selectedConfig}
        <SoloDeepDiagnosticsPlate
          config={selectedConfig}
          tierDetailsByTier={selectedTierDetails}
          audience={selectedAudience}
          audienceStudyLabel={data.audienceStudyLabel}
          archetypeFinalistId={selectedArchetypeFinalistId}
          ablations={selectedAblations}
          {hasStallRotary}
          onSelectConfig={selectConfig}
        />
      {/if}

      {#if selectedRulesMode}
        <SoloRulesModeCard mode={selectedRulesMode} dataset={data.dataset}>
          {#snippet headerAction()}
            <a href="/reports/solo-rules" class="mono" style="font-size: 11px;">Full Report →</a>
          {/snippet}
        </SoloRulesModeCard>
        <SoloEvaluatedVariationsPlate id="solo-evaluated-variations" mode={selectedRulesMode} />
        <SoloUpcomingVariationsPlate id="solo-upcoming-variations" mode={selectedRulesMode} />
      {/if}
    {/if}
  </PageShell>
{/if}
