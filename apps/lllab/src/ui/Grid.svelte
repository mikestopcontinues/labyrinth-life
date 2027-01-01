<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './Layout.module.css';

  interface Props {
    readonly columns?: 2 | 3 | 4;
    readonly gap?: 'sm' | 'md' | 'lg';
    readonly align?: 'stretch' | 'start';
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { columns = 2, gap = 'md', align = 'stretch', class: className, children }: Props = $props();

  const gapClass = $derived(
    gap === 'sm' ? styles.gridGapSm : gap === 'lg' ? styles.gridGapLg : undefined,
  );
  const colsClass = $derived(
    columns === 3 ? styles.cols3 : columns === 4 ? styles.cols4 : styles.cols2,
  );
</script>

<div class={[styles.grid, gapClass, colsClass, align === 'start' && styles.alignStart, className]}>
  {@render children?.()}
</div>
