<script lang="ts">
  import { HUE_PAIRED_ORDER } from '@lablife/ui';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import * as v from 'valibot';
  import { useConfigDetails } from '~/lib/client/configDetails.svelte';
  import {
    buildProductionDefaultIconIds,
    ICON_STUDIO_STORAGE_KEY,
    IconStorageSchema,
    resolveIconSvgPath,
    type StoredIconState,
  } from '~/lib/client/iconStudioState';
  import { readStorage } from '~/lib/client/persisted';
  import { overviewQuerySpec, useQuery } from '~/lib/client/queries.svelte';
  import { ROLE_EXPLORER_STORAGE_KEY } from '~/lib/client/roleStudioState';
  import PlayerCountStrip from '~/lib/components/PlayerCountStrip.svelte';
  import PlaytestShortlistPlate from '~/lib/components/PlaytestShortlistPlate.svelte';
  import {
    formatIconPresetLabel,
    normalizeIconPresetId,
    normalizeOverviewTierCounts,
  } from '~/lib/domain/iconPresets';
  import { aiMetricValue, jointScoreValue } from '~/lib/domain/landscape';
  import { buildPlaytestHref } from '~/lib/domain/playtestLink';
  import { formatAxisValue, formatRulesetLines } from '~/lib/domain/ruleset';
  import { curatePlaytestShortlist } from '~/lib/domain/shortlist';
  import { computeSweepStats, resolveTargetRange } from '~/lib/domain/sweep';
  import { formatTargetVector, targetsEqual } from '~/lib/domain/targetOverrides';
  import {
    Badge,
    EmptyState,
    LinkButton,
    MetricGrid,
    MetricTile,
    PageHeader,
    PageShell,
    Plate,
    PlateBody,
    PlateHeader,
    PowerSwatch,
    Stack,
  } from '~/ui';
  import ConvergenceActionsPlates from './overview/ConvergenceActionsPlates.svelte';
  import OverviewSecondaryPlates from './overview/OverviewSecondaryPlates.svelte';
  import ReleaseConvergenceHeroPlate from './overview/ReleaseConvergenceHeroPlate.svelte';
  import styles from './OverviewPage.module.css';
  import { RULES_STORAGE_KEY } from './rules/rulesLandscapeHelpers';

  const SavedKeySchema = v.object({
    selectedKey: v.optional(v.string()),
    key: v.optional(v.string()),
  });

  const SavedRolesSchema = v.object({
    chosenOption: v.optional(v.record(v.string(), v.number())),
    customPrint: v.optional(v.record(v.string(), v.string())),
    queuedMap: v.optional(v.record(v.string(), v.boolean())),
  });

  function pluralize(count: number, singular: string, plural = `${singular}s`): string {
    return `${count} ${count === 1 ? singular : plural}`;
  }

  function readInitialSavedRulesetKey(): string | null {
    if (typeof window === 'undefined') return null;
    const rulesSaved = readStorage(RULES_STORAGE_KEY, v.nullable(SavedKeySchema), null);
    return rulesSaved?.selectedKey || rulesSaved?.key || null;
  }

  let savedRulesetKey = $state<string | null>(readInitialSavedRulesetKey());
  let savedRoles = $state.raw<v.InferOutput<typeof SavedRolesSchema> | null>(null);
  let savedIcons = $state.raw<StoredIconState | null>(null);

  let didLoadStorage = false;
  $effect(() => {
    if (didLoadStorage) return;
    didLoadStorage = true;
    savedRulesetKey = readInitialSavedRulesetKey();
    savedRoles = readStorage(ROLE_EXPLORER_STORAGE_KEY, v.nullable(SavedRolesSchema), null);
    savedIcons = readStorage(ICON_STUDIO_STORAGE_KEY, v.nullable(IconStorageSchema), null);
  });

  const query = useQuery(() => overviewQuerySpec(savedRulesetKey));
  const data = $derived(query.data ?? null);

  const selectedRecord = $derived.by(() => {
    const rs = data?.ruleset;
    if (!rs || !rs.ready || rs.candidates.length === 0) return null;
    if (savedRulesetKey) {
      const hit = rs.candidates.find((r) => r.key === savedRulesetKey);
      if (hit) return hit;
    }
    if (rs.defaultKey) {
      const def = rs.candidates.find((r) => r.key === rs.defaultKey);
      if (def) return def;
    }
    return rs.candidates[0] ?? null;
  });

  const detailFor = useConfigDetails(
    () => data?.ruleset.initialDetails ?? {},
    () => [selectedRecord?.key],
    () => data?.ruleset.epoch,
    () => data?.ruleset.snapshotVersion ?? data?.ruleset.generatedAt,
  );

  const selectedDetail = $derived(selectedRecord ? detailFor(selectedRecord.key) : null);
  const sweepStats = $derived(data ? computeSweepStats(data.sweep.config) : null);
  const targetRange = $derived(data ? resolveTargetRange(data.sweep.config) : null);

  const roleStats = $derived.by(() => {
    const srv = data?.audience.roles;
    if (!srv) return null;
    const loc = savedRoles;
    const locEdited = loc?.chosenOption
      ? Object.values(loc.chosenOption).filter((n) => n > 0).length
      : null;
    const locCustom = loc?.customPrint ? Object.keys(loc.customPrint).length : null;
    const locQueued = loc?.queuedMap
      ? Object.values(loc.queuedMap).filter((flag) => flag).length
      : null;

    return {
      totalCards: srv.totalCards,
      meanScore: srv.meanScore,
      workingBaselineObjective: srv.workingBaselineObjective,
      tierCounts: normalizeOverviewTierCounts(srv.tierCounts),
      editedCount: locEdited !== null ? locEdited : srv.backupEditedCount,
      customCount: locCustom !== null ? locCustom : srv.backupCustomCount,
      queuedCount: locQueued !== null ? locQueued : srv.backupQueuedCount,
    };
  });

  const iconOverview = $derived.by(() => {
    const icons = data?.audience.icons;
    if (!icons) return null;
    const rankedSets = icons.rankedSets ?? [];
    const working = icons.mikeWorkingSelection ?? {};
    const candidates = icons.setReferenced;
    const byId = new Map(candidates.map((c) => [c.id, c]));

    const loc = savedIcons;
    const activeSetId = normalizeIconPresetId(loc?.activeSetId);
    const setObj = rankedSets.find(
      (s) => s.setId === activeSetId || s.setId.toLowerCase() === activeSetId.toLowerCase(),
    );
    const activeSetName = formatIconPresetLabel(activeSetId, rankedSets);

    const hasExplicitSelection = Boolean(
      loc?.selectedByPower && Object.keys(loc.selectedByPower).length > 0,
    );
    const useLockedCanonicalDefaults = activeSetId === 'LOCKED_CANONICAL' && !hasExplicitSelection;
    const selectedByPower: Record<string, string> = useLockedCanonicalDefaults
      ? buildProductionDefaultIconIds(working)
      : {
          ...working,
          ...setObj?.iconsByPower,
          ...loc?.selectedByPower,
        };

    const customOverrides: Record<string, string> = {};
    let scoreSum = 0;
    let scoreCount = 0;
    let changedFromWorking = 0;

    for (const p of HUE_PAIRED_ORDER) {
      const id = selectedByPower[p];
      if (!useLockedCanonicalDefaults && id && working[p] && id !== working[p]) {
        changedFromWorking += 1;
      }
      const cand = id ? byId.get(id) : undefined;
      if (cand) {
        if (!useLockedCanonicalDefaults) {
          customOverrides[p] = resolveIconSvgPath(p, selectedByPower, byId);
        }
        scoreSum += cand.totalScore100;
        scoreCount += 1;
      }
    }

    return {
      activeSetName,
      changedFromWorking,
      meanIconScore: scoreCount > 0 ? scoreSum / scoreCount : null,
      customOverrides,
    };
  });

  const totalReports = $derived(data ? data.reports.rulesCount + data.reports.audienceCount : 0);
  const shortlist = $derived(
    data ? curatePlaytestShortlist(data.ruleset.candidates, selectedRecord, 4) : [],
  );

  const heroRecord = $derived.by(() => {
    if (!data) return null;
    const key = data.convergenceConfigKey;
    return (
      (key ? data.ruleset.candidates.find((c) => c.key === key) : undefined) ??
      selectedRecord ??
      null
    );
  });

  const selectedView = $derived.by(() => {
    const rec = selectedRecord;
    if (!rec) return null;
    const bayes = rec.bayes;
    const targetOpt = selectedDetail?.targetOpt ?? bayes?.targetOpt;
    const cells = selectedDetail?.cells ?? rec.cells;
    const aiScore = aiMetricValue(rec);
    const monotonicNote = !targetOpt
      ? `${rec.audience.teachMin.toFixed(1)}m teach`
      : !targetsEqual(targetOpt.optimal, targetOpt.monotonic)
        ? `Monotonic ${formatTargetVector(targetOpt.monotonic)}`
        : `${rec.audience.teachMin.toFixed(1)}m teach · ${rec.audience.playTimeMin}m play`;
    const ruleLines = formatRulesetLines(rec.axes);
    const coreExtras = [...ruleLines.turn.slice(2), ...ruleLines.hazardsVoid];
    return { rec, bayes, targetOpt, cells, aiScore, monotonicNote, ruleLines, coreExtras };
  });
