<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './Plate.module.css';

  interface Props {
    readonly number?: string;
    readonly title: string | Snippet;
    readonly controls?: Snippet;
    readonly stacked?: boolean;
    readonly class?: string;
  }

  let { number, title, controls, stacked = false, class: className }: Props = $props();
</script>

<header class={[styles.header, stacked && styles.headerStacked, className]}>
  <div class={styles.headerCopy}>
    <h2 class={styles.headerTitle}>
      {#if number}
        <span class={styles.headerNum}>{number}</span>
        <span class={styles.headerSep} aria-hidden="true">·</span>
      {/if}
      {#if typeof title === 'string'}
        {title}
      {:else}
        {@render title()}
      {/if}
    </h2>
  </div>
  {#if controls}
    <div class={styles.headerControls}>{@render controls()}</div>
  {/if}
</header>
