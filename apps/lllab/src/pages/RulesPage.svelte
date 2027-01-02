<script lang="ts">
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import * as v from 'valibot';
  import { BoardFilterSchema } from '~/lib/client/rulesViewPrefs';
  import ConfigDossier from '~/lib/components/ConfigDossier.svelte';
  import DialLadder from '~/lib/components/DialLadder.svelte';
  import ParetoScatter from '~/lib/components/ParetoScatter.svelte';
  import PlaytestShortlistPlate from '~/lib/components/PlaytestShortlistPlate.svelte';
  import RulesetSentence from '~/lib/components/RulesetSentence.svelte';
  import TargetCurvesPanel from '~/lib/components/TargetCurvesPanel.svelte';
  import { buildPlaytestHref } from '~/lib/domain/playtestLink';
  import { formatAxisValue } from '~/lib/domain/ruleset';
  import { curatePlaytestShortlist } from '~/lib/domain/shortlist';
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
    PlateHeader,
    Select,
  } from '~/ui';
  import { createRulesLandscapeState } from './rules/rulesLandscape.svelte';
  import {
    DELTA_OPTIONS,
    HazardMoveSearchSchema,
    scrollToTargetCurves,
  } from './rules/rulesLandscapeHelpers';
  import TopTradeoffsPlate from './rules/TopTradeoffsPlate.svelte';
  import styles from './RulesPage.module.css';

  const s = createRulesLandscapeState();

  const shortlist = $derived(
    curatePlaytestShortlist(s.eligibleRecords, s.baselineRecord ?? s.selectedRecord, 4),
  );
</script>

