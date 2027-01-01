<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './MetricTile.module.css';
  import type { MetricTileTone } from './types';

  interface Props {
    readonly label: string;
    readonly value: string | Snippet;
    readonly note?: string | Snippet;
    readonly tone?: MetricTileTone;
    readonly title?: string;
    readonly class?: string;
  }

  let { label, value, note, tone = 'default', title, class: className }: Props = $props();

  const toneClass = $derived(
    tone === 'accent'
      ? styles.tileAccent
      : tone === 'caution'
        ? styles.tileCaution
        : tone === 'danger'
          ? styles.tileDanger
          : undefined,
  );
</script>

<div {title} class={[styles.tile, toneClass, className]}>
  <span class={styles.label}>{label}</span>
  <strong class={styles.value}>
    {#if typeof value === 'string'}
      {value}
    {:else}
      {@render value()}
    {/if}
  </strong>
  {#if note}
    <span class={styles.note}>
      {#if typeof note === 'string'}
        {note}
      {:else}
        {@render note()}
      {/if}
    </span>
  {/if}
</div>
