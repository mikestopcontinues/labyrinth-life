<script lang="ts">
  import { ArrowRight } from '@lucide/svelte';
  import PlateHeader from '$lib/components/PlateHeader.svelte';
  import type { PageData } from './$types';

  let { data }: { data: PageData } = $props();

  const exampleManifest = `{
  "schemaVersion": 1,
  "updatedAt": "2026-12-20T15:00:00Z",
  "datasets": [
    {
      "id": "loop1-showdown",
      "file": "v7-joint-rules-audience.json",
      "title": "Loop 1 Joint Matrix",
      "owner": "rules"
    }
  ],
  "pages": [
    {
      "slug": "tension-floor-study",
      "title": "Tension Floor Calibration",
      "owner": "sims",
      "summary": "Compares zero-stakes penalties against real player churn.",
      "specFile": "pages/tension-floor-study.json"
    }
  ]
}`;
</script>

<div class="explore-page">
  <header class="page-head">
    <span class="eyebrow">Extensible Peer Surface · Zero-merge research publishing</span>
    <h1 class="page-title">Peers publish new datasets and pages directly into <code>lllab-data/</code></h1>
    <p class="prose-muted">
      Drop a validated JSON page spec in <span class="mono">lllab-data/pages/&lt;slug&gt;.json</span> (or register it in <span class="mono">manifest.json</span>) and it immediately appears here and renders at <span class="mono">/explore/&lt;slug&gt;</span>.
    </p>
  </header>

  <section class="plate">
    <PlateHeader
      figure="Peer Pages Registry"
      title="{data.manifest.pages.length} dynamic peer page{data.manifest.pages.length === 1 ? '' : 's'} registered"
      caption="Source: {data.manifest.dataDir}"
    />

    {#if data.manifest.pages.length === 0}
      <div class="empty-pages">
        <p class="prose-muted">
          No custom peer pages have been dropped into <code>lllab-data/pages/</code> yet.
          Both <strong>Labyrinth Life Rules</strong> and <strong>Labyrinth Life Sims</strong> can publish declarative plates using the schema below — or request dedicated Svelte components for bespoke interactions.
        </p>
      </div>
    {:else}
      <div class="page-list">
        {#each data.manifest.pages as p (p.slug)}
          <a href="/explore/{p.slug}" class="page-row">
            <div>
              <strong>{p.title}</strong>
              {#if p.summary}<p class="prose-muted small">{p.summary}</p>{/if}
            </div>
            <div class="row-right">
              <span class="mark-tag">{p.owner ?? 'peer'}</span>
              <ArrowRight size={13} />
            </div>
          </a>
        {/each}
      </div>
    {/if}
  </section>

  <div class="two-col">
    <section class="plate">
      <PlateHeader
        figure="Schema Contract · manifest.json"
        title="Optional registry for datasets and peer pages"
        caption="Auto-discovery still finds root *.json and pages/*.json even without manifest.json"
      />
      <pre class="code-box mono">{exampleManifest}</pre>
    </section>

    <section class="plate">
      <PlateHeader
        figure="Supported Dynamic Blocks"
        title="Declarative page blocks rendered at /explore/[slug]"
        caption="Validated strictly via Valibot before rendering"
      />
      <ul class="block-guide">
        <li><span class="mono">prose</span> — Editorial text block (<span class="mono">title?</span>, <span class="mono">body</span>)</li>
        <li><span class="mono">callout</span> — Margin finding/caution (<span class="mono">tone</span>, <span class="mono">title</span>, <span class="mono">body</span>)</li>
        <li><span class="mono">facts</span> — Structured key/value definitions (<span class="mono">items[]</span>)</li>
        <li><span class="mono">table</span> — Aligned monograph table (<span class="mono">columns[]</span>, <span class="mono">rows[]</span>)</li>
        <li><span class="mono">bar</span> — Horizontal ink/cobalt ECharts bar chart (<span class="mono">data[]</span>)</li>
        <li><span class="mono">scatter</span> — Interactive ECharts XY scatter (<span class="mono">points[]</span>)</li>
      </ul>
    </section>
  </div>
</div>

<style>
  .explore-page {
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

  .empty-pages {
    padding: 18px 16px;
    font-size: 13px;
  }

  .page-list {
    display: grid;
  }

  .page-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .page-row:last-child {
    border-bottom: 0;
  }

  .page-row:hover {
    background: var(--surface-soft);
  }

  .row-right {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .small {
    font-size: 12px;
    margin-top: 2px;
  }

  .two-col {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
    align-items: start;
  }

  .code-box {
    margin: 0;
    padding: 14px 16px;
    background: var(--surface-soft);
    font-size: 11.5px;
    line-height: 1.5;
    overflow-x: auto;
  }

  .block-guide {
    margin: 0;
    padding: 14px 18px 16px 32px;
    display: grid;
    gap: 8px;
    font-size: 12.5px;
    line-height: 1.45;
  }

  @media (max-width: 900px) {
    .two-col {
      grid-template-columns: 1fr;
    }
  }
</style>
