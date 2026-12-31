<script lang="ts">
  import { page } from '$app/state';
  import styles from '../main.module.css';

  const message = $derived(page.error?.message ?? 'Unexpected error');
</script>

<div role="alert" class={styles.routeError}>
  <h2>Could not load this view</h2>
  <p>{message}</p>
  <button type="button" onclick={() => window.location.reload()}>Retry</button>
</div>
