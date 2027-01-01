<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './Badge.module.css';
  import type { BadgeTone } from './types';

  interface Props {
    readonly tone?: BadgeTone;
    readonly title?: string;
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { tone = 'neutral', title, class: className, children }: Props = $props();

  const toneClass = $derived(
    tone === 'accent'
      ? styles.accent
      : tone === 'baseline'
        ? styles.baseline
        : tone === 'caution'
          ? styles.caution
          : tone === 'danger'
            ? styles.danger
            : undefined,
  );
</script>

<span {title} class={[styles.badge, toneClass, className]}>{@render children?.()}</span>
