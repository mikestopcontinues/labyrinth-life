<script lang="ts">
  import type {
    DeckHealthAudit,
    DeckHealthBottomRow,
    DeckHealthBreakdown,
    DeckHealthNonHumanRow,
  } from '~/lib/domain/apiSchemas';
  import {
    DIMENSION_META,
    formatCardCount,
    humanCategory,
    normalizeCredibleBandMap,
    normalizeOntologySlug,
    ROLE_DIMENSIONS,
    type CategoryCredibleBand,
    type LiveDimensionDistributions,
    type RepeatedStemEntry,
    type RoleDimensionKey,
  } from '~/lib/domain/roleHealth';
  import { POWER_HUES } from '~/lib/domain/ruleset';
  import { Badge, DataTable, Plate, PlateHeader, PowerSwatch, TableScroll } from '~/ui/svelte';
  import styles from './DeckHealthView.module.css';

  interface Props {
    readonly audit: DeckHealthAudit | null;
    readonly priors?: Record<string, Record<string, number>>;
    readonly priorBands?: Record<string, Record<string, CategoryCredibleBand>>;
    readonly fallbackBefore?: DeckHealthBreakdown;
    readonly fallbackAfter?: DeckHealthBreakdown;
    readonly liveObjective?: DeckHealthBreakdown;
    readonly liveModifiedCount?: number;
    readonly liveBottom15?: readonly DeckHealthBottomRow[];
    readonly liveNonHumans?: readonly DeckHealthNonHumanRow[];
    readonly liveRepeatedStems?: readonly RepeatedStemEntry[];
    readonly liveDistributions?: LiveDimensionDistributions;
    readonly onInspectCard: (cardId: string) => void;
    readonly onSearchStem: (stem: string) => void;
    readonly onFilterDimension: (dim: RoleDimensionKey, category: string) => void;
  }

  let {
    audit,
    priors,
    priorBands,
    fallbackBefore,
    fallbackAfter,
    liveObjective,
    liveModifiedCount,
    liveBottom15,
    liveNonHumans,
    liveRepeatedStems,
    liveDistributions,
    onInspectCard,
    onSearchStem,
    onFilterDimension,
  }: Props = $props();

  function normalizeDimensionMap(
    dim: RoleDimensionKey,
    source: Readonly<Record<string, number>> | undefined,
  ): Record<string, number> {
    if (!source) return {};
    if (dim !== 'ontology') return { ...source };
    const out: Record<string, number> = {};
    for (const [k, val] of Object.entries(source)) {
      const norm = normalizeOntologySlug(k) ?? k;
      out[norm] = (out[norm] ?? 0) + val;
    }
    return out;
  }

  function balanceStatus(beforeKl: number, afterKl: number): { label: string; good: boolean } {
    if (afterKl <= 0.04) return { label: 'Well balanced', good: true };
    if (beforeKl > 0.001) {
      const pct = Math.round(((beforeKl - afterKl) / beforeKl) * 100);
      if (pct >= 10) return { label: `${pct}% closer to target`, good: true };
      if (pct <= -5) return { label: `${Math.abs(pct)}% more skewed`, good: false };
    }
    return { label: 'Near target', good: true };
  }

  const before = $derived(audit?.canonicalObjectiveBefore ?? fallbackBefore);
  const after = $derived(liveObjective ?? audit?.workingBaselineObjective ?? fallbackAfter);
  const liftPts = $derived.by(() => {
    if (liveObjective && before && after) return after.totalObjective100 - before.totalObjective100;
    if (audit?.objectiveLiftPts !== undefined) return audit.objectiveLiftPts;
    return before && after ? after.totalObjective100 - before.totalObjective100 : 0;
  });
  const modifiedCount = $derived(liveModifiedCount ?? audit?.modifiedCards?.length ?? 0);
  const stemsBefore = $derived(before?.duplicateStems?.length ?? 0);
  const stemsAfter = $derived(liveRepeatedStems ?? after?.duplicateStems ?? []);
  const bottom15 = $derived(liveBottom15 ?? audit?.bottom15Overall ?? []);
  const nonHumans = $derived(
    liveNonHumans ?? audit?.sentientMythicAndNonHumanRolesInBaseline ?? [],
  );

  const klImprovementPct = $derived.by(() => {
    const b = before?.klPenaltyTotal ?? 0;
    const a = after?.klPenaltyTotal ?? 0;
    return b > 0 ? Math.round(((b - a) / b) * 100) : 0;
  });

  const hasPriorBands = $derived(
    priorBands ? Object.values(priorBands).some((m) => Object.keys(m).length > 0) : false,
  );

  const dimensionCards = $derived.by(() => {
    const dists = liveDistributions?.shares ?? after?.empiricalDistributions ?? {};
    return ROLE_DIMENSIONS.filter((k) => {
      const d = dists[k];
      return d !== undefined && Object.keys(d).length > 0;
    })
      .toSorted((a, b) => DIMENSION_META[a].order - DIMENSION_META[b].order)
      .map((dim) => {
        const meta = DIMENSION_META[dim];
        const current = normalizeDimensionMap(
          dim,
          liveDistributions?.shares[dim] ?? after?.empiricalDistributions?.[dim],
        );
        const liveCounts = liveDistributions
          ? normalizeDimensionMap(dim, liveDistributions.counts[dim])
          : undefined;
        const targets = normalizeDimensionMap(dim, priors?.[dim]);
        const bMap = normalizeCredibleBandMap(dim, priorBands?.[dim]);
        const keys = new Set([
          ...Object.keys(current),
          ...Object.keys(targets),
          ...Object.keys(bMap),
        ]);
        const rawRows = [...keys]
          .map((cat) => [cat, current[cat] ?? 0] as const)
          .toSorted(
            (a, b) =>
              (bMap[b[0]]?.target ?? targets[b[0]] ?? 0) -
                (bMap[a[0]]?.target ?? targets[a[0]] ?? 0) ||
              b[1] - a[1] ||
              humanCategory(a[0]).localeCompare(humanCategory(b[0])),
          )
          .slice(0, meta.maxShown);
        let maxShare = 0.25;
        for (const [cat, share] of rawRows) {
          maxShare = Math.max(maxShare, share, targets[cat] ?? 0, bMap[cat]?.high95 ?? 0);
        }
        const scale = Math.min(1, maxShare * 1.12);
        const deckCountSum = Object.values(liveCounts ?? {}).reduce((acc, n) => acc + n, 0);
        const rows = rawRows.map(([c, sh]) => {
          const target = targets[c];
          const band = bMap[c];
          const targetVal = band?.target ?? target;
          const bandLeftPct = band ? Math.max(0, Math.min(100, (band.low95 / scale) * 100)) : null;
          const bandWidthPct =
            band && bandLeftPct !== null
              ? Math.max(0, Math.min(100 - bandLeftPct, ((band.high95 - band.low95) / scale) * 100))
              : null;
          const cardCount =
            liveCounts?.[c] ?? (deckCountSum > 0 ? Math.round(sh * deckCountSum) : 0);
          const cardCountLabel = formatCardCount(cardCount);
          const title =
            cardCount <= 0
              ? `${humanCategory(c)}: 0 cards in current deck`
              : band
                ? `${humanCategory(c)}: ${(sh * 100).toFixed(1)}% (${cardCountLabel} cards) · Target ${(band.target * 100).toFixed(0)}% (95% band ${(band.low95 * 100).toFixed(0)}%–${(band.high95 * 100).toFixed(0)}%) — click to view roles`
                : target !== undefined
                  ? `${humanCategory(c)}: ${(sh * 100).toFixed(1)}% (${cardCountLabel} cards) vs ${(target * 100).toFixed(0)}% target — click to view roles`
                  : `${humanCategory(c)}: ${(sh * 100).toFixed(1)}% (${cardCountLabel} cards) — click to view roles`;
          return {
            c,
            sh,
            fillPct: Math.min(100, (sh / scale) * 100),
            targetPct:
              targetVal !== undefined && targetVal > 0
                ? Math.min(100, (targetVal / scale) * 100)
                : null,
            bandLeftPct,
            bandWidthPct,
            cardCount,
            cardCountLabel,
            title,
          };
        });
        return {
          dim,
          meta,
          isWide: dim === 'humanDomain',
          status: balanceStatus(before?.klByAxis[dim] ?? 0, after?.klByAxis[dim] ?? 0),
          rows,
        };
      });
  });
