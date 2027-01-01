<script lang="ts">
  import { afterNavigate } from '$app/navigation';
  import { page } from '$app/state';
  import Menu from '@lucide/svelte/icons/menu';
  import { type Snippet, untrack } from 'svelte';
  import * as v from 'valibot';
  import '~/app.css';
  import styles from '~/App.module.css';
  import { createLiveSyncController, setLiveSyncContext } from '~/lib/client/liveSync.svelte';
  import { readStorage, writeStorage } from '~/lib/client/persisted';
  import { manifestQuerySpec, useQuery } from '~/lib/client/queries.svelte';
  import MetricGuideSheet from '~/lib/components/MetricGuideSheet.svelte';
  import Sidebar from '~/lib/components/Sidebar.svelte';
  import { Button, EmptyState, Plate } from '~/ui/svelte';

  const SIDEBAR_KEY = 'lllab-sidebar-collapsed-v1';
  const LAST_ROUTE_KEY = 'lllab-last-route-v1';

  interface Props {
    readonly children?: Snippet;
  }

  let { children }: Props = $props();

  const manifestQuery = useQuery(() => manifestQuerySpec());
  const liveSync = createLiveSyncController();
  setLiveSyncContext(liveSync);

  let guideOpen = $state(false);
  let sidebarCollapsed = $state(false);
  let mobileOpen = $state(false);

  const manifestErrorMessage = $derived.by(() => {
    const err = manifestQuery.error;
    if (!err) return '';
    return err instanceof Error ? err.message : String(err);
  });

  const isBackendUnreachable = $derived(
    manifestErrorMessage.includes('API 502') ||
      manifestErrorMessage.includes('API 503') ||
      manifestErrorMessage.includes('Failed to fetch'),
  );

  $effect(() => {
    document.documentElement.dataset.hydrated = 'true';
    sidebarCollapsed = readStorage(SIDEBAR_KEY, v.boolean(), false);
    untrack(() => {
      liveSync.start(8000);
    });
    return () => {
      liveSync.stop();
    };
  });

  $effect(() => {
    const m = manifestQuery.data;
    if (!m) return;
    untrack(() => {
      liveSync.seed(m.fingerprint, m.updatedAt, m.screens);
    });
  });

  afterNavigate(() => {
    liveSync.onNavigate(page.url.pathname);
    mobileOpen = false;
    writeStorage(LAST_ROUTE_KEY, page.url.pathname + page.url.search);
  });

  function toggleSidebar(): void {
    const next = !sidebarCollapsed;
    sidebarCollapsed = next;
    writeStorage(SIDEBAR_KEY, next);
  }
</script>

{#if manifestQuery.error && !manifestQuery.data}
  <div class={styles.shellErrorWrap}>
    <EmptyState
      variant="danger"
      role="alert"
      eyebrow={isBackendUnreachable ? 'Local API unreachable' : 'LLLab failed to load'}
      title={
        isBackendUnreachable
          ? 'Could not reach the lablife-labd API server'
          : 'LLLab ran into an unexpected error'
      }
    >
      {#snippet description()}
        <div class={styles.shellErrorBody}>
          <span class={['mono', styles.errorMsg]}>{manifestErrorMessage}</span>
          {#if isBackendUnreachable}
            <p class={styles.shellErrorHint}>
              Start the local API daemon (<code>:4175</code>) alongside Vite (<code>:4174</code>)
              from the repo root with <code>pnpm dev</code> (or <code>pnpm lllab</code>).
            </p>
          {/if}
        </div>
      {/snippet}
      {#snippet actions()}
        <Button variant="primary" onclick={() => void manifestQuery.refetch()}>Retry</Button>
      {/snippet}
    </EmptyState>
  </div>
{:else if manifestQuery.loading && !manifestQuery.data}
  <Plate class={styles.loadingPlate}>Loading LLLab…</Plate>
{:else}
  <div class={styles.shell}>
    <Sidebar
      pages={manifestQuery.data?.pages ?? []}
      collapsed={sidebarCollapsed}
      {mobileOpen}
      onToggleCollapse={toggleSidebar}
      onCloseMobile={() => {
        mobileOpen = false;
      }}
      onOpenGuide={() => {
        guideOpen = true;
      }}
    />

    <div class={styles.contentCol}>
      <div class={styles.mobileBar}>
        <Button
          class={styles.mobileMenuBtn}
          aria-label="Open navigation menu"
          onclick={() => {
            mobileOpen = true;
          }}
        >
          <Menu size={15} strokeWidth={1.8} aria-hidden="true" />
          <span>LLLab</span>
        </Button>
      </div>

      <main class={styles.mainWrap}>{@render children?.()}</main>
    </div>
  </div>

  <MetricGuideSheet bind:open={guideOpen} />
{/if}
