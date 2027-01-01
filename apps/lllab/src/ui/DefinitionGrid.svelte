<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './DefinitionGrid.module.css';

  interface Props {
    readonly columns?: 2 | 3 | 4;
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { columns = 2, class: className, children }: Props = $props();

  const colsClass = $derived(
    columns === 3 ? styles.cols3 : columns === 4 ? styles.cols4 : styles.cols2,
  );
</script>

<dl class={[styles.grid, colsClass, className]}>{@render children?.()}</dl>
