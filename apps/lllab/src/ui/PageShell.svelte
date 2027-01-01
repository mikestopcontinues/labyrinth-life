<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './PageShell.module.css';

  interface Props {
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { class: className, children }: Props = $props();
</script>

<div class={[styles.shell, className]}>{@render children?.()}</div>
