<script lang="ts">
  interface Props {
    number?: string;
    title: string;
    caption?: string;
    controls?: import('svelte').Snippet;
  }

  let { number, title, caption, controls }: Props = $props();
</script>

<header class="plate-head">
  <div class="plate-copy">
    <h2 class="plate-title">
      {#if number}<span class="plate-num mono">{number}</span><span class="plate-sep">·</span>{/if}{title}
    </h2>
    {#if caption}
      <p class="plate-caption">{caption}</p>
    {/if}
  </div>
  {#if controls}
    <div class="plate-controls">
      {@render controls()}
    </div>
  {/if}
</header>

<style>
  .plate-head {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 12px 16px 10px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .plate-copy {
    display: grid;
    gap: 3px;
    min-width: 0;
  }

  .plate-title {
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.015em;
    line-height: 1.28;
    color: var(--ink-primary);
  }

  .plate-num {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--ink-muted);
  }

  .plate-sep {
    margin: 0 7px;
    color: var(--border-strong);
    font-weight: 400;
  }

  .plate-caption {
    font-size: 11px;
    color: var(--ink-muted);
    font-family: var(--font-mono);
  }

  .plate-controls {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
</style>
