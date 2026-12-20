<script lang="ts">
  import { page } from '$app/state';
  import {
    BookOpen,
    Compass,
    FileText,
    FolderOpen,
    GitBranch,
    PanelLeftClose,
    PanelLeftOpen,
    RefreshCw,
    Shapes,
    SlidersHorizontal,
    Users,
    X,
  } from '@lucide/svelte';
  import { liveSync } from '$lib/client/liveSync.svelte';
  import type { ManifestPage } from '$lib/domain/schemas';

  interface Props {
    pages: readonly ManifestPage[];
    collapsed: boolean;
    mobileOpen: boolean;
    onToggleCollapse: () => void;
    onCloseMobile: () => void;
    onOpenGuide: () => void;
  }

  let {
    pages,
    collapsed,
    mobileOpen,
    onToggleCollapse,
    onCloseMobile,
    onOpenGuide,
  }: Props = $props();

  const pathname = $derived(page.url.pathname);

  const syncLabel = $derived.by(() => {
    if (liveSync.status === 'checking') return 'Checking…';
    if (liveSync.status === 'updated') return 'Updated';
    if (liveSync.status === 'offline') return 'Offline';
    return liveSync.updatedAt ? liveSync.updatedAt.slice(11, 16) + 'Z' : 'Live';
  });

  function isActive(href: string, exact = false): boolean {
    if (exact) return pathname === href;
    return pathname === href || pathname.startsWith(href + '/');
  }

  function handleNavClick() {
    if (mobileOpen) onCloseMobile();
  }
</script>