</script>

{#if query.error && !data}
  <PageShell>
    <EmptyState
      variant="danger"
      role="alert"
      eyebrow="Overview unavailable"
      title="Could not load overview telemetry"
      description={query.error instanceof Error ? query.error.message : String(query.error)}
    />
  </PageShell>
{:else if !data || !sweepStats || !targetRange || !roleStats}
  <PageShell>
    <Plate>
      <PlateBody>Loading overview…</PlateBody>
    </Plate>
  </PageShell>
{:else}
  <PageShell>
    <PageHeader title="Overview">
      {#snippet actions()}
        {#if totalReports > 0}
          <LinkButton href="/reports" variant="quiet">
            {pluralize(totalReports, 'Report')}
          </LinkButton>
        {/if}
      {/snippet}
    </PageHeader>

    {#if data.releaseConvergence}
      <ReleaseConvergenceHeroPlate
        report={data.releaseConvergence}
        selectedConfigKey={data.convergenceConfigKey ?? null}
        selectedConfigSummary={
          heroRecord
            ? `${formatAxisValue('board', heroRecord.axes.board)} · ${formatAxisValue('hazard_move', heroRecord.axes.hazard_move)}`
            : null
        }
        requestedConfigKey={savedRulesetKey}
      />
      <ConvergenceActionsPlates
        gaps={data.releaseConvergence.gaps}
        opportunities={data.releaseConvergence.opportunities}
      />
    {/if}

    <Plate>
      <PlateHeader title="Selected Ruleset">
        {#snippet controls()}
          {#if selectedView}
            <LinkButton
              href={`/rules?key=${encodeURIComponent(selectedView.rec.key)}`}
              variant="quiet"
            >
              Inspect in Rules <ArrowRight size={12} strokeWidth={1.8} aria-hidden="true" />
            </LinkButton>
            <LinkButton
              href={buildPlaytestHref(selectedView.rec.axes, selectedView.targetOpt?.optimal)}
              target="_blank"
              rel="noopener noreferrer"
              variant="primary"
            >
              Play in Playtest
            </LinkButton>
          {:else}
            <LinkButton href="/rules" variant="primary">
              Open Rules <ArrowRight size={12} strokeWidth={1.9} aria-hidden="true" />
            </LinkButton>
          {/if}
        {/snippet}
      </PlateHeader>

      <PlateBody>
        {#if selectedView}
          <Stack gap="sm">
            <div class={styles.rulesetTitleRow}>
              <h3 class={styles.rulesetHeadline}>
                {formatAxisValue('board', selectedView.rec.axes.board)} ·{' '}
                {formatAxisValue('hazard_move', selectedView.rec.axes.hazard_move)}
              </h3>
              {#if selectedView.rec.jointParetoStd}
                <Badge tone="accent">Frontier</Badge>
              {/if}
            </div>
            <div class={styles.ruleSummary}>
              <div class={styles.ruleSummaryLine}>
                {#each selectedView.coreExtras as tok, idx (`${tok.text}:${tok.swatch ?? ''}`)}
                  {#if idx > 0}
                    <span class={styles.ruleDot} aria-hidden="true">·</span>
                  {/if}
                  <span class={styles.ruleItem}>
                    {#if tok.swatch}
                      <PowerSwatch color={tok.swatch} />
                    {/if}
                    {tok.text}
                  </span>
                {/each}
              </div>
              <div class={styles.ruleSummaryLine}>
                {#each
                  selectedView.ruleLines
                    .powersEndgame as tok, idx (`${tok.text}:${tok.swatch ?? ''}`)
                }
                  {#if idx > 0}
                    <span class={styles.ruleDot} aria-hidden="true">·</span>
                  {/if}
                  <span class={styles.ruleItem}>
                    {#if tok.swatch}
                      <PowerSwatch color={tok.swatch} />
                    {/if}
                    {tok.text}
                  </span>
                {/each}
              </div>
            </div>
          </Stack>

          <MetricGrid columns={4}>
            <MetricTile
              label="Combined Score"
              value={(selectedView.bayes?.joint5Mean ?? jointScoreValue(selectedView.rec)).toFixed(
                2,
              )}
              note={
                selectedView.bayes
                  ? `90% CI [${selectedView.bayes.joint5Ci90[0].toFixed(1)}, ${selectedView.bayes.joint5Ci90[1].toFixed(1)}]`
                  : '2P–5P combined'
              }
            />
            <MetricTile
              label="AI Balance"
              value={selectedView.aiScore.toFixed(2)}
              note={`${selectedView.rec.ai.avgN} games avg · ${
                selectedView.bayes
                  ? `${(selectedView.bayes.pGatePass * 100).toFixed(0)}% pass`
                  : selectedView.rec.okAll
                    ? 'passes checks'
                    : 'check warning'
              }`}
            />
            <MetricTile
              label="BGG Rating"
              value={(
                selectedView.rec.audience.cqrBgg ?? selectedView.rec.audience.coalition
              ).toFixed(2)}
              note={
                selectedView.rec.audience.cqr80
                  ? `80% CI [${selectedView.rec.audience.cqr80[0].toFixed(2)}, ${selectedView.rec.audience.cqr80[1].toFixed(2)}]`
                  : 'Forecast'
              }
            />
            <MetricTile
              label="Optimal Targets (2P–5P)"
              value={
                selectedView.targetOpt ? formatTargetVector(selectedView.targetOpt.optimal) : '—'
              }
              note={selectedView.monotonicNote}
            />
          </MetricGrid>

          {#if selectedView.cells.length > 0}
            <div class={styles.stripSection}>
              <PlayerCountStrip record={selectedView.rec} detail={selectedDetail} />
            </div>
          {/if}
        {:else}
          <p class="prose-muted">No active ruleset loaded from live data.</p>
        {/if}
      </PlateBody>
    </Plate>

    <PlaytestShortlistPlate
      items={shortlist}
      selectedKey={selectedRecord?.key ?? null}
      subtitle="Distinct top rulesets across boards"
      hrefForKey={(key) => `/rules?key=${encodeURIComponent(key)}`}
    />

    <OverviewSecondaryPlates {data} {sweepStats} {targetRange} {roleStats} {iconOverview} />
  </PageShell>
{/if}
