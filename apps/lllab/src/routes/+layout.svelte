<script lang="ts">
  import { untrack } from 'svelte';
  import '../app.css';
  import Masthead from '$lib/components/Masthead.svelte';
  import MetricGuideSheet from '$lib/components/MetricGuideSheet.svelte';
  import { liveSync } from '$lib/client/liveSync.svelte';
  import type { LayoutData } from './$types';

  let { data, children }: { data: LayoutData; children: import('svelte').Snippet } = $props();
  let guideOpen = $state(false);

  $effect(() => {
    const fp = data.manifest.fingerprint;
    const ua = data.manifest.updatedAt;
    untrack(() => {
      liveSync.seed(fp, ua);
      liveSync.start(8000);
    });
    return () => liveSync.stop();
  });
</script>

<div class="shell">
  <Masthead
    pageCount={data.manifest.pages.length}
    onOpenGuide={() => (guideOpen = true)}
  />

  <main class="main-wrap">
    {@render children()}
  </main>

  <footer class="colophon">
    <div class="colophon-inner">
      <span class="mono">LLLab · Labyrinth Life Research Atlas</span>
      <span class="mono">
        {data.manifest.datasets.length} live drops · port 4174 · reads directly from lllab-data/
      </span>
    </div>
  </footer>
</div>

<MetricGuideSheet
  bind:open={guideOpen}
  onOpenChange={(next) => (guideOpen = next)}
/>

<style>
  .shell {
    min-height: 100dvh;
    display: flex;
    flex-direction: column;
  }

  .main-wrap {
    flex: 1;
    width: 100%;
    max-width: var(--shell-max);
    margin: 0 auto;
    padding: 20px 20px 44px;
  }

  .colophon {
    border-top: 1px solid var(--border-subtle);
    background: var(--surface-soft);
  }

  .colophon-inner {
    max-width: var(--shell-max);
    margin: 0 auto;
    padding: 12px 20px;
    display: flex;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    font-size: 11px;
    color: var(--ink-muted);
  }

  @media (max-width: 780px) {
    .main-wrap {
      padding: 14px 12px 32px;
    }
  }
</style>
