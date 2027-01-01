<script lang="ts">
  import { page } from '$app/state';
  import Activity from '@lucide/svelte/icons/activity';
  import BookOpen from '@lucide/svelte/icons/book-open';
  import ChartColumn from '@lucide/svelte/icons/chart-column';
  import ChartLine from '@lucide/svelte/icons/chart-line';
  import Compass from '@lucide/svelte/icons/compass';
  import Eye from '@lucide/svelte/icons/eye';
  import FileText from '@lucide/svelte/icons/file-text';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import GitBranch from '@lucide/svelte/icons/git-branch';
  import LayoutDashboard from '@lucide/svelte/icons/layout-dashboard';
  import PanelLeftClose from '@lucide/svelte/icons/panel-left-close';
  import PanelLeftOpen from '@lucide/svelte/icons/panel-left-open';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import Shapes from '@lucide/svelte/icons/shapes';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Star from '@lucide/svelte/icons/star';
  import X from '@lucide/svelte/icons/x';
  import { useLiveSync } from '~/lib/client/liveSync.svelte';
  import type { ManifestPage } from '~/lib/domain/schemas';
  import styles from './Sidebar.module.css';

  interface Props {
    readonly pages: readonly ManifestPage[];
    readonly collapsed: boolean;
    readonly mobileOpen: boolean;
    readonly onToggleCollapse: () => void;
    readonly onCloseMobile: () => void;
    readonly onOpenGuide: () => void;
  }

  let { pages, collapsed, mobileOpen, onToggleCollapse, onCloseMobile, onOpenGuide }: Props =
    $props();

  const liveSync = useLiveSync();
  const pathname = $derived(page.url.pathname);
  const showLabels = $derived(!collapsed || mobileOpen);

  const syncLabel = $derived.by(() => {
    if (liveSync.status === 'checking') return 'Checking…';
    if (liveSync.status === 'updated') return 'Updated';
    if (liveSync.status === 'offline') return 'Offline';
    if (!liveSync.updatedAt) return 'Live';
    const dt = new Date(liveSync.updatedAt);
    if (!Number.isFinite(dt.getTime())) return 'Live';
    const time = dt.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    return `Live · ${time}`;
  });

  function isActive(href: string, exact = false): boolean {
    if (exact) return pathname === href;
    return pathname === href || pathname.startsWith(`${href}/`);
  }

  function handleNavClick(): void {
    if (mobileOpen) onCloseMobile();
  }
</script>

