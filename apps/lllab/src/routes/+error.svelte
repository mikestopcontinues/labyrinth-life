<script lang="ts">
  import { page } from '$app/state';
  import styles from '~/App.module.css';
  import { Button, EmptyState, LinkButton, PageShell } from '~/ui/svelte';

  const isNotFound = $derived(page.status === 404);
  const errorMessage = $derived.by(() => {
    const err = page.error;
    if (!err) return 'An unexpected error occurred while rendering this plate.';
    if (err instanceof Error) return err.message;
    if (typeof err === 'object' && 'message' in err && typeof err.message === 'string') {
      return err.message;
    }
    return String(err);
  });

  function retry(): void {
    if (typeof window !== 'undefined') {
      window.location.reload();
    }
  }
</script>

<PageShell>
  <EmptyState
    variant={isNotFound ? 'default' : 'danger'}
    role={isNotFound ? undefined : 'alert'}
    eyebrow={isNotFound ? 'Plate 404 · Not found' : `Plate ${page.status} · View error`}
    title={
      isNotFound ? 'This sheet is not in the ledger' : 'This page ran into an unexpected error'
    }
  >
    {#snippet description()}
      {#if isNotFound}
        <span>
          No LLLab view is filed under <code class="mono">{page.url.pathname}</code>. Return to
          Overview to continue browsing the live rules, solo, role, and style plates.
        </span>
      {:else}
        <span class={['mono', styles.errorMsg]}>{errorMessage}</span>
      {/if}
    {/snippet}
    {#snippet actions()}
      <LinkButton href="/" variant="primary">Return to Overview</LinkButton>
      {#if !isNotFound}
        <Button onclick={retry}>Retry</Button>
      {/if}
    {/snippet}
  </EmptyState>
</PageShell>
