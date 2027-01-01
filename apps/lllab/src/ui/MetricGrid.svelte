<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './MetricTile.module.css';

  interface Props {
    readonly columns?: 2 | 3 | 4 | 'auto';
    readonly gap?: 'sm' | 'md';
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { columns = 'auto', gap = 'md', class: className, children }: Props = $props();

  const colsClass = $derived(
    columns === 2
      ? styles.cols2
      : columns === 3
        ? styles.cols3
        : columns === 4
          ? styles.cols4
          : styles.colsAuto,
  );
</script>

<div class={[styles.grid, gap === 'sm' && styles.gapSm, colsClass, className]}>
  {@render children?.()}
</div>
