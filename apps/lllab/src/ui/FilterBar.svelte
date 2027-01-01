<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './Controls.module.css';

  interface Props {
    readonly 'aria-label'?: string;
    readonly meta?: Snippet;
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { 'aria-label': ariaLabel, meta, class: className, children }: Props = $props();
</script>

<div class={[styles.filterBar, className]} role="group" aria-label={ariaLabel}>
  {@render children?.()}
  {#if meta}
    <span class={styles.filterMeta}>{@render meta()}</span>
  {/if}
</div>
