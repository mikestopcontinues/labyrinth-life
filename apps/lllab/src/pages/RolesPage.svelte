<script lang="ts">
  import BookOpen from '@lucide/svelte/icons/book-open';
  import Download from '@lucide/svelte/icons/download';
  import Star from '@lucide/svelte/icons/star';
  import { roleStudioQuerySpec, useQuery } from '~/lib/client/queries.svelte';
  import JsonExportDialog from '~/lib/components/JsonExportDialog.svelte';
  import MetricGuideSheet from '~/lib/components/MetricGuideSheet.svelte';
  import { Badge, Button, EmptyState, LinkButton } from '~/ui';
  import RoleCardPlate from './roles/RoleCardPlate.svelte';
  import RoleControlsBar from './roles/RoleControlsBar.svelte';
  import RoleTablePlate from './roles/RoleTablePlate.svelte';
  import { ROLE_CARD_PAGE_SIZE, useRoleExplorerState } from './roles/useRoleExplorerState.svelte';
  import { useRoleJobs } from './roles/useRoleJobs.svelte';
  import { useRoleStudioWorkingSet } from './roles/useRoleStudioWorkingSet.svelte';
  import styles from './RolesPage.module.css';

  const roleQuery = useQuery(() => roleStudioQuerySpec());
  const ws = useRoleStudioWorkingSet(() => roleQuery.data);

  let guideOpen = $state(false);
  let exportOpen = $state(false);

  const jobs = useRoleJobs({
    onEvaluatedCustomRole: (cardId, customText, savedOption) => {
      ws.applyEvaluatedOption(cardId, customText, savedOption);
    },
  });

  const explorer = useRoleExplorerState({
    ws,
    getExportOpen: () => exportOpen,
    onHydrated: () => {
      jobs.hydrateAppliedJobs();
      void jobs.refreshJobs(true);
    },
    onClearEvalError: (roleId) => jobs.clearEvalError(roleId),
  });

  function attachSentinel(el: HTMLDivElement): () => void {
    explorer.setLoadMoreSentinel(el);
    return () => explorer.setLoadMoreSentinel(null);
  }

  const headScore = $derived.by(() => {
    const before = ws.workingBaselineAudit?.canonicalObjectiveBefore?.totalObjective100;
    const live = explorer.liveDeckScore;
    if (before === undefined || !live) return null;
    return {
      beforeScore: before,
      live,
      lift: live.totalObjective100 - before,
    };
  });

  const visibleRoleCards = $derived.by(() =>
    explorer.visibleCardIds.flatMap((roleId) => {
      const role = ws.roleById.get(roleId);
      return role ? [{ roleId, role }] : [];
    }),
  );
</script>

