<script lang="ts">
  import ConfigDossier from '$lib/components/ConfigDossier.svelte';
  import DialLadder from '$lib/components/DialLadder.svelte';
  import LedgerTable from '$lib/components/LedgerTable.svelte';
  import NeighborhoodTable from '$lib/components/NeighborhoodTable.svelte';
  import ParetoScatter from '$lib/components/ParetoScatter.svelte';
  import PlateHeader from '$lib/components/PlateHeader.svelte';
  import RulesetSentence from '$lib/components/RulesetSentence.svelte';
  import { readStorage, writeStorage } from '$lib/client/persisted.svelte';
  import {
    AUDIENCE_LENSES,
    buildDialLadder,
    buildLandscapeIndex,
    classifyEligibility,
    computeParetoFrontier,
    DEFAULT_ELIGIBILITY,
    findEbPeaks,
    getOneEditNeighbors,
    type AudienceLensKey,
    type DeltaMetricKey,
    type EligibilityFilter,
  } from '$lib/domain/landscape';
  import type { PageData } from './$types';

  let { data }: { data: PageData } = $props();

  const index = $derived(buildLandscapeIndex(data.records));
  const peaks = $derived(findEbPeaks(data.records, index, 14));

  const defaultKey = $derived.by(() => {
    if (data.initialKey && index.byKey.has(data.initialKey)) return data.initialKey;
    const w3 = data.records.find(
      (r) =>
        r.coherent &&
        r.okAll &&
        r.tags.includes('W3') &&
        r.axes.board === 'open' &&
        r.axes.hazards === 'physical-only',
    );
    return w3?.key ?? peaks[0]?.record.key ?? data.records[0]?.key ?? '';
  });

  const STORAGE_KEY = 'lllab-tuner-state-v1';

  let selectedKey = $state<string>('');
  let baselineKey = $state<string | null>(null);
  let history = $state<string[]>([]);
  let deltaMetric = $state<DeltaMetricKey>('eb246');
  let audienceLens = $state<AudienceLensKey>('coalition');
  let useRawAi = $state(false);
  let filter = $state<EligibilityFilter>({ ...DEFAULT_ELIGIBILITY });
  let hydrated = $state(false);

  $effect(() => {
    if (hydrated || typeof window === 'undefined') return;
    hydrated = true;
    const saved = readStorage<{
      selectedKey?: string;
      baselineKey?: string | null;
      history?: string[];
      deltaMetric?: DeltaMetricKey;
      audienceLens?: AudienceLensKey;
      useRawAi?: boolean;
      filter?: Partial<EligibilityFilter>;
    } | null>(STORAGE_KEY, null);
    if (saved) {
      if (!data.initialKey && saved.selectedKey && index.byKey.has(saved.selectedKey)) {
        selectedKey = saved.selectedKey;
      }
      if (saved.baselineKey && index.byKey.has(saved.baselineKey)) {
        baselineKey = saved.baselineKey;
      }
      if (Array.isArray(saved.history)) {
        history = saved.history.filter((k) => index.byKey.has(k));
      }
      if (saved.deltaMetric) deltaMetric = saved.deltaMetric;
      if (saved.audienceLens) audienceLens = saved.audienceLens;
      if (typeof saved.useRawAi === 'boolean') useRawAi = saved.useRawAi;
      if (saved.filter) filter = { ...DEFAULT_ELIGIBILITY, ...saved.filter };
    }
  });

  $effect(() => {
    if (!hydrated || typeof window === 'undefined') return;
    writeStorage(STORAGE_KEY, {
      selectedKey: activeKey,
      baselineKey,
      history,
      deltaMetric,
      audienceLens,
      useRawAi,
      filter,
    });
  });

  const activeKey = $derived(selectedKey || defaultKey);
  const selectedRecord = $derived(index.byKey.get(activeKey) ?? data.records[0] ?? null);
  const baselineRecord = $derived(baselineKey ? (index.byKey.get(baselineKey) ?? null) : null);

  const eligibleRecords = $derived(
    data.records.filter((r) => !classifyEligibility(r, filter).excluded),
  );
  const frontier = $derived(computeParetoFrontier(eligibleRecords, audienceLens));
  const neighbors = $derived(selectedRecord ? getOneEditNeighbors(index, selectedRecord) : []);
  const ladder = $derived(
    selectedRecord ? buildDialLadder(index, selectedRecord, deltaMetric) : [],
  );

  function selectKey(next: string) {
    if (!next || next === activeKey || !index.byKey.has(next)) return;
    history = [...history.slice(-30), activeKey];
    selectedKey = next;
  }

  function stepBack() {
    if (history.length === 0) return;
    const prev = history.at(-1)!;
    history = history.slice(0, -1);
    selectedKey = prev;
  }

  function togglePin() {
    if (!selectedRecord) return;
    baselineKey = baselineKey === selectedRecord.key ? null : selectedRecord.key;
  }

  function jumpGlobalBest() {
    const best = [...eligibleRecords].sort((a, b) => b.ai.eb246 - a.ai.eb246)[0];
    if (best) selectKey(best.key);
  }

  function jumpTopPeak() {
    const top = peaks[0]?.record;
    if (top) selectKey(top.key);
  }

  function jumpBestPareto() {
    const best = [...frontier].sort((a, b) => b.jointScore - a.jointScore)[0];
    if (best) selectKey(best.key);
  }

  function handleKeydown(ev: KeyboardEvent) {
    if (
      ev.key === 'Backspace' &&
      !(ev.target instanceof HTMLInputElement) &&
      !(ev.target instanceof HTMLTextAreaElement)
    ) {
      ev.preventDefault();
      stepBack();
    }
  }

  const deltaOptions: { key: DeltaMetricKey; label: string }[] = [
    { key: 'eb246', label: 'ΔEB246' },
    { key: 'coalition', label: 'ΔBGG' },
    { key: 'lossPct', label: 'ΔLoss%' },
    { key: 'teachMin', label: 'ΔTeach' },
    { key: 'raw', label: 'ΔRaw' },
  ];
