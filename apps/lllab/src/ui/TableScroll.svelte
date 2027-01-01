<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './DataTable.module.css';

  interface Props {
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { class: className, children }: Props = $props();
</script>

<div class={[styles.scroll, className]}>{@render children?.()}</div>
