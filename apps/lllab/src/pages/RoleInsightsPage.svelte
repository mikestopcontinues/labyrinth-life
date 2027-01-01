<script lang="ts">
  import { goto } from '$app/navigation';
  import { PowerPill } from '@lablife/ui/svelte';
  import Keyboard from '@lucide/svelte/icons/keyboard';
  import { humanRoleRaterQuerySpec, useQuery } from '~/lib/client/queries.svelte';
  import {
    humanRaterCategory,
    humanSyntacticFrame,
    type CategoryPpiShift,
    type ConsensusMatrixItem,
    type RaterProfileSummary,
    type RoleDisagreementItem,
  } from '~/lib/domain/humanRoleRater';
  import { humanCategory } from '~/lib/domain/roleHealth';
  import {
    Badge,
    DataTable,
    EmptyState,
    LinkButton,
    MetricGrid,
    MetricTile,
    PageHeader,
    PageShell,
    Plate,
    PlateBody,
    PlateHeader,
    TableScroll,
  } from '~/ui/svelte';
  import styles from './RoleRatePage.module.css';

  function formatShortTime(iso: string): string {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return '—';
    const diffMin = Math.round((Date.now() - d.getTime()) / 60_000);
    if (diffMin < 1) return 'Just now';
    if (diffMin < 60) return `${diffMin}m ago`;
    const diffHr = Math.round(diffMin / 60);
    if (diffHr < 24) return `${diffHr}h ago`;
    return d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
  }

  function formatSigned(val: number, digits = 2): string {
    return `${val >= 0 ? '+' : ''}${val.toFixed(digits)}`;
  }

  function formatRaterScoresLine(
    item: ConsensusMatrixItem,
    raters: readonly RaterProfileSummary[],
  ): string {
    const ordered = raters
      .filter((r) => item.raterScores[r.raterSlug] !== undefined)
      .map((r) => `${r.raterName} ${item.raterScores[r.raterSlug]}★`);
    if (ordered.length > 0) return ordered.join(' · ');
    return Object.entries(item.raterScores)
      .map(([slug, score]) => `${slug} ${score}★`)
      .join(' · ');
  }

  const raterQuery = useQuery(() => humanRoleRaterQuerySpec());
  const pool = $derived(raterQuery.data?.pool ?? null);
  const poolRoles = $derived(pool?.roles ?? []);
  const summary = $derived(raterQuery.data?.summary ?? null);

  const raterNameBySlug = $derived.by(() => {
    const map = new Map<string, string>();
    for (const r of summary?.raters ?? []) map.set(r.raterSlug, r.raterName);
    return map;
  });

  const useFullOverlapReliability = $derived((summary?.mutualOverlapCount ?? 0) >= 16);
  const reliabilityLabel = $derived(
    useFullOverlapReliability ? 'Inter-rater reliability' : 'Inter-rater anchors',
  );
  const reliabilityValue = $derived.by(() => {
    if (!summary) return '—';
    if (useFullOverlapReliability) {
      if (summary.mutualOverlapInterRaterCorrelation !== null) {
        return `r = ${formatSigned(summary.mutualOverlapInterRaterCorrelation, 3)}`;
      }
      if (summary.mutualOverlapWithinAiPairwisePct !== null) {
        return `${summary.mutualOverlapWithinAiPairwisePct.toFixed(1)}%`;
      }
      return '—';
    }
    return summary.sharedAnchorInterRaterCorrelation !== null
      ? `r = ${summary.sharedAnchorInterRaterCorrelation.toFixed(2)}`
      : '—';
  });
  const reliabilityNote = $derived.by(() => {
    if (!summary) return 'needs ≥ 2 raters on shared anchors';
    if (useFullOverlapReliability) {
      const aiPart =
        summary.mutualOverlapWithinAiPairwisePct !== null
          ? ` · ${summary.mutualOverlapWithinAiPairwisePct.toFixed(1)}% AI agree`
          : '';
      return `${summary.mutualOverlapCount} shared cards${aiPart}`;
    }
    return 'needs ≥ 2 raters on shared anchors';
  });

  const craft = $derived.by(() => {
    const c = summary?.deconfoundedCraftVsFamiliarity;
    if (!c || c.canonicalCount === 0 || c.syntheticCount === 0) return null;
    if (c.authorCanonicalMean1To5 === null && c.coldReaderCanonicalMean1To5 === null) return null;
    return c;
  });

  const hasConsensusMatrix = $derived.by(() => {
    if (!summary) return false;
    return (
      summary.mutualOverlapCount >= 1 &&
      (summary.consensusClassics.length > 0 ||
        summary.consensusAiBreakthroughs.length > 0 ||
        summary.unanimousAiSlop.length > 0 ||
        summary.coldReaderBlindSpots.length > 0 ||
        summary.coldReaderSleepers.length > 0)
    );
  });

  function openRater(raterName: string): void {
    const qs = new URLSearchParams({ rater: raterName });
    void goto(`/roles/rater?${qs.toString()}`);
  }
