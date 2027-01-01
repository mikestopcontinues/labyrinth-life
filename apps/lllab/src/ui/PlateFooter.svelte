<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './Plate.module.css';

  interface Props {
    readonly class?: string;
    readonly children?: Snippet;
  }

  let { class: className, children }: Props = $props();
</script>

<footer class={[styles.footer, className]}>{@render children?.()}</footer>
