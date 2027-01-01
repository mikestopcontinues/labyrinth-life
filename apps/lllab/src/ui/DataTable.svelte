<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './DataTable.module.css';

  interface Props {
    readonly interactive?: boolean;
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { interactive = false, class: className, children }: Props = $props();
</script>

<table class={[styles.table, interactive && styles.interactive, className]}>
  {@render children?.()}
</table>