</script>

{#snippet ppiTable(
  title: string,
  rows: readonly CategoryPpiShift[],
  labelFn: (cat: string) => string,
)}
  <Plate class={styles.insightCard}>
    <div class={styles.insightCardHead}>
      <h3>{title}</h3>
    </div>
    {#if rows.length === 0}
      <p class={['prose-muted', styles.emptyNote]}>No human ratings in this breakdown yet.</p>
    {:else}
      <TableScroll>
        <DataTable>
          <thead>
            <tr>
              <th>Category</th>
              <th class="num">n</th>
              <th class="num">Human</th>
              <th class="num">Model</th>
              <th class="num">Shift (Δ ± 95% CI)</th>
            </tr>
          </thead>
          <tbody>
            {#each rows as row (row.category)}
              <tr>
                <td>{labelFn(row.category)}</td>
                <td class="num mono">{row.humanSampleCount}</td>
                <td class="num mono">{row.meanNormalizedHuman1To5.toFixed(2)}</td>
                <td class="num mono">{row.meanModelImplied1To5.toFixed(2)}</td>
                <td
                  class={[
                    'num mono',
                    row.ppiResidualHumanMinusModel >= 0.2
                      ? styles.deltaPos
                      : row.ppiResidualHumanMinusModel <= -0.2
                        ? styles.deltaNeg
                        : styles.deltaNeutral,
                  ]}
                >
                  {formatSigned(row.ppiResidualHumanMinusModel)} ± {row.halfWidth95.toFixed(2)}
                </td>
              </tr>
            {/each}
          </tbody>
        </DataTable>
      </TableScroll>
    {/if}
  </Plate>
{/snippet}

{#snippet disagreementList(
  title: string,
  items: readonly RoleDisagreementItem[],
  emptyText: string,
  tone: 'pos' | 'neg',
)}
  <Plate class={styles.insightCard}>
    <div class={styles.insightCardHead}>
      <h3>{title}</h3>
    </div>
    {#if items.length === 0}
      <p class={['prose-muted', styles.emptyNote]}>{emptyText}</p>
    {:else}
      <ul class={styles.disagreeList}>
        {#each items as item (item.roleKey)}
          <li class={styles.disagreeItem}>
            <div class={styles.disagreeMain}>
              <span class={styles.disagreeName}>{item.flatName}</span>
              <div class={styles.disagreeMeta}>
                <span class="mono">{item.cardId}</span>
                <PowerPill power={item.powers[0]} size="sm" />
                <PowerPill power={item.powers[1]} size="sm" />
              </div>
            </div>
            <div class={styles.disagreeScores}>
              <span class={['mono', tone === 'pos' ? styles.deltaPos : styles.deltaNeg]}>
                Human {item.humanMean1To5.toFixed(2)}/5
              </span>
              <span class={['mono', styles.modelMuted]}>
                Model {item.modelComposite100.toFixed(1)} · n={item.raterCount}
              </span>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </Plate>
{/snippet}

{#snippet consensusCard(
  title: string,
  items: readonly ConsensusMatrixItem[],
  raters: readonly RaterProfileSummary[],
  emptyText: string,
  tone: 'pos' | 'neg' | 'neutral',
  twoColGrid = false,
)}
  <Plate class={styles.insightCard}>
    <div class={styles.insightCardHeadRow}>
      <h3>{title}</h3>
      {#if items.length > 0}
        <Badge>{items.length}</Badge>
      {/if}
    </div>
    {#if items.length === 0}
      <p class={['prose-muted', styles.emptyNote]}>{emptyText}</p>
    {:else}
      <ul class={[styles.disagreeList, twoColGrid && styles.consensusTwoColList]}>
        {#each items as item (item.roleKey)}
          <li class={styles.disagreeItem}>
            <div class={styles.disagreeMain}>
              <span class={styles.disagreeName}>{item.flatName}</span>
              <div class={styles.disagreeMeta}>
                <span class="mono">{item.cardId}</span>
                <PowerPill power={item.powers[0]} size="sm" />
                <PowerPill power={item.powers[1]} size="sm" />
              </div>
            </div>
            <div class={styles.disagreeScores}>
              <span
                class={[
                  'mono',
                  tone === 'pos'
                    ? styles.deltaPos
                    : tone === 'neg'
                      ? styles.deltaNeg
                      : styles.deltaNeutral,
                ]}
              >
                {formatRaterScoresLine(item, raters)}
              </span>
              <span class={['mono', styles.modelMuted]}>
                Avg {item.humanMean1To5.toFixed(1)}★ · Model {item.modelComposite100.toFixed(1)}
              </span>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </Plate>
{/snippet}

<PageShell>
  <PageHeader title="Rater Insights">
    {#snippet actions()}
      <LinkButton href="/roles/rater" variant="primary">
        <Keyboard size={13} strokeWidth={1.8} aria-hidden="true" />
        <span>Open Role Rater</span>
      </LinkButton>
    {/snippet}
  </PageHeader>

  {#if raterQuery.error && !raterQuery.data}
    <EmptyState
      variant="danger"
      role="alert"
      title="Could not load rater insights"
      description={
        raterQuery.error instanceof Error ? raterQuery.error.message : String(raterQuery.error)
      }
    />
  {:else if raterQuery.loading && !raterQuery.data}
    <EmptyState title="Loading rater insights…" description="Fetching calibration summaries." />
  {:else if !pool || !summary}
    <EmptyState title="Calibration pool not found">
      {#snippet description()}
        Expected <code>audience/human-role-calibration-pool.json</code> in{' '}
        <code>lllab-data/</code>.
      {/snippet}
    </EmptyState>
  {:else}
    <div class={styles.insightsWrap} id="human-role-insights">
      <MetricGrid columns={4}>
        <MetricTile
          label="Human ratings"
          value={String(summary.totalRatingsCount)}
          note={`across ${summary.distinctRolesRatedCount}/${poolRoles.length} roles`}
        />
        <MetricTile
          label="People asked"
          value={String(summary.distinctRatersCount)}
          note="tracked in roster"
        />
        <MetricTile
          label="Human–Model agreement"
          value={
            summary.overallHumanModelPairwiseConcordancePct !== null
              ? `${summary.overallHumanModelPairwiseConcordancePct.toFixed(1)}%`
              : '—'
          }
          note="pairwise rank concordance"
        />
        <MetricTile label={reliabilityLabel} value={reliabilityValue} note={reliabilityNote} />
      </MetricGrid>

      <Plate class={styles.insightCard}>
        <div class={styles.insightCardHead}>
          <h3>Rater Roster</h3>
        </div>
        {#if summary.raters.length === 0}
          <p class={['prose-muted', styles.emptyNote]}>
            Nobody has completed a rating yet. Open Role Rater and rate the first card to start the
            roster.
          </p>
        {:else}
          <TableScroll>
            <DataTable interactive>
              <thead>
                <tr>
                  <th>Name</th>
                  <th class="num">Rated</th>
                  <th class="num">Avg (1–5)</th>
                  <th class="num">Scale Offset</th>
                  <th class="num">Model Agree</th>
                  <th>Top Comedy Tone</th>
                  <th>Last Active</th>
                </tr>
              </thead>
              <tbody>
                {#each summary.raters as r (r.raterSlug)}
                  <tr
                    tabindex="0"
                    class={styles.rosterRow}
                    onclick={() => openRater(r.raterName)}
                    onkeydown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault();
                        openRater(r.raterName);
                      }
                    }}
                  >
                    <td><strong>{r.raterName}</strong></td>
                    <td class="num mono">{r.ratingsCount}/{poolRoles.length}</td>
                    <td class="num mono">{r.meanRating1To5.toFixed(2)}</td>
                    <td class="num mono">{formatSigned(r.anchorOffsetVsGroup)}</td>
                    <td class="num mono">{r.modelPairwiseAgreementPct.toFixed(1)}%</td>
                    <td>{r.favoriteTone ? humanCategory(r.favoriteTone) : '—'}</td>
                    <td class="mono">{formatShortTime(r.lastRatedAt)}</td>
                  </tr>
                {/each}
              </tbody>
            </DataTable>
          </TableScroll>
        {/if}
      </Plate>

      {#if craft}
        <Plate>
          <PlateHeader title="Craft vs. Familiarity (Original vs. AI)" />
          <PlateBody>
            <MetricGrid columns={4}>
              <MetricTile
                label={`${craft.authorRaterSlug ? (raterNameBySlug.get(craft.authorRaterSlug) ?? craft.authorRaterSlug) : 'Author'} (Original vs. AI)`}
                value={
                  craft.authorCanonicalMean1To5 !== null && craft.authorSyntheticMean1To5 !== null
                    ? `${craft.authorCanonicalMean1To5.toFixed(2)} vs ${craft.authorSyntheticMean1To5.toFixed(2)}★`
                    : '—'
                }
                note={
                  craft.authorCanonicalMean1To5 !== null && craft.authorSyntheticMean1To5 !== null
                    ? `total gap ${formatSigned(craft.authorCanonicalMean1To5 - craft.authorSyntheticMean1To5)}★ · ${craft.canonicalCount} orig / ${craft.syntheticCount} AI`
                    : `${craft.canonicalCount} orig / ${craft.syntheticCount} AI`
                }
              />
              <MetricTile
                label={`${craft.coldReaderSlug ? (raterNameBySlug.get(craft.coldReaderSlug) ?? craft.coldReaderSlug) : 'Cold reader'} (Cold Reader)`}
                value={
                  craft.coldReaderCanonicalMean1To5 !== null &&
                  craft.coldReaderSyntheticMean1To5 !== null
                    ? `${craft.coldReaderCanonicalMean1To5.toFixed(2)} vs ${craft.coldReaderSyntheticMean1To5.toFixed(2)}★`
                    : '—'
                }
                note={
                  craft.coldReaderCraftGapStars !== null
                    ? `true craft gap ${formatSigned(craft.coldReaderCraftGapStars)}★`
                    : 'needs 2nd rater'
                }
              />
              <MetricTile
                label="Creator Familiarity"
                value={
                  craft.creatorFamiliarityGapStars !== null
                    ? `${formatSigned(craft.creatorFamiliarityGapStars)}★`
                    : '—'
                }
                note={
                  craft.creatorFamiliarityGapStars !== null
                    ? `${craft.authorRaterSlug ? (raterNameBySlug.get(craft.authorRaterSlug) ?? craft.authorRaterSlug) : 'Author'} gap minus ${craft.coldReaderSlug ? (raterNameBySlug.get(craft.coldReaderSlug) ?? craft.coldReaderSlug) : 'Cold reader'}`
                    : 'needs 2nd rater'
                }
              />
              <MetricTile
                label="LLM Self-Preference"
                value={`${formatSigned(craft.modelSelfPreferencePts, 1)} pts`}
                note={`AI ${craft.syntheticModelMean100.toFixed(1)} vs Orig ${craft.canonicalModelMean100.toFixed(1)}`}
              />
            </MetricGrid>
          </PlateBody>
        </Plate>
      {/if}

      {#if hasConsensusMatrix}
        <div class={styles.twoCol}>
          {@render consensusCard(
            'Consensus Classics',
            summary.consensusClassics,
            summary.raters,
            'No original roles averaged ≥ 4.0★ across both raters yet.',
            'pos',
          )}
          {@render consensusCard(
            'Consensus AI Breakthroughs',
            summary.consensusAiBreakthroughs,
            summary.raters,
            'No AI candidates rated ≥ 3★ by every rater (avg ≥ 3.5★) yet.',
            'pos',
          )}
        </div>

        <div class={styles.twoCol}>
          {@render consensusCard(
            'Cold-Reader Blind Spots',
            summary.coldReaderBlindSpots,
            summary.raters,
            'No author-liked originals rated ≤ 2★ by the cold reader yet.',
            'neutral',
          )}
          {@render consensusCard(
            'Cold-Reader Sleepers',
            summary.coldReaderSleepers,
            summary.raters,
            'No cold-reader favorites (≥ 4★) rated ≤ 2★ by the author yet.',
            'pos',
          )}
        </div>

        {@render consensusCard(
          'Unanimous AI Slop (1★ / 1★)',
          summary.unanimousAiSlop,
          summary.raters,
          'No unanimous 1★ AI rejections yet.',
          'neg',
          true,
        )}
      {/if}

      <div class={styles.twoCol}>
        {@render ppiTable('Comedy Tone Shifts', summary.ppiByRegister, humanRaterCategory)}
        {@render ppiTable('Syntactic Shifts', summary.ppiBySyntacticFrame, humanSyntacticFrame)}
      </div>

      <div class={styles.twoCol}>
        {@render ppiTable('Ontology Shifts', summary.ppiByOntology, humanRaterCategory)}
        {@render ppiTable('World & Setting Shifts', summary.ppiByWorldLayer, humanRaterCategory)}
      </div>

      <div class={styles.twoCol}>
        {@render disagreementList(
          'Human-Loved Sleepers',
          summary.humanLovedSleepers,
          'No sleepers detected yet.',
          'pos',
        )}
        {@render disagreementList(
          'Model-Overrated Roles',
          summary.modelOverratedFalsePositives,
          'No overrated roles detected yet.',
          'neg',
        )}
      </div>
    </div>
  {/if}
</PageShell>
