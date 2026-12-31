<script lang="ts">
  import '../tokens.css';
  import type { Snippet } from 'svelte';

  let { children }: { readonly children: Snippet } = $props();

  $effect(() => {
    document.documentElement.dataset.hydrated = 'true';
  });
</script>

{@render children()}
