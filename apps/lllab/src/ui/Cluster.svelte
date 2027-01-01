<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './Layout.module.css';

  interface Props {
    readonly gap?: 'xs' | 'sm' | 'md';
    readonly justify?: 'start' | 'between' | 'end';
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { gap = 'sm', justify = 'start', class: className, children }: Props = $props();

  const gapClass = $derived(
    gap === 'xs' ? styles.clusterXs : gap === 'md' ? styles.clusterMd : undefined,
  );
  const justifyClass = $derived(
    justify === 'between'
      ? styles.justifyBetween
      : justify === 'end'
        ? styles.justifyEnd
        : undefined,
  );
</script>

<div class={[styles.cluster, gapClass, justifyClass, className]}>{@render children?.()}</div>
