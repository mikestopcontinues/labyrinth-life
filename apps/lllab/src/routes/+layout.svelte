<script lang="ts">
  import { untrack } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { Menu } from '@lucide/svelte';
  import '../app.css';
  import Sidebar from '$lib/components/Sidebar.svelte';
  import MetricGuideSheet from '$lib/components/MetricGuideSheet.svelte';
  import { liveSync } from '$lib/client/liveSync.svelte';
  import { readStorage, writeStorage } from '$lib/client/persisted.svelte';
  import type { LayoutData } from './$types';

  let { data, children }: { data: LayoutData; children: import('svelte').Snippet } = $props();
  let guideOpen = $state(false);
  let sidebarCollapsed = $state(false);
  let mobileOpen = $state(false);
  let restored = $state(false);

  const SIDEBAR_KEY = 'lllab-sidebar-collapsed-v1';
  const LAST_ROUTE_KEY = 'lllab-last-route-v1';

  $effect(() => {
    if (restored || typeof window === 'undefined') return;
    restored = true;
    sidebarCollapsed = readStorage<boolean>(SIDEBAR_KEY, false);

    // If user lands on bare root via an app restart/reload after working elsewhere,
    // keep the current URL if it's a specific route; only restore lastRoute if requested
    // or keep track of current route for seamless return.
    const current = window.location.pathname + window.location.search;
    const navEntries = performance.getEntriesByType('navigation');
    const navType = (navEntries[0] as PerformanceNavigationTiming | undefined)?.type;
    const saved = readStorage<string | null>(LAST_ROUTE_KEY, null);
    if (navType === 'reload' && current === '/' && saved && saved !== '/' && saved.startsWith('/')) {
      void goto(saved, { replaceState: true });
    }
  });

  $effect(() => {
    if (!restored || typeof window === 'undefined') return;
    const current = page.url.pathname + page.url.search;
    untrack(() => {
      writeStorage(LAST_ROUTE_KEY, current);
    });
  });

  function toggleSidebar() {
    sidebarCollapsed = !sidebarCollapsed;
    writeStorage(SIDEBAR_KEY, sidebarCollapsed);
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
    {mobileOpen}
    onToggleCollapse={toggleSidebar}
    onCloseMobile={() => (mobileOpen = false)}
    onOpenGuide={() => (guideOpen = true)}
  />

  <div class="content-col">
    <div class="mobile-bar">
      <button
        type="button"
        class="btn mobile-menu-btn"
        aria-label="Open navigation menu"
        onclick={() => (mobileOpen = true)}
      >
        <Menu size={15} strokeWidth={1.8} />
        <span>LLLab</span>
      </button>
    </div>

    <main class="main-wrap">
      {@render children()}
    </main>
  </div>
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

  .content-col {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .mobile-bar {
    display: none;
  }

  .main-wrap {
    flex: 1;
    min-width: 0;
    width: 100%;
    max-width: var(--shell-max);
    margin: 0 auto;
    padding: 18px 22px 40px;
  }

  @media (max-width: 900px) {
    .mobile-bar {
      display: flex;
      align-items: center;
      padding: 8px 12px 0;
    }

    .mobile-menu-btn {
      font-weight: 700;
    }

    .main-wrap {
      padding: 12px 12px 28px;
    }
  }
</style>
