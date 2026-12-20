<script lang="ts">
  import { page } from '$app/state';
  import { RefreshCw, BookOpen } from '@lucide/svelte';
  import { liveSync } from '$lib/client/liveSync.svelte';

  interface Props {
    pageCount: number;
    onOpenGuide: () => void;
  }

  let { pageCount, onOpenGuide }: Props = $props();

  const navItems = [
    { href: '/', label: 'Frontier', match: (p: string) => p === '/' },
    { href: '/tuner', label: 'Tuner', match: (p: string) => p.startsWith('/tuner') },
    { href: '/loops', label: 'Loops', match: (p: string) => p.startsWith('/loops') },
    { href: '/sims', label: 'Audience', match: (p: string) => p.startsWith('/sims') },
    { href: '/explore', label: 'Explore', match: (p: string) => p.startsWith('/explore') },
  ];

  const syncLabel = $derived.by(() => {
    if (liveSync.status === 'checking') return 'Checking…';
    if (liveSync.status === 'updated') return 'Updated';
    if (liveSync.status === 'offline') return 'Offline';
    return liveSync.updatedAt
      ? `Synced ${liveSync.updatedAt.slice(11, 16)}Z`
      : 'Live';
  });
</script>

<header class="masthead">
  <div class="masthead-inner">
    <a href="/" class="brand" aria-label="LLLab home">
      <span class="brand-mark">LLLab</span>
      <span class="brand-sub">Labyrinth Life Atlas</span>
    </a>

    <nav class="nav" aria-label="Primary navigation">
      {#each navItems as item (item.href)}
        {@const active = item.match(page.url.pathname)}
        <a
          href={item.href}
          class="nav-link"
          class:is-active={active}
          aria-current={active ? 'page' : undefined}
        >
          {item.label}{#if item.href === '/explore' && pageCount > 0}<span class="nav-count">{pageCount}</span>{/if}
        </a>
      {/each}
    </nav>

    <div class="tools">
      <button type="button" class="btn btn-quiet tool-btn" onclick={onOpenGuide}>
        <BookOpen size={13} strokeWidth={1.75} />
        <span>Metrics</span>
      </button>

      <button
        type="button"
        class="sync-btn"
        onclick={() => liveSync.check(true)}
        title="Check lllab-data/ for fresh JSON drops"
      >
        <span
          class="sync-dot"
          class:is-updated={liveSync.status === 'updated'}
          class:is-offline={liveSync.status === 'offline'}
        ></span>
        <span class="mono">{syncLabel}</span>
        <RefreshCw size={12} strokeWidth={1.75} />
      </button>
    </div>
  </div>
</header>

<style>
  .masthead {
    position: sticky;
    top: 0;
    z-index: 40;
    background: var(--surface);
    border-bottom: 1px solid var(--border-strong);
  }

  .masthead-inner {
    max-width: var(--shell-max);
    margin: 0 auto;
    padding: 0 20px;
    height: 46px;
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: center;
    gap: 24px;
  }

  .brand {
    display: inline-flex;
    align-items: baseline;
    gap: 9px;
  }

  .brand-mark {
    font-size: 16px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--ink-primary);
  }

  .brand-sub {
    font-family: var(--font-mono);
    font-size: 10.5px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--ink-muted);
  }

  .nav {
    display: flex;
    align-items: stretch;
    gap: 4px;
    height: 100%;
  }

  .nav-link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 0 12px;
    font-size: 13px;
    font-weight: 500;
    color: var(--ink-muted);
    border-bottom: 2px solid transparent;
    transition: color 120ms ease, border-color 120ms ease;
  }

  .nav-link:hover {
    color: var(--ink-primary);
  }

  .nav-link.is-active {
    color: var(--ink-primary);
    border-bottom-color: var(--ink-primary);
  }

  .nav-count {
    font-family: var(--font-mono);
    font-size: 10px;
    padding: 0 4px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    color: var(--ink-muted);
  }

  .tools {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .tool-btn {
    padding: 4px 8px;
    font-size: 12px;
  }

  .sync-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius);
    background: var(--surface-soft);
    font-size: 11px;
    color: var(--ink-muted);
    cursor: pointer;
  }

  .sync-btn:hover {
    border-color: var(--border-strong);
    color: var(--ink-primary);
  }

  .sync-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent-select);
  }

  .sync-dot.is-updated {
    background: var(--seat-3);
  }

  .sync-dot.is-offline {
    background: var(--delta-neg);
  }

  @media (max-width: 780px) {
    .masthead-inner {
      padding: 0 12px;
      gap: 10px;
      grid-template-columns: auto 1fr;
    }
    .brand-sub,
    .tools {
      display: none;
    }
    .nav {
      overflow-x: auto;
    }
  }
</style>
