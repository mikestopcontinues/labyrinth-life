<script lang="ts">
  import { ArrowRight } from '@lucide/svelte';
  import ConfigDossier from '$lib/components/ConfigDossier.svelte';
  import ParetoScatter from '$lib/components/ParetoScatter.svelte';
  import PlateHeader from '$lib/components/PlateHeader.svelte';
  import ShrinkageDumbbell from '$lib/components/ShrinkageDumbbell.svelte';
  import { readStorage, writeStorage } from '$lib/client/persisted.svelte';
  import {
    AUDIENCE_LENSES,
    computeParetoFrontier,
    DEFAULT_ELIGIBILITY,
    type AudienceLensKey,
  } from '$lib/domain/landscape';
  import { formatAxisValue, isZeroTensionHazard } from '$lib/domain/ruleset';
  import type { PageData } from './$types';

  let { data }: { data: PageData } = $props();

  const STORAGE_KEY = 'lllab-frontier-state-v1';

  let excludeZeroTension = $state(false);
  let useRawAi = $state(false);
  let audienceLens = $state<AudienceLensKey>('coalition');
  let selectedKey = $state<string>('');
  let hydrated = $state(false);

  $effect(() => {
    if (hydrated || typeof window === 'undefined') return;
    hydrated = true;
    const saved = readStorage<{
      excludeZeroTension?: boolean;
      useRawAi?: boolean;
      audienceLens?: AudienceLensKey;
      selectedKey?: string;
    } | null>(STORAGE_KEY, null);
    if (saved) {
      if (typeof saved.excludeZeroTension === 'boolean') excludeZeroTension = saved.excludeZeroTension;
      if (typeof saved.useRawAi === 'boolean') useRawAi = saved.useRawAi;
      if (saved.audienceLens) audienceLens = saved.audienceLens;
      if (saved.selectedKey && data.ready && data.records.some((r) => r.key === saved.selectedKey)) {
        selectedKey = saved.selectedKey;
      }
    }
  });

  $effect(() => {
    if (!hydrated || typeof window === 'undefined') return;
    writeStorage(STORAGE_KEY, { excludeZeroTension, useRawAi, audienceLens, selectedKey });
  });

  const initialKey = $derived(
    data.ready
      ? (data.frontier.at(-2)?.key ?? data.frontier[0]?.key ?? data.records[0]?.key ?? '')
      : '',
  );

  const activeKey = $derived(selectedKey || initialKey);

  const filter = $derived({
    ...DEFAULT_ELIGIBILITY,
    excludeZeroTension,
  });

  const activeFrontier = $derived.by(() => {
    if (!data.ready) return [];
    const pool = data.records.filter(
      (r) =>
        r.axes.board === 'open' &&
        r.coherent &&
        r.okAll &&
        (!excludeZeroTension || !isZeroTensionHazard(r.axes.hazards)),
    );
    return computeParetoFrontier(pool, audienceLens);
  });

  const selectedRecord = $derived.by(() => {
    if (!data.ready) return null;
    return data.records.find((r) => r.key === activeKey) ?? data.frontier[0] ?? data.records[0] ?? null;
  });

  const baselineRecord = $derived.by(() => {
    if (!data.ready) return null;
    return (
      data.records.find((r) => r.tags.includes('W3') && r.axes.board === 'open') ??
      data.frontier[0] ??
      null
    );
  });
</script>

