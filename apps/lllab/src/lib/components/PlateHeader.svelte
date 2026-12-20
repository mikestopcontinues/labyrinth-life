<script lang="ts">
  interface Props {
    figure: string;
    title: string;
    caption: string;
    controls?: import('svelte').Snippet;
  }

  let { figure, title, caption, controls }: Props = $props();
</script>

<header class="plate-head">
  <div class="plate-copy">
    <span class="eyebrow">{figure}</span>
    <h2 class="plate-title">{title}</h2>
    <p class="plate-caption">{caption}</p>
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
    gap: 8px;
    padding: 13px 16px 10px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .plate-copy {
    display: grid;
    gap: 3px;
    min-width: 0;
  }

  .plate-title {
    font-size: 15.5px;
    font-weight: 600;
    letter-spacing: -0.015em;
    line-height: 1.25;
    color: var(--ink-primary);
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

  @media (max-width: 820px) {
    .plate-head {
      flex-direction: column;
    }
  }
</style>