{#if mobileOpen}
  <button
    type="button"
    class={styles.mobileBackdrop}
    aria-label="Close navigation menu"
    onclick={onCloseMobile}
  ></button>
{/if}

<aside
  class={[styles.sidebar, collapsed && styles.isCollapsed, mobileOpen && styles.isMobileOpen]}
  aria-label="Primary navigation"
>
  <div class={styles.sbTop}>
    <a
      href="/"
      class={styles.brand}
      aria-label="LLLab home"
      data-sveltekit-preload-data="hover"
      onclick={handleNavClick}
    >
      <span class={styles.brandMark}>{showLabels ? 'LLLab' : 'LL'}</span>
    </a>

    <button
      type="button"
      class={[styles.iconBtn, styles.desktopOnly]}
      onclick={onToggleCollapse}
      aria-label={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
      title={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
    >
      {#if collapsed}
        <PanelLeftOpen size={15} strokeWidth={1.75} aria-hidden="true" />
      {:else}
        <PanelLeftClose size={15} strokeWidth={1.75} aria-hidden="true" />
      {/if}
    </button>

    <button
      type="button"
      class={[styles.iconBtn, styles.mobileOnly]}
      onclick={onCloseMobile}
      aria-label="Close menu"
    >
      <X size={15} strokeWidth={1.75} aria-hidden="true" />
    </button>
  </div>

  <nav class={styles.sbNav}>
    <div class={styles.navGroup}>
      <a
        href="/"
        class={[styles.navItem, isActive('/', true) && styles.isActive]}
        aria-current={isActive('/', true) ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Overview — active configuration across Rules, Roles, and Style"
        onclick={handleNavClick}
      >
        <LayoutDashboard size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Overview</span>
        {/if}
      </a>
    </div>

    <div class={styles.navGroup}>
      {#if showLabels}
        <div class={styles.groupLabel}>Multi</div>
      {/if}
      <a
        href="/rules"
        class={[
          styles.navItem,
          showLabels && styles.isChild,
          isActive('/rules', true) && styles.isActive,
        ]}
        aria-current={isActive('/rules', true) ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Multi Rules — explore, filter, and shortlist multiplayer rulesets"
        onclick={handleNavClick}
      >
        <SlidersHorizontal size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Multi Rules</span>
        {/if}
      </a>
      <a
        href="/rules/progress"
        class={[
          styles.navItem,
          showLabels && styles.isChild,
          isActive('/rules/progress') && styles.isActive,
        ]}
        aria-current={isActive('/rules/progress') ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Multi Progress — search convergence and sweep grid"
        onclick={handleNavClick}
      >
        <GitBranch size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Multi Progress</span>
        {/if}
      </a>
    </div>

    <div class={styles.navGroup}>
      {#if showLabels}
        <div class={styles.groupLabel}>Solo</div>
      {/if}
      <a
        href="/rules/solo"
        class={[
          styles.navItem,
          showLabels && styles.isChild,
          isActive('/rules/solo', true) && styles.isActive,
        ]}
        aria-current={isActive('/rules/solo', true) ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Solo Rules — compare 1P modes and shared-box impact"
        onclick={handleNavClick}
      >
        <Compass size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Solo Rules</span>
        {/if}
      </a>
      <a
        href="/rules/solo/progress"
        class={[
          styles.navItem,
          showLabels && styles.isChild,
          isActive('/rules/solo/progress') && styles.isActive,
        ]}
        aria-current={isActive('/rules/solo/progress') ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Solo Progress — wave evolution, calibration, and tested configs"
        onclick={handleNavClick}
      >
        <ChartLine size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Solo Progress</span>
        {/if}
      </a>
    </div>

    <div class={styles.navGroup}>
      {#if showLabels}
        <div class={styles.groupLabel}>Roles</div>
      {/if}
      <a
        href="/roles/cards"
        class={[
          styles.navItem,
          showLabels && styles.isChild,
          isActive('/roles/cards') && styles.isActive,
        ]}
        aria-current={isActive('/roles/cards') ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Role Cards & Table"
        onclick={handleNavClick}
      >
        <FileText size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Cards</span>
        {/if}
      </a>
      <a
        href="/roles/health"
        class={[
          styles.navItem,
          showLabels && styles.isChild,
          isActive('/roles/health') && styles.isActive,
        ]}
        aria-current={isActive('/roles/health') ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Deck Health & Calibration Studies"
        onclick={handleNavClick}
      >
        <Activity size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Deck Health</span>
        {/if}
      </a>
      <a
        href="/roles/rater"
        class={[
          styles.navItem,
          showLabels && styles.isChild,
          isActive('/roles/rater') && styles.isActive,
        ]}
        aria-current={isActive('/roles/rater') ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Human Role Rater (1–5)"
        onclick={handleNavClick}
      >
        <Star size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Role Rater</span>
        {/if}
      </a>
      <a
        href="/roles/insights"
        class={[
          styles.navItem,
          showLabels && styles.isChild,
          isActive('/roles/insights') && styles.isActive,
        ]}
        aria-current={isActive('/roles/insights') ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Human Rater Insights & Roster"
        onclick={handleNavClick}
      >
        <ChartColumn size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Rater Insights</span>
        {/if}
      </a>
    </div>

    <div class={styles.navGroup}>
      {#if showLabels}
        <div class={styles.groupLabel}>Style</div>
      {/if}
      <a
        href="/style/overview"
        class={[
          styles.navItem,
          showLabels && styles.isChild,
          isActive('/style/overview') && styles.isActive,
        ]}
        aria-current={isActive('/style/overview') ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Style Overview — 16 powers, 8 cards, and table ergonomics"
        onclick={handleNavClick}
      >
        <Eye size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Style Overview</span>
        {/if}
      </a>
      <a
        href="/style/icons"
        class={[
          styles.navItem,
          showLabels && styles.isChild,
          isActive('/style/icons') && styles.isActive,
        ]}
        aria-current={isActive('/style/icons') ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Icon Config — presets and per-power glyph selector"
        onclick={handleNavClick}
      >
        <Shapes size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Icon Config</span>
        {/if}
      </a>
    </div>

    <div class={styles.navGroup}>
      <a
        href="/reports"
        class={[styles.navItem, isActive('/reports') && styles.isActive]}
        aria-current={isActive('/reports') ? 'page' : undefined}
        data-sveltekit-preload-data="hover"
        title="Reports"
        onclick={handleNavClick}
      >
        <FolderOpen size={15} strokeWidth={1.75} aria-hidden="true" />
        {#if showLabels}
          <span>Reports</span>
          {#if pages.length > 0}
            <span class={[styles.navCount, 'mono']}>{pages.length}</span>
          {/if}
        {/if}
      </a>
    </div>
  </nav>

  <div class={styles.sbFoot}>
    <button
      type="button"
      class={styles.footBtn}
      onclick={() => {
        onOpenGuide();
        handleNavClick();
      }}
      title="Metric Guide"
    >
      <BookOpen size={14} strokeWidth={1.75} aria-hidden="true" />
      {#if showLabels}
        <span>Metric Guide</span>
      {/if}
    </button>

    <button
      type="button"
      class={styles.footBtn}
      onclick={() => void liveSync.check(true)}
      title="Check for fresh data updates"
    >
      <span
        class={[
          styles.syncDot,
          liveSync.status === 'updated' && styles.isUpdated,
          liveSync.status === 'offline' && styles.isOffline,
        ]}
        aria-hidden="true"
      ></span>
      {#if showLabels}
        <span class={[styles.syncTxt, 'mono']}>{syncLabel}</span>
        <RefreshCw size={12} strokeWidth={1.75} aria-hidden="true" />
      {/if}
    </button>
  </div>
</aside>
