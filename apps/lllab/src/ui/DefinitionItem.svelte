<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './DefinitionGrid.module.css';

  interface Props {
    readonly label: string;
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { label, class: className, children }: Props = $props();
</script>

<div class={[styles.item, className]}>
  <dt class={styles.term}>{label}</dt>
  <dd class={styles.desc}>{@render children?.()}</dd>
</div>
