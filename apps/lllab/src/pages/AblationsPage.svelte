<script lang="ts">
  import { page } from '$app/state';
  import { ablationsQuerySpec, useQuery } from '~/lib/client/queries.svelte';
  import { parseAblationsSearch, updateSearchParams } from '~/lib/client/searchParams';
  import type {
    AblationSortKey,
    CqrCounterfactual,
    PairedCrnAblation,
  } from '~/lib/domain/ablations';
  import {
    EmptyState,
    FilterBar,
    PageHeader,
    PageShell,
    Plate,
    PlateBody,
    Select,
  } from '~/ui/svelte';
  import CqrCounterfactualView from './ablations/CqrCounterfactualView.svelte';
  import PairedAblationView from './ablations/PairedAblationView.svelte';

  interface Props {
    readonly embedded?: boolean;
  }

  let { embedded = false }: Props = $props();

  const query = useQuery(() => ablationsQuerySpec());
  const searchParams = $derived(parseAblationsSearch(page.url.searchParams));
  const data = $derived(query.data ?? null);

  const activeExperiment = $derived.by(() => {
    const exps = data?.experiments ?? [];
    if (exps.length === 0) return null;
    if (searchParams.exp) {
      const hit = exps.find((e) => e.id === searchParams.exp);
      if (hit) return hit;
    }
    return exps[0] ?? null;
  });

  const pairedExperiment = $derived<PairedCrnAblation | null>(
    activeExperiment?.kind === 'paired-crn-ablation' ? activeExperiment : null,
  );
  const cqrExperiment = $derived<CqrCounterfactual | null>(
    activeExperiment?.kind === 'cqr-counterfactual' ? activeExperiment : null,
  );
  const activeSort = $derived<AblationSortKey>(searchParams.sort ?? 'pareto2to6');
  const activeBoard = $derived(searchParams.board || 'all');
  const selectedVariantId = $derived(searchParams.variant || null);

  const filterMetaText = $derived.by(() => {
    if (!activeExperiment) return '';
    if (activeExperiment.kind === 'paired-crn-ablation') {
      const pRange =
        activeExperiment.playerCounts.length > 0
          ? `${activeExperiment.playerCounts[0]}–${activeExperiment.playerCounts[activeExperiment.playerCounts.length - 1]}P`
          : '';
      return `${activeExperiment.totalGames.toLocaleString('en-US')} games · N=${activeExperiment.gamesPerMatch} · ${pRange}`;
    }
    return `${activeExperiment.scenarios.length} counterfactual scenarios · EB5 ${activeExperiment.championEb5.toFixed(2)}`;
  });

  function selectExperiment(id: string): void {
    void updateSearchParams(
      page.url,
      { exp: id, variant: undefined, board: undefined },
      { replace: true, reset: false },
    );
  }
</script>

{#snippet body()}
  {#if query.error && !data}
    <EmptyState
      variant="danger"
      role="alert"
      title="Could not load ablation studies"
      description={query.error instanceof Error ? query.error.message : String(query.error)}
    />
  {:else if !data}
    <Plate><PlateBody>Loading ablations…</PlateBody></Plate>
  {:else if !data.ready || !activeExperiment}
    <EmptyState
      title="No ablation studies yet"
      description="Drop an ablations/index.json manifest and experiment JSONs into lllab-data/ablations/ to inspect paired-CRN mechanic ablations and CQR counterfactuals here."
    />
  {:else}
    <FilterBar aria-label="Ablation experiment selector">
      {#snippet meta()}
        {filterMetaText}
      {/snippet}
      <Select
        id="ablation-experiment-select"
        aria-label="Select ablation study"
        value={activeExperiment.id}
        onchange={(e) => selectExperiment(e.currentTarget.value)}
      >
        {#each data.experiments as item (item.id)}
          <option value={item.id}>{item.title}</option>
        {/each}
      </Select>
    </FilterBar>

    {#if pairedExperiment}
      <PairedAblationView
        experiment={pairedExperiment}
        {selectedVariantId}
        boardFilter={activeBoard}
        sortBy={activeSort}
        onSelectVariant={(variantId) =>
          void updateSearchParams(page.url, { variant: variantId }, { replace: true, reset: false })
        }
        onChangeBoard={(board) =>
          void updateSearchParams(
            page.url,
            { board: board === 'all' ? undefined : board, variant: undefined },
            { replace: true, reset: false },
          )
        }
        onChangeSort={(sort) =>
          void updateSearchParams(page.url, { sort }, { replace: true, reset: false })
        }
      />
    {/if}

    {#if cqrExperiment}
      <CqrCounterfactualView experiment={cqrExperiment} />
    {/if}
  {/if}
{/snippet}

{#if embedded}
  {@render body()}
{:else}
  <PageShell>
    <PageHeader title="Ablations" />
    {@render body()}
  </PageShell>
{/if}