</script>

<section class={styles.stack}>
  {#if before && after}
    <Plate class={styles.heroPlate} aria-label="Overall deck health summary">
      <div class={styles.kpiGrid}>
        <div class={styles.kpi}>
          <span class={styles.kpiLabel}>Overall Deck Score</span>
          <span class={[styles.kpiVal, 'mono']}>
            {before.totalObjective100.toFixed(1)} → {after.totalObjective100.toFixed(1)}
            <span class={liftPts >= 0 ? 'delta-pos' : 'delta-neg'}>
              ({liftPts >= 0 ? '+' : ''}{liftPts.toFixed(1)})
            </span>
          </span>
          <span class={styles.kpiSub}>
            {modifiedCount > 0
              ? `After your ${modifiedCount} edited cards vs. baseline deck`
              : 'Card quality minus variety & repetition penalties'}
          </span>
        </div>

        <div class={styles.kpi}>
          <span class={styles.kpiLabel}>Average Card Quality</span>
          <span class={[styles.kpiVal, 'mono']}>
            {before.meanContextualUtility100.toFixed(1)} →
            {after.meanContextualUtility100.toFixed(1)}
            <span class="delta-pos">
              (+{(after.meanContextualUtility100 - before.meanContextualUtility100).toFixed(1)})
            </span>
          </span>
          <span class={styles.kpiSub}>Mean playtest + jury score out of 100</span>
        </div>

        <div class={styles.kpi}>
          <span class={styles.kpiLabel}>Variety Imbalance</span>
          <span class={[styles.kpiVal, 'mono']}>
            {before.klPenaltyTotal.toFixed(1)} → {after.klPenaltyTotal.toFixed(1)}
            {#if klImprovementPct > 0}
              <span class="delta-pos">({klImprovementPct}% better)</span>
            {/if}
          </span>
          <span class={styles.kpiSub}>Lower means a better-rounded mix of tones &amp; roles</span>
        </div>

        <div class={styles.kpi}>
          <span class={styles.kpiLabel}>Repeated Words</span>
          <span class={[styles.kpiVal, 'mono']}>
            {stemsBefore} → {stemsAfter.length} words
            {#if stemsBefore > stemsAfter.length}
              <span class="delta-pos">(-{stemsBefore - stemsAfter.length})</span>
            {/if}
          </span>
          <span class={styles.kpiSub}>Distinct nouns/roots echoed across 2+ cards</span>
        </div>
      </div>

      {#if stemsAfter.length > 0}
        <div class={styles.stemStrip}>
          <span class={styles.stemLabel}>Still repeated across cards (click to find):</span>
          {#each stemsAfter as item (item.stem)}
            <button
              type="button"
              class={styles.stemChip}
              onclick={() => onSearchStem(item.stem)}
              title={`Search all cards containing "${item.stem}"`}
            >
              <span>{item.stem}</span>
              <span class={styles.stemCount}>{item.count}×</span>
            </button>
          {/each}
        </div>
      {/if}
    </Plate>
  {/if}

  {#if dimensionCards.length > 0}
    <Plate class={styles.sectionPlate}>
      <PlateHeader number="#01" title="Deck Variety Mix">
        {#snippet controls()}
          <div class={styles.mixLegend}>
            <span class={styles.legendSwatch}>
              <i class={styles.swatchBar} aria-hidden="true"></i> Current
            </span>
            <span class={styles.legendSwatch}>
              <i class={styles.swatchTick} aria-hidden="true"></i> Target
            </span>
            {#if hasPriorBands}
              <span class={styles.legendSwatch}>
                <i class={styles.swatchBand} aria-hidden="true"></i> 95% band
              </span>
            {/if}
          </div>
        {/snippet}
      </PlateHeader>

      <div class={styles.mixGrid}>
        {#each dimensionCards as card (card.dim)}
          <div class={[styles.mixCard, card.isWide && styles.mixCardWide]}>
            <div class={styles.mixHead}>
              <h3 class={styles.mixTitle}>{card.meta.title}</h3>
              <Badge tone={card.status.good ? 'accent' : 'caution'}>{card.status.label}</Badge>
            </div>

            <div class={[styles.barList, card.isWide && styles.barListWide]}>
              {#each card.rows as row (row.c)}
                <button
                  type="button"
                  class={styles.barRow}
                  disabled={row.cardCount <= 0}
                  onclick={() => onFilterDimension(card.dim, row.c)}
                  title={row.title}
                >
                  <span class={styles.barName}>{humanCategory(row.c)}</span>
                  <div class={styles.barTrack}>
                    <span class={styles.barFill} style:width={`${row.fillPct}%`}></span>
                    {#if
                      row.bandLeftPct !== null && row.bandWidthPct !== null && row.bandWidthPct > 0
                    }
                      <span
                        class={styles.barBand}
                        style:left={`${row.bandLeftPct}%`}
                        style:width={`${row.bandWidthPct}%`}
                      ></span>
                    {/if}
                    {#if row.targetPct !== null}
                      <span class={styles.barTarget} style:left={`${row.targetPct}%`}></span>
                    {/if}
                  </div>
                  <span class={['mono', styles.barMeta]}>
                    <strong>{Math.round(row.sh * 100)}%</strong> · {row.cardCountLabel}c
                  </span>
                </button>
              {/each}
            </div>
          </div>
        {/each}
      </div>
    </Plate>
  {/if}

  {#if bottom15.length > 0}
    <Plate class={styles.sectionPlate}>
      <PlateHeader number="#02" title="Weakest 15 Cards" />

      <TableScroll>
        <DataTable interactive>
          <thead>
            <tr>
              <th class="num">#</th>
              <th>Current Role</th>
              <th>Powers</th>
              <th class="num">Score</th>
              <th>Top Replacement Idea</th>
            </tr>
          </thead>
          <tbody>
            {#each bottom15 as row (row.cardId)}
              <tr class={styles.rowLink} onclick={() => onInspectCard(row.cardId)}>
                <td class="num mono">{row.weakestRank}</td>
                <td>
                  <div class={styles.roleCell}>
                    <span class={styles.roleName}>{row.flatName}</span>
                    <span class={['mono', styles.cardId]}>{row.cardId}</span>
                  </div>
                </td>
                <td>
                  <span class={styles.powsInline}>
                    {#each row.powers as p (p)}
                      <span class={styles.powCell}>
                        <PowerSwatch color={POWER_HUES[p] ?? '#ccc'} />
                        <span class="mono">{p}</span>
                      </span>
                    {/each}
                  </span>
                </td>
                <td class="num mono"><strong>{row.setFit100.toFixed(1)}</strong></td>
                <td>
                  {#if row.topIdeas?.[0]}
                    <div class={styles.ideaCell}>
                      <span class={styles.ideaName}>{row.topIdeas[0].flatName}</span>
                      <span class={['mono', styles.ideaScore]}>
                        {row.topIdeas[0].score.toFixed(1)}
                      </span>
                      {#if row.topIdeas.length > 1}
                        <span class={styles.ideaMore}>+{row.topIdeas.length - 1} more</span>
                      {/if}
                    </div>
                  {:else}
                    <span class={styles.ideaMore}>Open card to brainstorm</span>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </DataTable>
      </TableScroll>
    </Plate>
  {/if}

  {#if nonHumans.length > 0}
    <Plate class={styles.sectionPlate}>
      <PlateHeader number="#03" title={`Oddities (${nonHumans.length})`} />

      <TableScroll>
        <DataTable interactive>
          <thead>
            <tr>
              <th>Role</th>
              <th>Powers</th>
              <th class="num" title="How easy it feels to embody and play this role (out of 10)">
                Playability
              </th>
              <th class="num">Score</th>
              <th class="num">Rank</th>
            </tr>
          </thead>
          <tbody>
            {#each nonHumans as nh (nh.cardId)}
              <tr class={styles.rowLink} onclick={() => onInspectCard(nh.cardId)}>
                <td>
                  <div class={styles.roleCell}>
                    <span class={styles.roleName}>{nh.flatName}</span>
                    <span class={['mono', styles.cardId]}>{nh.cardId}</span>
                  </div>
                </td>
                <td>
                  <span class={styles.powsInline}>
                    {#each nh.powers as p (p)}
                      <span class={styles.powCell}>
                        <PowerSwatch color={POWER_HUES[p] ?? '#ccc'} />
                        <span class="mono">{p}</span>
                      </span>
                    {/each}
                  </span>
                </td>
                <td class="num mono">{nh.agency10.toFixed(1)}/10</td>
                <td class="num mono"><strong>{nh.workingSetFit100.toFixed(1)}</strong></td>
                <td class="num mono">#{121 - nh.workingWeakestRank}</td>
              </tr>
            {/each}
          </tbody>
        </DataTable>
      </TableScroll>
    </Plate>
  {/if}
</section>