<div class={styles.roleStudio}>
  <header class={styles.pageHead}>
    <div class={styles.headTop}>
      <div class={styles.headTitleWrap}>
        <h1 class={styles.pageTitle}>Role Cards</h1>
        {#if headScore}
          <a href="/roles/health" title="Open Deck Health breakdown">
            <Badge tone="accent">
              Deck Score {headScore.beforeScore.toFixed(1)} →
              {headScore.live.totalObjective100.toFixed(1)} ({headScore.lift >= 0
                ? '+'
                : ''}{headScore.lift.toFixed(1)}) · {headScore.live.modifiedCount} edited
            </Badge>
          </a>
        {:else if explorer.baselineSummary.upgradedCount > 0}
          <Badge>
            {explorer.baselineSummary.upgradedCount} edited · avg score
            {explorer.baselineSummary.meanComp.toFixed(1)}
          </Badge>
        {/if}
      </div>
      <div class={styles.headActions}>
        <LinkButton href="/roles/rater">
          <Star size={13} strokeWidth={1.8} aria-hidden="true" />
          <span>Rate Roles (1–5)</span>
        </LinkButton>
        <Button onclick={() => (guideOpen = true)}>
          <BookOpen size={13} strokeWidth={1.8} aria-hidden="true" />
          <span>Metric Guide</span>
        </Button>
        <Button variant="primary" onclick={() => (exportOpen = true)}>
          <Download size={13} strokeWidth={1.8} aria-hidden="true" />
          <span>Export JSON</span>
        </Button>
      </div>
    </div>
  </header>

  {#if roleQuery.error && !roleQuery.data}
    <EmptyState
      variant="danger"
      role="alert"
      title="Could not load role studio"
      description={
        roleQuery.error instanceof Error ? roleQuery.error.message : String(roleQuery.error)
      }
    />
  {:else if roleQuery.loading && !roleQuery.data}
    <EmptyState title="Loading role cards…" description="Fetching ranked deck and critic scores." />
  {:else}
    <RoleControlsBar
      query={explorer.query}
      sort={explorer.sortKey}
      filter={explorer.filter}
      dimFilters={explorer.dimFilters}
      stemFilter={explorer.stemFilter}
      viewMode={explorer.viewMode}
      isSortStale={explorer.isSortStale}
      shownCount={explorer.filtered.length}
      totalCount={ws.roles.length}
      counts={explorer.counts}
      dimensionDropdownOptions={explorer.dimensionDropdownOptions}
      hasActiveFilters={explorer.hasActiveFilters}
      allVisibleQueued={explorer.allVisibleQueued}
      isGenerating={jobs.isGenerating}
      genActionBusy={jobs.genActionBusy}
      genNotice={jobs.genNotice}
      genError={jobs.genError}
      schemaError={jobs.schemaError}
      activeJobs={jobs.activeJobs}
      onQueryInput={explorer.handleQueryInput}
      onSortChange={explorer.handleSortChange}
      onRerank={explorer.refreshBaselineSortSnapshot}
      onViewModeChange={explorer.handleViewModeChange}
      onFilterChange={explorer.handleFilterChange}
      onDimensionFilterChange={explorer.handleDimensionFilterChange}
      onClearStemFilter={explorer.clearStemFilter}
      onResetAllFilters={explorer.resetAllFilters}
      onToggleQueueVisible={explorer.toggleQueueVisible}
      onClearQueue={explorer.clearQueue}
      onStartGenerateIdeas={() =>
        void jobs.handleStartGenerateIdeas(explorer.queuedRolesSortedWeakest(), ws.roles, (r) =>
          ws.activeText(r),
        )
      }
      onDismissGenNotice={() => jobs.setGenNotice(null)}
      onDismissGenError={() => jobs.dismissGenError()}
      onDismissSchemaError={() => jobs.dismissSchemaError()}
      onCancelJob={(jobId) => void jobs.handleCancelJob(jobId)}
    />

    {#if explorer.viewMode === 'table'}
      <RoleTablePlate
        roleIds={explorer.filteredIds}
        roleById={ws.roleById}
        baselineRankMap={explorer.baselineRankMap}
        getActiveOption={(r) => ws.activeOption(r)}
        getActiveText={(r) => ws.activeText(r)}
        getActiveTier={(r) => explorer.activeTier(r)}
        isQueued={(r) => explorer.isQueued(r)}
        onToggleQueue={explorer.toggleQueue}
        onOpenCardInGrid={explorer.openCardInGrid}
      />
    {:else}
      <div class={styles.roleGrid}>
        {#each visibleRoleCards as item (item.roleId)}
          <RoleCardPlate
            role={item.role}
            rank={explorer.baselineRankMap.get(item.roleId) ?? item.role.deckRank}
            canonicalTileLoops={roleQuery.data?.canonicalTileLoops ?? null}
            optionsEntry={ws.cardOptionsEntry(item.roleId)}
            activeOption={ws.activeOption(item.role)}
            chosenOptionNumber={ws.chosenOption[item.roleId]}
            customDraft={ws.customPrint[item.roleId]}
            liveText={ws.activeText(item.role)}
            activeTier={explorer.activeTier(item.role)}
            isEdited={ws.isCardEdited(item.role)}
            isQueued={explorer.isQueued(item.role)}
            ontologyValue={ws.activeDimensionValue(item.role, 'ontology')}
            worldLayerValue={ws.activeDimensionValue(item.role, 'worldLayer')}
            activeEvalJob={jobs.activeEvalJobByCard.get(item.roleId) ?? null}
            isSubmittingEval={Boolean(jobs.submittingEvalByCard[item.roleId])}
            evalError={jobs.evalErrorByCard[item.roleId] ?? null}
            onToggleQueue={explorer.toggleQueue}
            onSelectOption={(r, opt) => ws.selectOption(r, opt)}
            onUpdateCustomText={explorer.updateCustomText}
            onEvaluateCustom={(r) => void jobs.handleEvaluateCustom(r, ws.activeText(r))}
          />
        {/each}
      </div>

      {#if explorer.visibleCardCount < explorer.filteredIds.length}
        <div {@attach attachSentinel} class={styles.loadMoreRow}>
          <Button
            onclick={() =>
              explorer.setVisibleCardCount(
                Math.min(
                  explorer.filteredIds.length,
                  explorer.visibleCardCount + ROLE_CARD_PAGE_SIZE,
                ),
              )
            }
          >
            Load more ({explorer.filteredIds.length - explorer.visibleCardCount} remaining)
          </Button>
          <Button
            variant="quiet"
            onclick={() => explorer.setVisibleCardCount(explorer.filteredIds.length)}
          >
            Show all {explorer.filteredIds.length}
          </Button>
        </div>
      {/if}
    {/if}
  {/if}
</div>

<MetricGuideSheet bind:open={guideOpen} focusGroup="roles" />

<JsonExportDialog
  bind:open={exportOpen}
  eyebrow="Role Explorer Export"
  title="Role edits & punch-up queue JSON"
  payload={explorer.exportPayload}
/>
