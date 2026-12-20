<script lang="ts">
  import { page } from '$app/state';

  const items = [
    { href: '/sims', label: 'Audience Overview', exact: true },
    { href: '/sims/roles', label: 'Role Explorer (120)', exact: false },
    { href: '/sims/icons', label: 'Icon & Card_N Explorer (745)', exact: false },
  ];
</script>

<nav class="sims-subnav" aria-label="Audience studios">
  {#each items as item (item.href)}
    {@const active = item.exact
      ? page.url.pathname === item.href
      : page.url.pathname.startsWith(item.href)}
    <a href={item.href} class="sub-link" class:is-active={active} aria-current={active ? 'page' : undefined}>
      {item.label}
    </a>
  {/each}
</nav>

<style>
  .sims-subnav {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .sub-link {
    padding: 5px 11px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    font-size: 12px;
    font-weight: 500;
    color: var(--ink-muted);
    transition: background-color 110ms ease, color 110ms ease, border-color 110ms ease;
  }

  .sub-link:hover {
    color: var(--ink-primary);
    border-color: var(--ink-primary);
  }

  .sub-link.is-active {
    background: var(--accent-select);
    border-color: var(--accent-select);
    color: var(--surface);
  }
</style>
