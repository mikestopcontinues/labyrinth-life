<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './Plate.module.css';

  interface Props {
    readonly flush?: boolean;
    readonly dense?: boolean;
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { flush = false, dense = false, class: className, children }: Props = $props();
</script>

<div class={[styles.body, dense && styles.bodyDense, flush && styles.bodyFlush, className]}>
  {@render children?.()}
</div>