</script>

<svelte:window onkeydown={handleKeydown} />

{#if !data.ready || !selectedRecord}
  <section class="plate empty">
    <span class="eyebrow">Tuner unavailable</span>
    <h1>Dataset missing from <code>lllab-data/</code></h1>
  </section>
{:else}
  <div class="tuner">
    <header class="tuner-head">
      <h1 class="tuner-title">Start from a working ruleset, then inspect its observed 1-edit neighborhood</h1>

      <div class="filter-strip" aria-label="Eligibility filters">
        <button
          type="button"
          class="btn"
          class:btn-active={filter.requireCoherent}
          onclick={() => (filter = { ...filter, requireCoherent: !filter.requireCoherent })}
        >
          Coherent
        </button>
        <button
          type="button"
          class="btn"
          class:btn-active={filter.requireGatePass}
          onclick={() => (filter = { ...filter, requireGatePass: !filter.requireGatePass })}
        >
          Gate pass
        </button>
        <button
          type="button"
          class="btn"
          class:btn-active={filter.excludeZeroTension}
          onclick={() => (filter = { ...filter, excludeZeroTension: !filter.excludeZeroTension })}
        >
          Tension floor
        </button>
        <select
          id="tuner-board-filter"
          name="boardFilter"
          class="sel"
          aria-label="Filter by board"
          value={filter.boardFilter}
          onchange={(e) =>
            (filter = { ...filter, boardFilter: (e.currentTarget as HTMLSelectElement).value })}
        >
          <option value="all">All boards</option>
          <option value="open">Open table</option>
          <option value="pm18">PM18</option>
          <option value="pm9">PM9</option>
          <option value="pm0">PM0</option>
        </select>
        <select
          id="tuner-turn-order-filter"
          name="turnOrderFilter"
          class="sel"
          aria-label="Filter by turn order"
          value={filter.turnOrderFilter}
          onchange={(e) =>
            (filter = { ...filter, turnOrderFilter: (e.currentTarget as HTMLSelectElement).value })}
        >
          <option value="all">All turn orders</option>
          <option value="choice">Choice</option>
          <option value="play-move-power">Play·Move·Power</option>
          <option value="move-first">Move-first</option>
        </select>
        <select
          id="tuner-min-n-filter"
          name="minAvgN"
          class="sel"
          aria-label="Minimum sample precision N"
          value={String(filter.minAvgN)}
          onchange={(e) =>
            (filter = { ...filter, minAvgN: Number((e.currentTarget as HTMLSelectElement).value) })}
        >
          <option value="0">Any N</option>
          <option value="24">N ≥ 24</option>
          <option value="36">N ≥ 36</option>
          <option value="84">N ≥ 84</option>
        </select>
        <span class="mono elig-count">
          {eligibleRecords.length.toLocaleString()} shown · {(data.records.length - eligibleRecords.length).toLocaleString()} ghosted
        </span>
      </div>
    </header>

    <RulesetSentence
      record={selectedRecord}
      baseline={baselineRecord}
      {ladder}
      {index}
      metric={deltaMetric}
      canGoBack={history.length > 0}
      onSelect={selectKey}
      onBack={stepBack}
      onTogglePin={togglePin}
      onJumpGlobalBest={jumpGlobalBest}
      onJumpPareto={jumpBestPareto}
      onJumpTopPeak={jumpTopPeak}
    />

    <div class="upper-split">
      <section class="plate">
        <PlateHeader
          number="#01"
          title="Every dot is a real observed single-axis edit — click to step"
          caption="Zero line = current config · dot opacity tracks N · ringed dot = best passing edit"
        >
          {#snippet controls()}
            {#each deltaOptions as opt (opt.key)}
              <button
                type="button"
                class="btn"
                class:btn-active={deltaMetric === opt.key}
                onclick={() => (deltaMetric = opt.key)}
              >
                {opt.label}
              </button>
            {/each}
          {/snippet}
        </PlateHeader>
        <DialLadder rows={ladder} metric={deltaMetric} onSelect={selectKey} />
      </section>

      <ConfigDossier
        record={selectedRecord}
        baseline={baselineRecord}
        onPin={togglePin}
      />
    </div>

    <div class="mid-split">
      <section class="plate">
        <PlateHeader
          number="#02"
          title="AI × BGG Audience space with live eligibility ghosts"
          caption="{eligibleRecords.length.toLocaleString()} eligible · {frontier.length} non-dominated under active filters"
        >
          {#snippet controls()}
            <select
              id="tuner-audience-lens"
              name="audienceLens"
              class="sel"
              aria-label="Audience Y-axis lens"
              bind:value={audienceLens}
            >
              {#each AUDIENCE_LENSES as lens (lens.key)}
                <option value={lens.key}>{lens.shortLabel}</option>
              {/each}
            </select>
            <button
              type="button"
              class="btn"
              class:btn-active={useRawAi}
              onclick={() => (useRawAi = !useRawAi)}
            >
              {useRawAi ? 'Raw AI' : 'EB246'}
            </button>
          {/snippet}
        </PlateHeader>
        <ParetoScatter
          records={data.records}
          {frontier}
          selectedKey={selectedRecord.key}
          baselineKey={baselineRecord?.key ?? null}
          {filter}
          {useRawAi}
          {audienceLens}
          height="360px"
          onSelect={selectKey}
        />
      </section>

      <section class="plate">
        <PlateHeader
          number="#03"
          title="{neighbors.length} observed single-axis alternatives"
          caption="Click any row to step · press Backspace to return"
        />
        <NeighborhoodTable edges={neighbors} onSelect={selectKey} />
      </section>
    </div>

    <section class="plate">
      <PlateHeader
        number="#04"
        title="Search and sort all {eligibleRecords.length.toLocaleString()} eligible rulesets"
        caption="Default order: EB246 descending · raw scores shown beside N"
      />
      <LedgerTable
        records={eligibleRecords}
        selectedKey={selectedRecord.key}
        baselineKey={baselineRecord?.key ?? null}
        onSelect={selectKey}
      />
    </section>
  </div>
{/if}

<style>
  .tuner {
    display: grid;
    gap: 14px;
  }

  .tuner-head {
    display: grid;
    gap: 8px;
  }

  .tuner-title {
    font-size: clamp(18px, 2vw, 21px);
    font-weight: 600;
    letter-spacing: -0.02em;
  }

  .filter-strip {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .sel {
    padding: 4px 8px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    font-size: 12px;
    max-width: 100%;
  }

  .elig-count {
    margin-left: auto;
    font-size: 11px;
    color: var(--ink-muted);
  }

  .upper-split {
    display: grid;
    grid-template-columns: minmax(0, 1.45fr) minmax(300px, 1fr);
    gap: 14px;
    align-items: start;
  }

  .mid-split {
    display: grid;
    grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
    gap: 14px;
    align-items: start;
  }

  .empty {
    padding: 28px;
  }

  @media (max-width: 1100px) {
    .upper-split,
    .mid-split {
      grid-template-columns: 1fr;
    }
  }

  @media (max-width: 640px) {
    .elig-count {
      margin-left: 0;
      width: 100%;
    }
  }
</style>
