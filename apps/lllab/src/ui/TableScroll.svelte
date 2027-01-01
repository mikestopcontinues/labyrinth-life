<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './DataTable.module.css';

  interface Props {
    readonly class?: string;
    readonly 'aria-label'?: string;
    readonly children?: Snippet;
  }

  let {
    class: className,
    'aria-label': ariaLabel = 'Scrollable table',
    children,
  }: Props = $props();
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -- WCAG 2.1.1: scrollable table wrapper must be keyboard-focusable (required by axe scrollable-region-focusable). -->
<div class={[styles.scroll, className]} role="region" aria-label={ariaLabel} tabindex={0}>
  {@render children?.()}
</div>
