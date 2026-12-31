<script lang="ts">
  import { page } from '$app/state';
  import { initEngine, isEngineReady } from '@lablife/engine';
  import { untrack } from 'svelte';
  import SoloPlayTabletop from '../components/SoloPlayTabletop.svelte';
  import { isSoloPresetId } from '../controllers/soloAdapters';
  import styles from './PlayPage.module.css';
  import PlayTabletop from './PlayTabletop.svelte';

  let engineReady = $state(isEngineReady());
  let engineError = $state<string | null>(null);
  let retrySeq = $state(0);

  const soloParam = $derived(page.url.searchParams.get('solo') ?? undefined);
  const modeParam = $derived(page.url.searchParams.get('mode') ?? undefined);
  const seedParam = $derived(page.url.searchParams.get('seed') ?? undefined);

  const isSolo = $derived(modeParam === 'solo' || soloParam !== undefined);
  const soloPresetId = $derived(isSoloPresetId(soloParam) ? soloParam : 'shadow-hunt-clean');
  const soloSeed = $derived(seedParam ?? 'solo-default');

  $effect(() => {
    const attempt = retrySeq;
    if (attempt < 0) return undefined;
    if (isEngineReady()) {
      untrack(() => {
        engineReady = true;
      });
      return undefined;
    }
    let active = true;
    untrack(() => {
      engineError = null;
    });
    void initEngine()
      .then(() => {
        if (active) engineReady = true;
      })
      .catch((err: unknown) => {
        if (active) {
          engineError = err instanceof Error ? err.message : String(err);
        }
      });
    return () => {
      active = false;
    };
  });
</script>

{#if engineReady}
  {#if isSolo}
    <SoloPlayTabletop presetId={soloPresetId} seed={soloSeed} />
  {:else}
    <PlayTabletop />
  {/if}
{:else}
  <div class={styles.playViewport}>
    <div class={styles.engineStatus} role="status" aria-live="polite">
      {#if engineError}
        <div class={styles.engineErrorBox} role="alert">
          <p class={styles.engineStatusText}>Could not load the game engine: {engineError}</p>
          <button
            type="button"
            class={styles.engineRetryBtn}
            onclick={() => {
              retrySeq += 1;
            }}
          >
            Retry
          </button>
        </div>
      {:else}
        <p class={styles.engineStatusText}>Loading tabletop engine…</p>
      {/if}
    </div>
  </div>
{/if}
