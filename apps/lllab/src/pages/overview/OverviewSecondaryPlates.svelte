<script lang="ts">
  import { CANONICAL_POWER_META, CardSvg, EIGHT_SHOWCASE_PAIRS } from '@lablife/ui/svelte';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import type { OverviewPayload } from '~/lib/domain/apiSchemas';
  import { resolveDeckCorridors } from '~/lib/domain/deckTiles';
  import type { OverviewRoleTierCounts } from '~/lib/domain/iconPresets';
  import { formatAxisValue, formatCompactAxisValue } from '~/lib/domain/ruleset';
  import type { computeSweepStats, resolveTargetRange } from '~/lib/domain/sweep';
  import {
    Badge,
    Cluster,
    DefinitionGrid,
    DefinitionItem,
    Disclosure,
    Grid,
    LinkButton,
    MetricGrid,
    MetricTile,
    Plate,
    PlateBody,
    PlateFooter,
    PlateHeader,
    Stack,
  } from '~/ui/svelte';
  import styles from '../OverviewPage.module.css';

  const PREVIEW_CARDS = EIGHT_SHOWCASE_PAIRS.slice(0, 4);

  function pluralize(count: number, singular: string, plural = `${singular}s`): string {
    return `${count} ${count === 1 ? singular : plural}`;
  }

  interface Props {
    readonly data: OverviewPayload;
    readonly sweepStats: ReturnType<typeof computeSweepStats>;
    readonly targetRange: ReturnType<typeof resolveTargetRange>;
    readonly roleStats: {
      readonly totalCards: number;
      readonly meanScore: number | null;
      readonly workingBaselineObjective: number | null;
      readonly tierCounts: OverviewRoleTierCounts | null;
      readonly editedCount: number;
      readonly customCount: number;
      readonly queuedCount: number;
    };
    readonly iconOverview: {
      readonly activeSetName: string;
      readonly changedFromWorking: number;
      readonly meanIconScore: number | null;
      readonly customOverrides: Readonly<Record<string, string>>;
    } | null;
  }

  let { data, sweepStats, targetRange, roleStats, iconOverview }: Props = $props();

  const tierBreakdown = $derived.by(() => {
    const tiers = roleStats.tierCounts;
    if (!tiers) return null;
    const top = tiers.top_classic ?? 0;
    const solid = tiers.solid_keeper ?? 0;
    const border = tiers.borderline ?? 0;
    const iter = tiers.iterate ?? 0;
    const sum = Math.max(1, top + solid + border + iter);
    return { top, solid, border, iter, sum };
  });

  const previewCards = $derived(
    PREVIEW_CARDS.map((pair, idx) => ({
      pair,
      idx,
      roleText: `${CANONICAL_POWER_META[pair[0]]?.displayName ?? pair[0]}\n&\n${CANONICAL_POWER_META[pair[1]]?.displayName ?? pair[1]}`,
      corridors: resolveDeckCorridors(data.canonicalTileLoops, null, pair),
      clipId: `ov-card-${idx}`,
    })),
  );
</script>

