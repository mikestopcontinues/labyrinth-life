import { BookOpen, Download, Star } from '@lucide/solid';
import { createDeferred, createMemo, createSignal, For, Match, Show, Switch } from 'solid-js';
import { getRoleStudioQuery } from '~/lib/client/queries';
import { useRoleStudioWorkingSet } from '~/lib/client/roleStudioState';
import { JsonExportDialog } from '~/lib/components/JsonExportDialog';
import { MetricGuideSheet } from '~/lib/components/MetricGuideSheet';
import { paths } from '~/router';
import { Badge, Button, LinkButton } from '~/ui';
import { RoleCardPlate } from './roles/RoleCardPlate';
import { RoleControlsBar } from './roles/RoleControlsBar';
import { RoleTablePlate } from './roles/RoleTablePlate';
import { ROLE_CARD_PAGE_SIZE, useRoleExplorerState } from './roles/useRoleExplorerState';
import { useRoleJobs } from './roles/useRoleJobs';
import styles from './RolesPage.module.css';

export default function RolesPage() {
  const data = createDeferred(() => getRoleStudioQuery());
  const ws = useRoleStudioWorkingSet(data);

  const [guideOpen, setGuideOpen] = createSignal(false);
  const [exportOpen, setExportOpen] = createSignal(false);

  const jobs = useRoleJobs({
    onEvaluatedCustomRole: (cardId, customText, savedOption) => {
      ws.applyEvaluatedOption(cardId, customText, savedOption);
    },
  });

  const explorer = useRoleExplorerState({
    ws,
    exportOpen,
    onHydrated: () => {
      jobs.hydrateAppliedJobs();
      void jobs.refreshJobs(true);
    },
    onClearEvalError: jobs.clearEvalError,
  });

  return (
    <>
      <div class={styles.roleStudio}>
        <header class={styles.pageHead}>
          <div class={styles.headTop}>
            <div class={styles.headTitleWrap}>
              <h1 class={styles.pageTitle}>Role Cards</h1>
              <Show
                when={
                  ws.workingBaselineAudit()?.canonicalObjectiveBefore && explorer.liveDeckScore()
                    ? {
                        beforeScore:
                          ws.workingBaselineAudit()!.canonicalObjectiveBefore!.totalObjective100,
                        live: explorer.liveDeckScore()!,
                      }
                    : null
                }
                fallback={
                  <Show when={explorer.baselineSummary().upgradedCount > 0}>
                    <Badge>
                      {explorer.baselineSummary().upgradedCount} edited · avg score{' '}
                      {explorer.baselineSummary().meanComp.toFixed(1)}
                    </Badge>
                  </Show>
                }
              >
                {(score) => {
                  const lift = () => score().live.totalObjective100 - score().beforeScore;
                  return (
                    <a href={paths.roles.health()} title="Open Deck Health breakdown">
                      <Badge tone="accent">
                        Deck Score {score().beforeScore.toFixed(1)} →{' '}
                        {score().live.totalObjective100.toFixed(1)} ({lift() >= 0 ? '+' : ''}
                        {lift().toFixed(1)}) · {score().live.modifiedCount} edited
                      </Badge>
                    </a>
                  );
                }}
              </Show>
            </div>
            <div class={styles.headActions}>
              <LinkButton href={paths.roles.rater()}>
                <Star size={13} strokeWidth={1.8} />
                <span>Rate Roles (1–5)</span>
              </LinkButton>
              <Button onClick={() => setGuideOpen(true)}>
                <BookOpen size={13} strokeWidth={1.8} />
                <span>Metric Guide</span>
              </Button>
              <Button variant="primary" onClick={() => setExportOpen(true)}>
                <Download size={13} strokeWidth={1.8} />
                <span>Export JSON</span>
              </Button>
            </div>
          </div>
        </header>

        <RoleControlsBar
          query={explorer.query()}
          sort={explorer.sortKey()}
          filter={explorer.filter()}
          dimFilters={explorer.dimFilters()}
          stemFilter={explorer.stemFilter()}
          viewMode={explorer.viewMode()}
          isSortStale={explorer.isSortStale()}
          shownCount={explorer.filtered().length}
          totalCount={ws.roles().length}
          counts={explorer.counts()}
          dimensionDropdownOptions={explorer.dimensionDropdownOptions()}
          hasActiveFilters={explorer.hasActiveFilters()}
          allVisibleQueued={explorer.allVisibleQueued()}
          isGenerating={jobs.isGenerating()}
          genActionBusy={jobs.genActionBusy()}
          genNotice={jobs.genNotice()}
          genError={jobs.genError()}
          activeJobs={jobs.activeJobs()}
          onQueryInput={explorer.setQuery}
          onSortChange={explorer.handleSortChange}
          onRerank={explorer.refreshBaselineSortSnapshot}
          onViewModeChange={explorer.setViewMode}
          onFilterChange={explorer.handleFilterChange}
          onDimensionFilterChange={explorer.handleDimensionFilterChange}
          onClearStemFilter={explorer.clearStemFilter}
          onResetAllFilters={explorer.resetAllFilters}
          onToggleQueueVisible={explorer.toggleQueueVisible}
          onClearQueue={explorer.clearQueue}
          onStartGenerateIdeas={() =>
            void jobs.handleStartGenerateIdeas(
              explorer.queuedRolesSortedWeakest(),
              ws.roles(),
              (r) => ws.activeText(r),
            )
          }
          onDismissGenNotice={() => jobs.setGenNotice(null)}
          onDismissGenError={() => jobs.setGenError(null)}
          onCancelJob={(jobId) => void jobs.handleCancelJob(jobId)}
        />

        <Switch>
          <Match when={explorer.viewMode() === 'table'}>
            <RoleTablePlate
              roleIds={explorer.filteredIds()}
              roleById={ws.roleById()}
              baselineRankMap={explorer.baselineRankMap()}
              getActiveOption={(r) => ws.activeOption(r)}
              getActiveText={(r) => ws.activeText(r)}
              getActiveTier={explorer.activeTier}
              isQueued={explorer.isQueued}
              onToggleQueue={explorer.toggleQueue}
              onOpenCardInGrid={explorer.openCardInGrid}
            />
          </Match>

          <Match when={explorer.viewMode() === 'grid'}>
            <div class={styles.roleGrid}>
              <For each={explorer.visibleCardIds()}>
                {(roleId) => {
                  const role = createMemo(() => ws.roleById().get(roleId));
                  return (
                    <Show when={role()}>
                      {(r) => (
                        <RoleCardPlate
                          role={r()}
                          rank={explorer.baselineRankMap().get(roleId) ?? r().deckRank}
                          canonicalTileLoops={data().canonicalTileLoops}
                          optionsEntry={ws.cardOptionsEntry(roleId)}
                          activeOption={ws.activeOption(r())}
                          chosenOptionNumber={ws.chosenOption()[roleId]}
                          customDraft={ws.customPrint()[roleId]}
                          liveText={ws.activeText(r())}
                          activeTier={explorer.activeTier(r())}
                          isEdited={ws.isCardEdited(r())}
                          isQueued={explorer.isQueued(r())}
                          ontologyValue={ws.activeDimensionValue(r(), 'ontology')}
                          worldLayerValue={ws.activeDimensionValue(r(), 'worldLayer')}
                          activeEvalJob={jobs.activeEvalJobByCard().get(roleId) ?? null}
                          isSubmittingEval={Boolean(jobs.submittingEvalByCard()[roleId])}
                          evalError={jobs.evalErrorByCard()[roleId] ?? null}
                          onToggleQueue={explorer.toggleQueue}
                          onSelectOption={(item, opt) => ws.selectOption(item, opt)}
                          onUpdateCustomText={explorer.updateCustomText}
                          onEvaluateCustom={(item) =>
                            void jobs.handleEvaluateCustom(item, ws.activeText(item))
                          }
                        />
                      )}
                    </Show>
                  );
                }}
              </For>
            </div>
            <Show when={explorer.visibleCardCount() < explorer.filteredIds().length}>
              <div ref={explorer.setLoadMoreSentinel} class={styles.loadMoreRow}>
                <Button
                  onClick={() =>
                    explorer.setVisibleCardCount((c) =>
                      Math.min(explorer.filteredIds().length, c + ROLE_CARD_PAGE_SIZE),
                    )
                  }
                >
                  Load more ({explorer.filteredIds().length - explorer.visibleCardCount()}{' '}
                  remaining)
                </Button>
                <Button
                  variant="quiet"
                  onClick={() => explorer.setVisibleCardCount(explorer.filteredIds().length)}
                >
                  Show all {explorer.filteredIds().length}
                </Button>
              </div>
            </Show>
          </Match>
        </Switch>
      </div>

      <MetricGuideSheet open={guideOpen()} onOpenChange={setGuideOpen} focusGroup="roles" />

      <JsonExportDialog
        open={exportOpen()}
        onOpenChange={setExportOpen}
        eyebrow="Role Explorer Export"
        title="Role edits & punch-up queue JSON"
        payload={explorer.exportPayload()}
      />
    </>
  );
}