{#if s.query.error && !s.data}
  <PageShell>
    <EmptyState
      variant="danger"
      role="alert"
      eyebrow="Multi Rules unavailable"
      title="Could not load multiplayer rules dataset"
      description={s.query.error instanceof Error ? s.query.error.message : String(s.query.error)}
    />
  </PageShell>
{:else if !s.data}
  <PageShell>
    <Plate><PlateBody>Loading multiplayer rules…</PlateBody></Plate>
  </PageShell>
{:else if !s.data.ready || !s.selectedRecord}
  <EmptyState eyebrow="Multi Rules unavailable">
    {#snippet title()}
      Dataset missing from <code>lllab-data/</code>
    {/snippet}
  </EmptyState>
{:else}
  <PageShell class={styles.rulesPage}>
    <PageHeader title="Multi Rules">
      {#snippet actions()}
        <LinkButton href="/rules/progress" variant="quiet">
          <span>Multi Progress</span>
          <ArrowRight size={12} strokeWidth={1.8} aria-hidden="true" />
        </LinkButton>
        {#if s.selectedRecord}
          <a
            class={buttonClassName('primary')}
            href={buildPlaytestHref(s.selectedRecord.axes, s.effectiveSelected?.activeTargets)}
            target="_blank"
            rel="noopener noreferrer"
            title="Open this ruleset in the interactive Playtest browser app"
          >
            Play in Playtest
          </a>
        {/if}
      {/snippet}
    </PageHeader>

    {#if s.detailLoadError}
      <Plate variant="danger" role="alert">
        <div
          style="display: flex; align-items: center; justify-content: space-between; gap: 0.75rem; flex-wrap: wrap;"
        >
          <span>Could not load ruleset details: {s.detailLoadError}</span>
          <Button size="sm" onclick={s.handleRetryDetailLoad}>Retry</Button>
        </div>
      </Plate>
    {/if}

    <FilterBar aria-label="Ruleset filters">
      {#snippet meta()}
        {s.eligibleRecords.length.toLocaleString()} shown ·{' '}
        {((s.data?.records.length ?? 0) - s.eligibleRecords.length).toLocaleString()} filtered out
      {/snippet}

      <Button
        active={s.filter.requireCoherent}
        aria-pressed={s.filter.requireCoherent ? 'true' : 'false'}
        onclick={s.toggleCoherent}
        title="Hide rule combinations that contradict each other"
      >
        Valid rules
      </Button>
      <Button
        active={s.filter.requireGatePass}
        aria-pressed={s.filter.requireGatePass ? 'true' : 'false'}
        onclick={s.toggleGatePass}
        title="Hide rulesets that failed minimum balance or pacing checks"
      >
        Passes checks
      </Button>
      <Button
        active={Boolean(s.filter.activeSweepOnly)}
        aria-pressed={s.filter.activeSweepOnly ? 'true' : 'false'}
        disabled={!s.data?.activeSweepConfig && !s.filter.activeSweepOnly}
        onclick={s.toggleActiveSweepOnly}
        title={
          s.data?.activeSweepConfig
            ? 'Show only rulesets inside the currently checked sweep-config.json grid'
            : 'No active sweep configuration available in this dataset'
        }
      >
        Active sweep only
      </Button>
      <Select
        id="rules-board-filter"
        name="boardFilter"
        aria-label="Filter by board"
        value={s.filter.boardFilter}
        onchange={(e) => {
          const parsed = v.safeParse(BoardFilterSchema, e.currentTarget.value);
          if (parsed.success) {
            s.patchSearch(
              { board: parsed.output === 'all' ? undefined : parsed.output },
              { replace: true, reset: false },
            );
          }
        }}
      >
        <option value="all">All boards</option>
        <option value="open">{formatAxisValue('board', 'open')}</option>
        <option value="pm18">{formatAxisValue('board', 'pm18')}</option>
      </Select>
      <Select
        id="rules-hazard-move-filter"
        name="hazardMoveFilter"
        aria-label="Filter by hazard movement"
        value={s.filter.hazardMoveFilter}
        onchange={(e) => {
          const parsed = v.safeParse(HazardMoveSearchSchema, e.currentTarget.value);
          if (parsed.success) {
            s.patchSearch(
              { hazardMove: parsed.output === 'all' ? undefined : parsed.output },
              { replace: true, reset: false },
            );
          }
        }}
      >
        <option value="all">All hazard moves</option>
        <option value="stop">{formatAxisValue('hazard_move', 'stop')}</option>
        <option value="ricochet">{formatAxisValue('hazard_move', 'ricochet')}</option>
      </Select>
      <Select
        id="rules-min-n-filter"
        name="minAvgN"
        aria-label="Minimum games tested"
        value={String(s.filter.minAvgN)}
        onchange={(e) => {
          const val = Number(e.currentTarget.value);
          s.patchSearch(
            { minN: Number.isFinite(val) && val > 0 ? String(val) : undefined },
            { replace: true, reset: false },
          );
        }}
      >
        <option value="0">Any sample</option>
        <option value="24">24+ games</option>
        <option value="36">36+ games</option>
        <option value="84">84+ games</option>
        <option value="180">180+ games</option>
      </Select>
    </FilterBar>

    <RulesetSentence
      record={s.selectedRecord}
      effectiveRecord={s.effectiveSelected?.record ?? s.selectedRecord}
      previousRecord={s.previousRecord}
      baseline={s.baselineRecord}
      detail={s.effectiveSelected?.detail ?? s.detailFor(s.selectedRecord.key)}
      targetOverrideActive={Boolean(s.effectiveSelected?.isOverridden)}
      ladder={s.ladder}
      metric={s.deltaMetric}
      epoch={s.data.epoch}
      canGoBack={s.stepBackDepth > 0}
      targetOverrides={s.targetOverrides}
      onChangeTarget={s.handleChangeTarget}
      onApplyMonotonic={s.handleApplyMonotonic}
      onResetTargets={s.handleResetTargets}
      onFocusTargetCurves={
        s.detailFor(s.selectedRecord.key)?.targetCurves?.length ? scrollToTargetCurves : undefined
      }
      onSelect={s.selectKey}
      onBack={s.stepBack}
      onTogglePin={s.togglePin}
      bestAiTarget={s.bestAiTarget}
      bestAudienceTarget={s.bestAudienceTarget}
      bestTradeoffTarget={s.bestTradeoffTarget}
      onJumpGlobalBest={s.jumpGlobalBest}
      onJumpBestAudience={s.jumpBestAudience}
      onJumpPareto={s.jumpBestPareto}
    />

    <Plate>
      <PlateHeader title="AI Balance vs. Player Appeal" />
      <ParetoScatter
        records={s.data.records}
        frontier={s.frontier}
        selectedKey={s.selectedRecord.key}
        baselineKey={s.baselineRecord?.key ?? null}
        filter={s.filter}
        activeSweepConfig={s.data.activeSweepConfig}
        height="420px"
        onSelect={s.selectKey}
        onResetFilters={s.resetFilters}
      />
    </Plate>

    <PlaytestShortlistPlate
      items={shortlist}
      selectedKey={s.selectedRecord.key}
      subtitle="Distinct top rulesets from active filters"
      onSelectKey={s.selectKey}
    />

    <TopTradeoffsPlate
      frontier={s.frontier}
      selectedKey={s.selectedRecord.key}
      hasDecoupledTargets={s.hasDecoupledTargets}
      hrefForKey={s.hrefForKey}
      onSelect={s.selectKey}
    />

    <ConfigDossier
      record={s.effectiveSelected?.record ?? s.selectedRecord}
      baseline={s.baselineRecord}
      detail={s.effectiveSelected?.detail ?? s.detailFor(s.selectedRecord.key)}
      detailPending={s.selectedDetailPending}
      baselineDetail={s.detailFor(s.baselineRecord?.key)}
      targetOverrideSummary={s.effectiveSelected?.overrideSummary ?? null}
      targetOverrides={s.targetOverrides}
      onResetTargets={s.handleResetTargets}
      onPin={s.togglePin}
      wide
    />

    <Plate id="multi-single-rule-swaps">
      <PlateHeader title="Single-Rule Swaps">
        {#snippet controls()}
          <div class={styles.inlineControls}>
            {#each DELTA_OPTIONS as opt (opt.key)}
              <Button
                active={s.deltaMetric === opt.key}
                onclick={() =>
                  s.patchSearch(
                    { delta: opt.key === 'eb5' ? undefined : opt.key },
                    { replace: true, reset: false },
                  )
                }
              >
                {opt.label}
              </Button>
            {/each}
          </div>
        {/snippet}
      </PlateHeader>
      <DialLadder
        rows={s.ladder}
        metric={s.deltaMetric}
        pending={s.neighborhoodPending}
        onSelect={s.selectKey}
      />
    </Plate>

    <TargetCurvesPanel
      record={s.selectedRecord}
      detail={s.detailFor(s.selectedRecord.key)}
      detailPending={s.selectedDetailPending}
      overrides={s.targetOverrides}
      onChangeTarget={s.handleChangeTarget}
      onApplyMonotonic={s.handleApplyMonotonic}
      onResetOverrides={s.handleResetTargets}
      pendingPriorityKeys={s.gpuQueue.pendingPriorityKeys}
      requestingCellKeys={s.gpuQueue.requestingCellKeys}
      gpuQueueError={s.gpuQueue.queueError}
      onRequestGpuTest={(p, t, cellKey) => void s.handleRequestGpuTest(p, t, cellKey)}
      onRequestAllGpuTests={(cells) => void s.handleRequestAllGpuTests(cells)}
    />
  </PageShell>
{/if}