<Grid columns={2}>
  <Plate>
    <PlateHeader title="Active Sweep">
      {#snippet controls()}
        <LinkButton href="/rules/progress">
          Multi Progress <ArrowRight size={12} strokeWidth={1.8} aria-hidden="true" />
        </LinkButton>
      {/snippet}
    </PlateHeader>

    <PlateBody>
      <MetricGrid columns={2}>
        <MetricTile
          label="Status"
          value={data.sweep.status?.status ?? data.ruleset.bayesianRun?.status ?? 'idle'}
          note={
            data.sweep.status?.evalsPerSec
              ? `${Math.round(data.sweep.status.evalsPerSec).toLocaleString()} evals/s`
              : undefined
          }
        />
        <MetricTile
          label="Search Space"
          value={sweepStats.totalConfigs.toLocaleString()}
          note={`${(
            data.sweep.status?.measuredConfigs ??
            data.ruleset.bayesianRun?.measuredConfigs ??
            0
          ).toLocaleString()} measured`}
        />
        <MetricTile
          label="Point Targets"
          value={`${targetRange.min}–${targetRange.max} pts`}
          note={`step ${targetRange.coarseStep}`}
        />
        <MetricTile
          label="GPU Queue"
          value={String(data.sweep.pendingPriorityCount)}
          note={`${(
            data.sweep.status?.totalGames ??
            data.ruleset.bayesianRun?.totalGames ??
            0
          ).toLocaleString()} games`}
        />
      </MetricGrid>

      <Disclosure
        title="Grid & model details"
        summary={data.ruleset.model ?? `${data.sweep.config.axes.board.length} boards`}
      >
        <DefinitionGrid columns={2} class={styles.fullWidth}>
          <DefinitionItem label="Boards">
            <Cluster gap="xs">
              {#each data.sweep.config.axes.board as b (b)}
                <Badge>{formatAxisValue('board', b)}</Badge>
              {/each}
            </Cluster>
          </DefinitionItem>
          <DefinitionItem label="Hazard Move">
            <Cluster gap="xs">
              {#each data.sweep.config.axes.hazard_move as m (m)}
                <Badge>{formatAxisValue('hazard_move', m)}</Badge>
              {/each}
            </Cluster>
          </DefinitionItem>
          <DefinitionItem label="Sanctuary Slot">
            <Cluster gap="xs">
              {#each data.sweep.config.axes.sanctuary_slot as s (s)}
                <Badge>{formatCompactAxisValue('sanctuary_slot', s)}</Badge>
              {/each}
            </Cluster>
          </DefinitionItem>
          {#if data.ruleset.model}
            <DefinitionItem label="AI Model">
              <span class="mono">{data.ruleset.model}</span>
            </DefinitionItem>
          {/if}
        </DefinitionGrid>
      </Disclosure>
    </PlateBody>
  </Plate>

  <Plate>
    <PlateHeader title="Roles">
      {#snippet controls()}
        <LinkButton href="/roles/health" variant="quiet">Deck Health</LinkButton>
        <LinkButton href="/roles/rater" variant="quiet">Role Rater</LinkButton>
        <LinkButton href="/roles/cards">
          Cards <ArrowRight size={12} strokeWidth={1.8} aria-hidden="true" />
        </LinkButton>
      {/snippet}
    </PlateHeader>

    <PlateBody>
      <MetricGrid columns={2}>
        <MetricTile
          label="Working Deck"
          value={
            roleStats.workingBaselineObjective !== null
              ? roleStats.workingBaselineObjective.toFixed(1)
              : roleStats.meanScore !== null
                ? roleStats.meanScore.toFixed(1)
                : '—'
          }
          note={`${roleStats.totalCards} cards`}
        />
        <MetricTile
          label="Edited / Custom"
          value={`${roleStats.editedCount} / ${roleStats.customCount}`}
          note={`${roleStats.queuedCount} queued`}
        />
        <MetricTile
          label="Human Ratings"
          value={String(data.rater.totalRatings)}
          note={pluralize(data.rater.ratersCount, 'rater')}
        />
        <MetricTile
          label="Top Classics"
          value={String(roleStats.tierCounts?.top_classic ?? '—')}
          note={
            roleStats.tierCounts ? `${roleStats.tierCounts.iterate ?? 0} to iterate` : undefined
          }
        />
      </MetricGrid>
    </PlateBody>

    <PlateFooter>
      {#if tierBreakdown}
        <Stack gap="sm" class={styles.fullWidth}>
          <div class={styles.tierBar} role="img" aria-label="Role quality tier breakdown">
            <span
              class={styles.tierTop}
              style:width={`${(tierBreakdown.top / tierBreakdown.sum) * 100}%`}
            ></span>
            <span
              class={styles.tierSolid}
              style:width={`${(tierBreakdown.solid / tierBreakdown.sum) * 100}%`}
            ></span>
            <span
              class={styles.tierBorder}
              style:width={`${(tierBreakdown.border / tierBreakdown.sum) * 100}%`}
            ></span>
            <span
              class={styles.tierIterate}
              style:width={`${(tierBreakdown.iter / tierBreakdown.sum) * 100}%`}
            ></span>
          </div>
          <span class={[styles.footerCaption, 'mono']}>
            Top {tierBreakdown.top} · Solid {tierBreakdown.solid} · Borderline
            {tierBreakdown.border} · Iterate {tierBreakdown.iter}
          </span>
        </Stack>
      {:else}
        <span class={styles.footerCaption}>
          Open <a href="/roles/health">Deck Health</a> to inspect role quality tiers.
        </span>
      {/if}
    </PlateFooter>
  </Plate>
</Grid>

<Plate>
  <PlateHeader>
    {#snippet title()}
      Icons &amp; Cards
      {#if iconOverview}
        <span class={styles.subTitle}>
          {' '}
          · {iconOverview.activeSetName}
          {#if iconOverview.meanIconScore !== null}
            {` · ${iconOverview.meanIconScore.toFixed(1)} avg`}
          {/if}
          {#if iconOverview.changedFromWorking > 0}
            {` · ${iconOverview.changedFromWorking}/16 custom`}
          {/if}
        </span>
      {/if}
    {/snippet}
    {#snippet controls()}
      <LinkButton href="/style/overview" variant="quiet">Style Overview</LinkButton>
      <LinkButton href="/style/icons">
        Icon Config <ArrowRight size={12} strokeWidth={1.8} aria-hidden="true" />
      </LinkButton>
    {/snippet}
  </PlateHeader>

  <PlateBody>
    {#if iconOverview}
      <div class={styles.cardPreviewGrid}>
        {#each previewCards as card (card.clipId)}
          <div class={styles.previewCardCell}>
            <CardSvg
              roleText={card.roleText}
              powers={card.pair}
              corridors={card.corridors}
              clipId={card.clipId}
              iconOverrides={iconOverview.customOverrides}
            />
          </div>
        {/each}
      </div>
    {:else}
      <p class="prose-muted">Icon study not loaded.</p>
    {/if}
  </PlateBody>
</Plate>
