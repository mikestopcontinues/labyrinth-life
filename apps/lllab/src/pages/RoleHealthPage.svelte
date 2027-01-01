<script lang="ts">
  import { goto } from '$app/navigation';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import { roleStudioQuerySpec, useQuery } from '~/lib/client/queries.svelte';
  import { normalizeFlatName } from '~/lib/client/roleStudioState';
  import DeckHealthView from '~/lib/components/DeckHealthView.svelte';
  import RoleCalibrationStudies from '~/lib/components/RoleCalibrationStudies.svelte';
  import type {
    DeckHealthBottomRow,
    DeckHealthBreakdown,
    DeckHealthNonHumanRow,
  } from '~/lib/domain/apiSchemas';
  import {
    isNonHumanOntologySlug,
    normalizeOntologySlug,
    type RoleDimensionKey,
  } from '~/lib/domain/roleHealth';
  import { Disclosure, EmptyState, LinkButton, PageHeader, PageShell } from '~/ui/svelte';
  import { useRoleStudioWorkingSet } from './roles/useRoleStudioWorkingSet.svelte';

  const roleQuery = useQuery(() => roleStudioQuerySpec());
  const ws = useRoleStudioWorkingSet(() => roleQuery.data, { hydrateOnMount: true });

  const liveDeckHealth = $derived.by(() => {
    const list = ws.roles;
    const health = ws.liveDeckHealth;
    if (list.length === 0 || !health) return null;

    const scored = list.map((r) => {
      const opt = ws.activeOption(r);
      const score = opt?.composite100 ?? r.deckComposite100;
      const flat = ws.activeText(r).replaceAll('\n', ' ').trim();
      const ontology = ws.activeDimensionValue(r, 'ontology') ?? 'human_vocational_aspirational';
      const agency10 = opt?.inhabitableAgency10 ?? r.inhabitableAgency10 ?? 7.5;
      return { r, score, flat, ontology, agency10 };
    });

    const asc = scored.toSorted((a, b) => a.score - b.score || b.r.deckRank - a.r.deckRank);
    const weakestRankById = new Map<string, number>();
    asc.forEach((item, idx) => weakestRankById.set(item.r.id, idx + 1));

    const bottom15: DeckHealthBottomRow[] = asc.slice(0, 15).map((item, idx) => {
      const entry = ws.cardOptionsEntry(item.r.id);
      const allOpts = entry ? [...entry.options, ...(entry.priorOptions ?? [])] : [];
      const topIdeas = allOpts
        .filter(
          (o) =>
            !o.isOriginal &&
            o.composite100 !== undefined &&
            normalizeFlatName(o.flatName) !== normalizeFlatName(item.flat),
        )
        .toSorted((a, b) => (b.composite100 ?? 0) - (a.composite100 ?? 0))
        .slice(0, 3)
        .map((o) => ({ flatName: o.flatName, score: o.composite100 ?? 0 }));
      return {
        weakestRank: idx + 1,
        cardId: item.r.id,
        powers: item.r.powers,
        flatName: item.flat,
        ontology: item.ontology,
        setFit100: item.score,
        topIdeas,
      };
    });

    const nonHumans: DeckHealthNonHumanRow[] = scored
      .filter((item) => isNonHumanOntologySlug(item.ontology))
      .toSorted((a, b) => b.score - a.score || a.r.id.localeCompare(b.r.id))
      .map((item) => ({
        cardId: item.r.id,
        powers: item.r.powers,
        flatName: item.flat,
        ontology: item.ontology,
        agency10: item.agency10,
        workingSetFit100: item.score,
        workingWeakestRank: weakestRankById.get(item.r.id) ?? 60,
      }));

    const breakdown: DeckHealthBreakdown = {
      ...health.objective,
      duplicateStems: health.repeatedStems.map((s) => ({ stem: s.stem, count: s.count })),
      empiricalDistributions: health.distributions.shares,
    };

    return {
      objective: breakdown,
      modifiedCount: health.modifiedCount,
      bottom15,
      nonHumans,
      repeatedStems: health.repeatedStems,
    };
  });

  function inspectCard(cardId: string): void {
    const qs = new URLSearchParams({ focus: cardId });
    void goto(`/roles/cards?${qs.toString()}`);
  }

  function filterStem(stem: string): void {
    const qs = new URLSearchParams({ stem });
    void goto(`/roles/cards?${qs.toString()}`);
  }

  function filterDimension(dim: RoleDimensionKey, bucket: string): void {
    const normalized = dim === 'ontology' ? (normalizeOntologySlug(bucket) ?? bucket) : bucket;
    const qs = new URLSearchParams({ [dim]: normalized });
    void goto(`/roles/cards?${qs.toString()}`);
  }
</script>

<PageShell>
  <PageHeader title="Deck Health">
    {#snippet actions()}
      <LinkButton href="/roles/cards" variant="primary">
        <span>Open Cards</span>
        <ArrowRight size={13} strokeWidth={1.8} aria-hidden="true" />
      </LinkButton>
    {/snippet}
  </PageHeader>

  {#if roleQuery.error && !roleQuery.data}
    <EmptyState
      variant="danger"
      role="alert"
      title="Could not load deck health"
      description={
        roleQuery.error instanceof Error ? roleQuery.error.message : String(roleQuery.error)
      }
    />
  {:else if roleQuery.loading && !roleQuery.data}
    <EmptyState title="Loading deck health…" description="Fetching role audit and priors." />
  {:else if ws.workingBaselineAudit || ws.setGradient}
    <DeckHealthView
      audit={ws.workingBaselineAudit}
      priors={ws.workingBaselineAudit?.priors ?? ws.setGradient?.priors}
      priorBands={ws.workingBaselineAudit?.priorBands ?? ws.setGradient?.priorBands}
      fallbackBefore={ws.setGradient?.initialBreakdown}
      fallbackAfter={ws.setGradient?.optimizedBreakdown}
      liveObjective={liveDeckHealth?.objective}
      liveModifiedCount={liveDeckHealth?.modifiedCount}
      liveBottom15={liveDeckHealth?.bottom15}
      liveNonHumans={liveDeckHealth?.nonHumans}
      liveRepeatedStems={liveDeckHealth?.repeatedStems}
      liveDistributions={ws.liveDistributions}
      onInspectCard={inspectCard}
      onSearchStem={filterStem}
      onFilterDimension={filterDimension}
    />
  {:else}
    <EmptyState title="Deck health audit unavailable">
      {#snippet description()}
        Waiting for <code>working-baseline-v1-audit.json</code> or{' '}
        <code>deck-set-gradient-study.json</code>.
      {/snippet}
    </EmptyState>
  {/if}

  {#if roleQuery.data?.roleStudies}
    <Disclosure
      title="Calibration studies & backtests"
      summary="20-game BGG · fatigue · Plackett-Luce · 7-tone CRN"
    >
      <RoleCalibrationStudies roleStudies={roleQuery.data.roleStudies} />
    </Disclosure>
  {/if}
</PageShell>