{#if !data.ready}
  <section class="plate empty-plate">
    <span class="eyebrow">Awaiting live data drop</span>
    <h1>No joint Rules × Audience dataset found in <code>lllab-data/</code></h1>
    <p class="prose-muted">
      Expecting <code>v7-joint-rules-audience.json</code> from Labyrinth Life Rules. Check
      <a href="/explore" class="inline-link">Explore</a> for the manifest contract.
    </p>
  </section>
{:else}
  <div class="deck">
    <header class="editorial-lead">
      <div class="lead-main">
        <h1 class="lead-title">
          {formatAxisValue('hazards', data.meta.leadingHazard)} sweeps {data.meta.leadingHazardTop15Count}/15 top BGG configs and anchors the joint frontier.
        </h1>
      </div>

      <div class="lead-links">
        <a href="/tuner" class="btn btn-active">
          <span>Open Counterfactual Tuner</span>
          <ArrowRight size={13} strokeWidth={1.9} />
        </a>
      </div>
    </header>

    <div class="hero-grid">
      <section class="plate">
        <PlateHeader
          number="#01"
          title="Standard-play frontier spans {activeFrontier.length} non-dominated Open-Table configs"
          caption="{data.meta.passingCount.toLocaleString()} coherent & passing of {data.meta.totalConfigs.toLocaleString()} configs · N={data.meta.minAvgN}–{data.meta.maxAvgN} games/match"
        >
          {#snippet controls()}
            <select
              id="frontier-audience-lens"
              name="audienceLens"
              class="sel"
              aria-label="Audience Y-axis lens"
              bind:value={audienceLens}
            >
              {#each AUDIENCE_LENSES as lens (lens.key)}
                <option value={lens.key}>{lens.label}</option>
              {/each}
            </select>
            <button
              type="button"
              class="btn"
              class:btn-active={excludeZeroTension}
              onclick={() => (excludeZeroTension = !excludeZeroTension)}
            >
              {excludeZeroTension ? 'Tension floor: ON' : 'Tension floor: OFF'}
            </button>
            <div class="seg-toggle" role="group" aria-label="AI metric mode">
              <button
                type="button"
                class="seg-opt"
                class:is-on={!useRawAi}
                onclick={() => (useRawAi = false)}
              >
                EB246
              </button>
              <button
                type="button"
                class="seg-opt"
                class:is-on={useRawAi}
                onclick={() => (useRawAi = true)}
              >
                Raw
              </button>
            </div>
          {/snippet}
        </PlateHeader>

        <ParetoScatter
          records={data.records}
          frontier={activeFrontier}
          selectedKey={selectedRecord?.key ?? ''}
          baselineKey={baselineRecord?.key ?? null}
          {filter}
          {useRawAi}
          {audienceLens}
          height="460px"
          onSelect={(key) => (selectedKey = key)}
        />

        <div class="margin-notes">
          <div class="note-item">
            <span class="eyebrow">Tension Floor Calibration</span>
            <p>Spatial-stakes floor penalizes <span class="mono">0/0/0</span> and <span class="mono">0/0/−1</span> flatness (<span class="mono">[ToothlessWalls]</span>); toggle to inspect filtered rankings.</p>
          </div>
          <div class="note-item">
            <span class="eyebrow">Exploit Penalties Active</span>
            <p>Audience model now flags dead-end wall ramming (<span class="mono">[WallRamExploit]</span>) and live-goal void cycling (<span class="mono">[VoidCycleExploit]</span>).</p>
          </div>
          <div class="note-item">
            <span class="eyebrow">Sample Precision · N</span>
            <p>Gap 1 peaks (<span class="mono">raw 85.4–85.9</span>) sit at <span class="mono">N=24–36</span>; Wave 3 finalists sit at <span class="mono">N=180</span>. Compare <span class="mono">EB246</span> before adopting.</p>
          </div>
        </div>
      </section>

      {#if selectedRecord}
        <ConfigDossier
          record={selectedRecord}
          baseline={baselineRecord}
          exploreHref="/tuner?key={encodeURIComponent(selectedRecord.key)}"
        />
      {/if}
    </div>

    <section class="plate">
      <PlateHeader
        number="#02"
        title="The {activeFrontier.length} non-dominated Open-Table configurations"
        caption="Maximizing AI EB246 and active audience lens simultaneously · click any row to inspect dossier"
      />
      <div class="tbl-scroll">
        <table class="ledger">
          <thead>
            <tr>
              <th>#</th>
              <th>Ruleset</th>
              <th class="num">EB246</th>
              <th class="num">Raw</th>
              <th class="num">N</th>
              <th class="num">BGG</th>
              <th class="num">Loss%</th>
              <th class="num">DEd</th>
              <th class="num">Teach</th>
              <th>Tension</th>
            </tr>
          </thead>
          <tbody>
            {#each activeFrontier as r, i (r.key)}
              <tr
                class:is-selected={r.key === selectedRecord?.key}
                onclick={() => (selectedKey = r.key)}
              >
                <td class="mono">{i + 1}</td>
                <td>{r.label}</td>
                <td class="num"><strong>{r.ai.eb246.toFixed(2)}</strong></td>
                <td class="num">{r.ai.raw.toFixed(1)}</td>
                <td class="num" class:low-n={r.ai.avgN <= 36}>{r.ai.avgN}</td>
                <td class="num">{r.audience.coalition.toFixed(3)}</td>
                <td class="num">{r.ai.lossPct.toFixed(1)}%</td>
                <td class="num">{r.ai.ded.toFixed(2)}</td>
                <td class="num">{r.audience.teachMin.toFixed(1)}m</td>
                <td>
                  {#if isZeroTensionHazard(r.axes.hazards)}
                    <span class="mark-tag mark-tag-caution">no floor</span>
                  {:else}
                    <span class="mono ok-txt">hazard active</span>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>

    <div class="lower-grid">
      <section class="plate">
        <PlateHeader
          number="#03"
          title="Empirical-Bayes shrinkage separates sturdy N=180 winners from noisy peaks"
          caption="Top local peaks (beating every observed coherent 1-edit neighbor on EB246)"
        />
        <ShrinkageDumbbell
          peaks={data.peaks}
          selectedKey={selectedRecord?.key ?? ''}
          onSelect={(key) => (selectedKey = key)}
        />
      </section>

      <section class="plate discoveries-plate">
        <PlateHeader
          number="Loop {data.meta.latestLoopNumber}"
          title="Headline discoveries feeding Loop {data.meta.latestLoopNumber + 1}"
          caption={data.meta.latestLoopName ?? undefined}
        />
        <ul class="disc-list">
          {#each data.keyDiscoveries as item (item)}
            <li>{item}</li>
          {/each}
        </ul>
        <div class="disc-foot">
          <a href="/loops" class="btn">Read full loop chronicle</a>
        </div>
      </section>
    </div>
  </div>
{/if}

<style>
  .deck {
    display: grid;
    gap: 18px;
  }

  .editorial-lead {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 24px;
    padding: 4px 0 8px;
    border-bottom: 1px solid var(--border-strong);
  }

  .lead-main {
    display: grid;
    gap: 6px;
    max-width: 78ch;
  }

  .lead-title {
    font-size: clamp(18px, 2.2vw, 24px);
    font-weight: 600;
    line-height: 1.2;
    letter-spacing: -0.02em;
  }

  .lead-copy {
    font-size: 13px;
  }

  .lead-links {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    flex: none;
  }

  .hero-grid {
    display: grid;
    grid-template-columns: minmax(0, 1.75fr) minmax(300px, 1fr);
    gap: 16px;
    align-items: start;
    min-width: 0;
  }

  .margin-notes {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    border-top: 1px solid var(--border-subtle);
    background: var(--surface-soft);
  }

  .note-item {
    padding: 10px 14px;
    border-right: 1px solid var(--border-subtle);
    display: grid;
    gap: 3px;
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--ink-muted);
  }

  .note-item:last-child {
    border-right: 0;
  }

  .lower-grid {
    display: grid;
    grid-template-columns: minmax(0, 1.55fr) minmax(280px, 1fr);
    gap: 16px;
    align-items: start;
  }

  .tbl-scroll {
    overflow-x: auto;
  }

  .low-n {
    color: var(--accent-caution);
    font-weight: 600;
  }

  .ok-txt {
    font-size: 10.5px;
    color: var(--ink-muted);
  }

  .disc-list {
    margin: 0;
    padding: 14px 18px 10px 32px;
    display: grid;
    gap: 10px;
    font-size: 12.5px;
    line-height: 1.48;
  }

  .disc-foot {
    padding: 10px 16px 14px;
    border-top: 1px solid var(--border-subtle);
  }

  .empty-plate {
    padding: 28px;
    display: grid;
    gap: 10px;
  }

  .inline-link {
    text-decoration: underline;
    color: var(--accent-select);
  }

  .sel {
    padding: 4px 8px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    font-size: 12px;
  }

  .seg-toggle {
    display: inline-flex;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    overflow: hidden;
  }

  .seg-opt {
    padding: 4px 9px;
    border: 0;
    background: var(--surface);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .seg-opt + .seg-opt {
    border-left: 1px solid var(--border-strong);
  }

  .seg-opt.is-on {
    background: var(--accent-select);
    color: var(--surface);
  }

  @media (max-width: 1080px) {
    .hero-grid,
    .lower-grid {
      grid-template-columns: 1fr;
    }
    .editorial-lead {
      flex-direction: column;
      align-items: flex-start;
    }
  }

  @media (max-width: 780px) {
    .margin-notes {
      grid-template-columns: 1fr;
    }
    .note-item {
      border-right: 0;
      border-bottom: 1px solid var(--border-subtle);
    }
    .note-item:last-child {
      border-bottom: 0;
    }
  }
</style>
