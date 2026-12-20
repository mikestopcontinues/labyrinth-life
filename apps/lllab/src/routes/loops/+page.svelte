<script lang="ts">
  import PlateHeader from '$lib/components/PlateHeader.svelte';
  import type { PageData } from './$types';

  let { data }: { data: PageData } = $props();

  const sortedLoops = $derived(
    data.loops ? [...data.loops.loops].sort((a, b) => b.loop - a.loop) : [],
  );
</script>

<div class="loops-page">
  <header class="page-head">
    <span class="eyebrow">Auto-refreshing live feed · lllab-data/loops.json</span>
    <h1 class="page-title">Discovery loops record each iteration, breakthrough, and queued hypothesis</h1>
    <p class="prose-muted">
      Labyrinth Life Rules writes updated snapshots to <span class="mono">lllab-data/</span> after every loop. LLLab polls the file fingerprint every 8 seconds and reloads cleanly without Git conflicts.
    </p>
  </header>

  {#if !data.loops || sortedLoops.length === 0}
    <section class="plate empty-box">
      <span class="eyebrow">Waiting for Loop 0</span>
      <p class="prose-muted">No <code>loops.json</code> entries found yet in <code>{data.dataDir}</code>.</p>
    </section>
  {:else}
    <div class="loop-list">
      {#each sortedLoops as entry (entry.loop)}
        <article class="plate loop-card">
          <header class="loop-head">
            <div class="loop-id">
              <span class="mark-tag mark-tag-select">Loop {entry.loop}</span>
              <h2>{entry.name}</h2>
            </div>
            <div class="loop-meta mono">
              <span>{entry.totalConfigs.toLocaleString()} configs</span>
              <span>·</span>
              <span>{entry.cumulativeGames.toLocaleString()} cumulative games</span>
              <span>·</span>
              <span>{entry.completedAt.slice(0, 10)}</span>
            </div>
          </header>

          <div class="loop-body">
            <p class="prose">{entry.summary}</p>

            <div class="loop-cols">
              <section class="col-box">
                <span class="eyebrow">Key Discoveries ({entry.keyDiscoveries.length})</span>
                <ul>
                  {#each entry.keyDiscoveries as item (item)}
                    <li>{item}</li>
                  {/each}
                </ul>
              </section>

              <section class="col-box col-next">
                <span class="eyebrow">Next Opportunities ({entry.nextOpportunities.length})</span>
                <ul>
                  {#each entry.nextOpportunities as item (item)}
                    <li>{item}</li>
                  {/each}
                </ul>
              </section>
            </div>
          </div>

          {#if entry.datasetFile}
            <footer class="loop-foot">
              <span class="mono">Dataset: {entry.datasetFile}</span>
              <a href="/tuner" class="btn">Inspect in Tuner</a>
            </footer>
          {/if}
        </article>
      {/each}
    </div>
  {/if}

  <section class="plate">
    <PlateHeader
      figure="LIVE DROP INVENTORY"
      title="Files currently served from lllab-data/"
      caption="Directory: {data.dataDir}"
    />
    <div class="tbl-scroll">
      <table class="ledger">
        <thead>
          <tr>
            <th>File</th>
            <th>Title</th>
            <th>Owner</th>
            <th class="num">Size</th>
            <th class="num">Updated (UTC)</th>
          </tr>
        </thead>
        <tbody>
          {#each data.datasets as d (d.file)}
            <tr>
              <td class="mono">{d.file}</td>
              <td>{d.title}</td>
              <td class="mono">{d.owner ?? 'peer'}</td>
              <td class="num">{d.sizeLabel}</td>
              <td class="num">{d.mtimeIso ? d.mtimeIso.replace('T', ' ').slice(0, 19) : '—'}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </section>
</div>

<style>
  .loops-page {
    display: grid;
    gap: 16px;
  }

  .page-head {
    display: grid;
    gap: 6px;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--border-strong);
  }

  .page-title {
    font-size: 22px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }

  .loop-list {
    display: grid;
    gap: 14px;
  }

  .loop-head {
    padding: 14px 18px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .loop-id {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .loop-id h2 {
    font-size: 16px;
    font-weight: 600;
  }

  .loop-meta {
    font-size: 11px;
    color: var(--ink-muted);
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .loop-body {
    padding: 14px 18px;
    display: grid;
    gap: 14px;
    font-size: 13px;
  }

  .loop-cols {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
  }

  .col-box {
    padding: 12px 14px;
    border: 1px solid var(--border-subtle);
    background: var(--surface-soft);
    display: grid;
    gap: 8px;
  }

  .col-next {
    background: var(--accent-select-soft);
    border-color: var(--border-strong);
  }

  .col-box ul {
    margin: 0;
    padding-left: 18px;
    display: grid;
    gap: 6px;
    font-size: 12.5px;
    line-height: 1.45;
  }

  .loop-foot {
    padding: 9px 18px;
    border-top: 1px solid var(--border-subtle);
    background: var(--surface-soft);
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11px;
    color: var(--ink-muted);
  }

  .empty-box {
    padding: 24px;
    display: grid;
    gap: 8px;
  }

  .tbl-scroll {
    overflow-x: auto;
  }

  @media (max-width: 860px) {
    .loop-cols {
      grid-template-columns: 1fr;
    }
  }
</style>