{#if mobileOpen}
  <button
    type="button"
    class="mobile-backdrop"
    aria-label="Close navigation menu"
    onclick={onCloseMobile}
  ></button>
{/if}

<aside
  class={{ sidebar: true, 'is-collapsed': collapsed, 'is-mobile-open': mobileOpen }}
  aria-label="Primary navigation"
>
  <div class="sb-top">
    <a href="/" class="brand" aria-label="LLLab home" onclick={handleNavClick}>
      <span class="brand-mark">{collapsed && !mobileOpen ? 'LL' : 'LLLab'}</span>
    </a>

    <button
      type="button"
      class="icon-btn desktop-only"
      onclick={onToggleCollapse}
      aria-label={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
      title={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
    >
      {#if collapsed}
        <PanelLeftOpen size={15} strokeWidth={1.75} />
      {:else}
        <PanelLeftClose size={15} strokeWidth={1.75} />
      {/if}
    </button>

    <button
      type="button"
      class="icon-btn mobile-only"
      onclick={onCloseMobile}
      aria-label="Close menu"
    >
      <X size={15} strokeWidth={1.75} />
    </button>
  </div>

  <nav class="sb-nav">
    <a
      href="/"
      class={{ 'nav-item': true, 'is-active': isActive('/', true) }}
      aria-current={isActive('/', true) ? 'page' : undefined}
      title="Frontier"
      onclick={handleNavClick}
    >
      <Compass size={15} strokeWidth={1.75} />
      {#if !collapsed || mobileOpen}<span>Frontier</span>{/if}
    </a>

    <div class="nav-group">
      {#if !collapsed || mobileOpen}<div class="group-label">Rules</div>{/if}
      <a
        href="/tuner"
        class={{ 'nav-item': true, 'is-child': !collapsed || mobileOpen, 'is-active': isActive('/tuner') }}
        aria-current={isActive('/tuner') ? 'page' : undefined}
        title="Rule Tuner"
        onclick={handleNavClick}
      >
        <SlidersHorizontal size={15} strokeWidth={1.75} />
        {#if !collapsed || mobileOpen}<span>Tuner</span>{/if}
      </a>
      <a
        href="/loops"
        class={{ 'nav-item': true, 'is-child': !collapsed || mobileOpen, 'is-active': isActive('/loops') }}
        aria-current={isActive('/loops') ? 'page' : undefined}
        title="Discovery Loops"
        onclick={handleNavClick}
      >
        <GitBranch size={15} strokeWidth={1.75} />
        {#if !collapsed || mobileOpen}<span>Loops</span>{/if}
      </a>
    </div>

    <div class="nav-group">
      {#if !collapsed || mobileOpen}<div class="group-label">Audience</div>{/if}
      <a
        href="/sims"
        class={{ 'nav-item': true, 'is-child': !collapsed || mobileOpen, 'is-active': isActive('/sims', true) }}
        aria-current={isActive('/sims', true) ? 'page' : undefined}
        title="Audience Overview"
        onclick={handleNavClick}
      >
        <Users size={15} strokeWidth={1.75} />
        {#if !collapsed || mobileOpen}<span>Overview</span>{/if}
      </a>
      <a
        href="/sims/roles"
        class={{ 'nav-item': true, 'is-child': !collapsed || mobileOpen, 'is-active': isActive('/sims/roles') }}
        aria-current={isActive('/sims/roles') ? 'page' : undefined}
        title="Role Explorer (120)"
        onclick={handleNavClick}
      >
        <FileText size={15} strokeWidth={1.75} />
        {#if !collapsed || mobileOpen}<span>Roles (120)</span>{/if}
      </a>
      <a
        href="/sims/icons"
        class={{ 'nav-item': true, 'is-child': !collapsed || mobileOpen, 'is-active': isActive('/sims/icons') }}
        aria-current={isActive('/sims/icons') ? 'page' : undefined}
        title="Icons & Card_N (745)"
        onclick={handleNavClick}
      >
        <Shapes size={15} strokeWidth={1.75} />
        {#if !collapsed || mobileOpen}<span>Icons &amp; Card_N</span>{/if}
      </a>
    </div>

    <div class="nav-group">
      <a
        href="/explore"
        class={{ 'nav-item': true, 'is-active': isActive('/explore', true) }}
        aria-current={isActive('/explore', true) ? 'page' : undefined}
        title="Explore"
        onclick={handleNavClick}
      >
        <FolderOpen size={15} strokeWidth={1.75} />
        {#if !collapsed || mobileOpen}
          <span>Explore</span>
          {#if pages.length > 0}<span class="nav-count mono">{pages.length}</span>{/if}
        {/if}
      </a>

      {#if (!collapsed || mobileOpen) && pages.length > 0}
        {#each pages as p (p.slug)}
          {@const href = `/explore/${p.slug}`}
          <a
            {href}
            class={{ 'nav-item': true, 'is-child': true, 'is-active': isActive(href, true) }}
            aria-current={isActive(href, true) ? 'page' : undefined}
            onclick={handleNavClick}
          >
            <span class="child-label">{p.title}</span>
          </a>
        {/each}
      {/if}
    </div>
  </nav>

  <div class="sb-foot">
    <button
      type="button"
      class="foot-btn"
      onclick={() => {
        onOpenGuide();
        handleNavClick();
      }}
      title="Metric field guide"
    >
      <BookOpen size={14} strokeWidth={1.75} />
      {#if !collapsed || mobileOpen}<span>Metrics</span>{/if}
    </button>

    <button
      type="button"
      class="foot-btn"
      onclick={() => liveSync.check(true)}
      title="Check lllab-data/ for fresh drops"
    >
      <span
        class={{
          'sync-dot': true,
          'is-updated': liveSync.status === 'updated',
          'is-offline': liveSync.status === 'offline',
        }}
      ></span>
      {#if !collapsed || mobileOpen}
        <span class="mono sync-txt">{syncLabel}</span>
        <RefreshCw size={12} strokeWidth={1.75} />
      {/if}
    </button>
  </div>
</aside>

<style>
  .mobile-backdrop {
    display: none;
  }

  .sidebar {
    position: sticky;
    top: 0;
    height: 100dvh;
    width: 212px;
    flex: none;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border-right: 1px solid var(--border-strong);
    z-index: 40;
    transition: width 140ms ease, transform 160ms ease;
  }

  .sidebar.is-collapsed {
    width: 52px;
  }

  .sb-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    height: 46px;
    padding: 0 10px 0 14px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .sidebar.is-collapsed .sb-top {
    padding: 10px 6px 8px;
    justify-content: center;
    flex-direction: column;
    height: auto;
    gap: 6px;
  }

  .brand {
    display: inline-flex;
    align-items: center;
  }

  .brand-mark {
    font-size: 15.5px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--ink-primary);
  }

  .icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius);
    background: transparent;
    color: var(--ink-muted);
    cursor: pointer;
  }

  .icon-btn:hover {
    background: var(--surface-soft);
    border-color: var(--border-subtle);
    color: var(--ink-primary);
  }

  .mobile-only {
    display: none;
  }

  .sb-nav {
    flex: 1;
    overflow-y: auto;
    padding: 10px 8px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .nav-group {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .sidebar.is-collapsed .nav-group {
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .group-label {
    padding: 2px 8px 4px;
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: 500;
    letter-spacing: 0.07em;
    text-transform: uppercase;
    color: var(--ink-subtle);
  }

  .nav-item {
    display: flex;
    align-items: center;
    gap: 9px;
    height: 31px;
    padding: 0 8px;
    border-radius: var(--radius);
    font-size: 13px;
    font-weight: 500;
    color: var(--ink-muted);
    white-space: nowrap;
    overflow: hidden;
    transition: background-color 110ms ease, color 110ms ease;
  }

  .sidebar.is-collapsed .nav-item {
    justify-content: center;
    padding: 0;
  }

  .nav-item.is-child {
    padding-left: 16px;
    margin-left: 6px;
    border-left: 1px solid var(--border-subtle);
    border-radius: 0 var(--radius) var(--radius) 0;
    font-size: 12.5px;
  }

  .nav-item:hover {
    background: var(--surface-soft);
    color: var(--ink-primary);
  }

  .nav-item.is-active {
    background: var(--accent-select-soft);
    color: var(--accent-select);
    font-weight: 600;
  }

  .nav-item.is-child.is-active {
    border-left-color: var(--accent-select);
  }

  .child-label {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .nav-count {
    margin-left: auto;
    font-size: 10px;
    padding: 0 4px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    color: var(--ink-muted);
  }

  .sb-foot {
    padding: 8px;
    border-top: 1px solid var(--border-subtle);
    display: grid;
    gap: 4px;
  }

  .foot-btn {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 8px;
    border: 1px solid transparent;
    border-radius: var(--radius);
    background: transparent;
    font-size: 12px;
    color: var(--ink-muted);
    cursor: pointer;
    width: 100%;
    text-align: left;
  }

  .sidebar.is-collapsed .foot-btn {
    justify-content: center;
    padding: 0;
  }

  .foot-btn:hover {
    background: var(--surface-soft);
    border-color: var(--border-subtle);
    color: var(--ink-primary);
  }

  .sync-txt {
    font-size: 11px;
    flex: 1;
  }

  .sync-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent-select);
    flex: none;
  }

  .sync-dot.is-updated {
    background: var(--seat-3);
  }

  .sync-dot.is-offline {
    background: var(--delta-neg);
  }

  @media (max-width: 900px) {
    .mobile-backdrop {
      display: block;
      position: fixed;
      inset: 0;
      background: oklch(11% 0.005 180 / 0.35);
      border: 0;
      z-index: 48;
      cursor: pointer;
    }

    .sidebar,
    .sidebar.is-collapsed {
      position: fixed;
      top: 0;
      left: 0;
      bottom: 0;
      width: 236px;
      z-index: 50;
      transform: translateX(-100%);
    }

    .sidebar.is-mobile-open {
      transform: translateX(0);
    }

    .sidebar.is-collapsed .sb-top {
      flex-direction: row;
      justify-content: space-between;
      height: 46px;
      padding: 0 10px 0 14px;
    }

    .sidebar.is-collapsed .nav-item,
    .sidebar.is-collapsed .foot-btn {
      justify-content: flex-start;
      padding: 0 8px;
    }

    .sidebar.is-collapsed .nav-item.is-child {
      padding-left: 16px;
    }

    .sidebar.is-collapsed .nav-group {
      padding-top: 0;
      border-top: 0;
    }

    .desktop-only {
      display: none;
    }

    .mobile-only {
      display: inline-flex;
    }
  }
</style>
