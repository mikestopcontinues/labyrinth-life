<script lang="ts">
  import { page } from '$app/state';
  import ReportsPage from '~/pages/ReportsPage.svelte';
</script>

<ReportsPage slug={page.params.slug} />
