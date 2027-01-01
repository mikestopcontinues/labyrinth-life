<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './Layout.module.css';

  interface Props {
    readonly gap?: 'xs' | 'sm' | 'md' | 'lg';
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { gap, class: className, children }: Props = $props();

  const gapClass = $derived(
    gap === 'xs'
      ? styles.stackXs
      : gap === 'sm'
        ? styles.stackSm
        : gap === 'md'
          ? styles.stackMd
          : gap === 'lg'
            ? styles.stackLg
            : undefined,
  );
</script>

<div class={[styles.stack, gapClass, className]}>{@render children?.()}</div>
