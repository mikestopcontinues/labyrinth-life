<script lang="ts">
  import { untrack } from 'svelte';
  import '../app.css';
  import Sidebar from '$lib/components/Sidebar.svelte';
  import MetricGuideSheet from '$lib/components/MetricGuideSheet.svelte';
  import { liveSync } from '$lib/client/liveSync.svelte';
  import type { LayoutData } from './$types';

  let { data, children }: { data: LayoutData; children: import('svelte').Snippet } = $props();
  let guideOpen = $state(false);
  let sidebarCollapsed = $state(false);
  let restored = $state(false);

  const SIDEBAR_KEY = 'lllab-sidebar-collapsed';

  $effect(() => {
    if (restored || typeof window === 'undefined') return;
    restored = true;
    try {
      sidebarCollapsed = localStorage.getItem(SIDEBAR_KEY) === '1';
    } catch {
      // Ignore storage errors.
    }
  });

  function toggleSidebar() {
    sidebarCollapsed = !sidebarCollapsed;
    try {
      localStorage.setItem(SIDEBAR_KEY, sidebarCollapsed ? '1' : '0');
    } catch {
      // Ignore storage errors.
    }
  }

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
  <Sidebar
    pages={data.manifest.pages}
    collapsed={sidebarCollapsed}
    onToggleCollapse={toggleSidebar}
    onOpenGuide={() => (guideOpen = true)}
  />

  <main class="main-wrap">
    {@render children()}
  </main>
</div>

<MetricGuideSheet
  bind:open={guideOpen}
  onOpenChange={(next) => (guideOpen = next)}
/>

<style>
  .shell {
    min-height: 100dvh;
    display: flex;
    align-items: stretch;
  }

  .main-wrap {
    flex: 1;
    min-width: 0;
    width: 100%;
    max-width: var(--shell-max);
    margin: 0 auto;
    padding: 18px 22px 40px;
  }

  @media (max-width: 780px) {
    .main-wrap {
      padding: 12px 12px 28px;
    }
  }
</style>
