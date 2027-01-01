<script lang="ts">
  import { page } from '$app/state';
  import { getPowerThemeMeta } from '@lablife/contract';
  import { CANONICAL_POWER_META, CornerPentagon, HUE_PAIRED_ORDER } from '@lablife/ui';
  import Download from '@lucide/svelte/icons/download';
  import Eye from '@lucide/svelte/icons/eye';
  import { untrack } from 'svelte';
  import * as v from 'valibot';
  import {
    ICON_STUDIO_STORAGE_KEY,
    IconStorageSchema,
    resolvePresetIconsBySetId,
    type IconCandidate,
  } from '~/lib/client/iconStudioState';
  import { readStorage, writeStorage } from '~/lib/client/persisted';
  import { iconStudioQuerySpec, useQuery } from '~/lib/client/queries.svelte';
  import {
    buildUpdatedSearchHref,
    parseIconPowerSearch,
    parseIconSearch,
    updateSearchParams,
  } from '~/lib/client/searchParams';
  import JsonExportDialog from '~/lib/components/JsonExportDialog.svelte';
  import { Button, EmptyState, LinkButton, PageHeader, PageShell, Plate, PlateHeader } from '~/ui';
  import { useIconCandidateStore } from './roles/useIconCandidateStore.svelte';
  import styles from './IconsPage.module.css';

  const initialPowerParam =
    typeof window !== 'undefined' ? parseIconPowerSearch(page.url.search) : null;
  const iconQuery = useQuery(() => iconStudioQuerySpec(initialPowerParam));

  let activePower = $state('lust');
  let activeSetId = $state('LOCKED_CANONICAL');
  let pendingDeepLinkSetId = $state<string | null>(null);
  let selectedByPower = $state.raw<Record<string, string>>({});
  let exportOpen = $state(false);
  let initialized = $state(false);

  const store = useIconCandidateStore({
    getPermutations: () => iconQuery.data?.permutations,
    getSelectedByPower: () => selectedByPower,
    getInitialized: () => initialized,
    getActivePower: () => activePower,
  });

  function powerButtonLabel(power: string): string {
    const meta = getPowerThemeMeta(power);
    const title = meta?.displayName ?? CANONICAL_POWER_META[power]?.displayName ?? power;
    const blurb = (meta?.blurb ?? '').toLowerCase();
    return blurb ? `${title} ${blurb}` : title;
  }

  let lastPushedSearch: string | null = null;
  let lastCustomSelectedByPower: Record<string, string> | null = null;

  function syncUrl(power: string, setId: string): void {
    if (typeof window === 'undefined') return;
    const nextPower = power === 'lust' ? undefined : power;
    const nextSet = setId === 'LOCKED_CANONICAL' ? undefined : setId;
    const cur = parseIconSearch(page.url.search);
    if (cur.power !== nextPower || cur.set !== nextSet) {
      const urlPatch = { power: nextPower, set: nextSet };
      const nextHref = buildUpdatedSearchHref(page.url, urlPatch);
      const qIdx = nextHref.indexOf('?');
      lastPushedSearch = qIdx >= 0 ? (nextHref.slice(qIdx).split('#')[0] ?? '') : '';
      void updateSearchParams(page.url, urlPatch);
    }
  }

  let lastSyncedSearch: string | null = null;
  $effect(() => {
    if (typeof window === 'undefined') return;
    const rawSearch = page.url.search;
    if (rawSearch === lastSyncedSearch) return;
    const isFirstHydration = lastSyncedSearch === null;
    lastSyncedSearch = rawSearch;
    if (!isFirstHydration && lastPushedSearch !== null && rawSearch === lastPushedSearch) {
      lastPushedSearch = null;
      return;
    }
    lastPushedSearch = null;
    untrack(() => {
      const search = parseIconSearch(rawSearch);
      if (isFirstHydration) {
        const parsed = readStorage(ICON_STUDIO_STORAGE_KEY, v.nullable(IconStorageSchema), null);
        if (parsed) {
          if (parsed.activePower && HUE_PAIRED_ORDER.includes(parsed.activePower)) {
            activePower = parsed.activePower;
          }
          if (parsed.activeSetId) activeSetId = parsed.activeSetId;
          if (parsed.selectedByPower) {
            selectedByPower = parsed.selectedByPower;
            if (parsed.activeSetId === 'CUSTOM') {
              lastCustomSelectedByPower = { ...parsed.selectedByPower };
            }
          }
        }
      }
      if (search.power && HUE_PAIRED_ORDER.includes(search.power)) {
        activePower = search.power;
      } else if (!isFirstHydration) {
        activePower = 'lust';
      }
      const deepLinkSet = search.set?.trim();
      if (deepLinkSet) {
        activeSetId = deepLinkSet;
        if (deepLinkSet === 'CUSTOM' && lastCustomSelectedByPower) {
          selectedByPower = { ...lastCustomSelectedByPower };
          pendingDeepLinkSetId = null;
        } else {
          pendingDeepLinkSetId = deepLinkSet;
        }
      } else if (!isFirstHydration) {
        activeSetId = 'LOCKED_CANONICAL';
        pendingDeepLinkSetId = 'LOCKED_CANONICAL';
      }
      initialized = true;
    });
  });

  // Apply matched preset set icons when deep-linking to `/style/icons?set=SOME_SET_ID`.
  $effect(() => {
    if (!initialized || !pendingDeepLinkSetId) return;
    const target = pendingDeepLinkSetId;
    const icons = resolvePresetIconsBySetId(target, store.rankedSets, store.mikeWorking);
    if (icons === null) return;
    untrack(() => {
      activeSetId = target;
      selectedByPower = icons;
      pendingDeepLinkSetId = null;
    });
  });

  // Persist user selections in localStorage.
  $effect(() => {
    if (!initialized) return;
    writeStorage(ICON_STUDIO_STORAGE_KEY, {
      activePower,
      activeSetId,
      selectedByPower,
    });
  });

  function selectPower(power: string): void {
    activePower = power;
    syncUrl(power, activeSetId);
  }

  function applySet(setId: string, icons: Record<string, string>): void {
    pendingDeepLinkSetId = null;
    activeSetId = setId;
    selectedByPower = { ...icons };
    syncUrl(activePower, setId);
  }

  function resetToLockedCanonical(): void {
    pendingDeepLinkSetId = null;
    activeSetId = 'LOCKED_CANONICAL';
    selectedByPower = {};
    syncUrl(activePower, 'LOCKED_CANONICAL');
  }

  function pickCandidate(cand: IconCandidate): void {
    pendingDeepLinkSetId = null;
    activeSetId = 'CUSTOM';
    const next = { ...selectedByPower, [cand.power]: cand.id };
    selectedByPower = next;
    lastCustomSelectedByPower = { ...next };
    syncUrl(activePower, 'CUSTOM');
  }

  const activeCandidates = $derived(store.candidatesByPower.get(activePower) ?? []);
  const activeSelectedId = $derived(
    selectedByPower[activePower] ?? store.productionDefaultIds[activePower] ?? null,
  );
  const activeMeta = $derived(CANONICAL_POWER_META[activePower]);

  const exportPayload = $derived.by(() => {
    if (!exportOpen) return '';
    const icons: Record<string, { candidateId: string; title: string; svgPathD: string }> = {};
    for (const p of HUE_PAIRED_ORDER) {
      const cid = selectedByPower[p];
      const cand = cid ? store.candidateById.get(cid) : undefined;
      icons[p] = {
        candidateId: cand?.id ?? `locked_canonical_${p}`,
        title: cand?.title ?? `Locked r=0.022 canonical ${p}`,
        svgPathD: store.resolveIconPath(p),
      };
    }
    return JSON.stringify(
      {
        exportedAt: new Date().toISOString(),
        preset: activeSetId,
        microRoundScale: 1,
        useBalancedPath: true,
        icons,
      },
      null,
      2,
    );
  });
</script>

<PageShell class={styles.iconStudio}>
  <PageHeader title="Icon Config">
    {#snippet actions()}
      <LinkButton href="/style/overview">
        <Eye size={13} strokeWidth={1.8} aria-hidden="true" />
        <span>Style Overview</span>
      </LinkButton>
      <Button variant="primary" onclick={() => (exportOpen = true)}>
        <Download size={13} aria-hidden="true" />
        <span>Export JSON</span>
      </Button>
    {/snippet}
  </PageHeader>

  {#if iconQuery.error && !iconQuery.data}
    <EmptyState
      variant="danger"
      role="alert"
      title="Could not load icon candidates"
      description={
        iconQuery.error instanceof Error ? iconQuery.error.message : String(iconQuery.error)
      }
    />
  {:else}
    <Plate class={styles.presetBar} aria-label="16-icon set presets">
      <div class={styles.presetHead}>
        <span class="eyebrow">Icon Set Presets</span>
        <span class={['mono', styles.activeSet]}>Active: <strong>{activeSetId}</strong></span>
      </div>
      <div class={styles.presetStrip}>
        <button
          type="button"
          class={[styles.presetBtn, activeSetId === 'LOCKED_CANONICAL' && styles.isActive]}
          onclick={resetToLockedCanonical}
        >
          <strong>Production Default</strong>
          <span class="mono">base theme</span>
        </button>
        {#if Object.keys(store.mikeWorking).length > 0}
          <button
            type="button"
            class={[styles.presetBtn, activeSetId === 'MIKE_WORKING' && styles.isActive]}
            onclick={() => applySet('MIKE_WORKING', { ...store.mikeWorking })}
          >
            <strong>Mike&apos;s Working 16</strong>
            <span class="mono">working selection</span>
          </button>
        {/if}
        {#each store.rankedSets as rs (rs.setId)}
          <button
            type="button"
            class={[styles.presetBtn, activeSetId === rs.setId && styles.isActive]}
            onclick={() => applySet(rs.setId, { ...rs.iconsByPower })}
            title={rs.description}
          >
            <strong>#{rs.rank} {rs.strategyTag}</strong>
            <span class="mono">
              {rs.totalSetScore100 !== undefined ? rs.totalSetScore100.toFixed(1) : '—'}
              {#if rs.maxPairwiseRotationalIou !== undefined}
                {` · overlap ${rs.maxPairwiseRotationalIou.toFixed(2)}`}
              {/if}
            </span>
          </button>
        {/each}
      </div>
    </Plate>

    <Plate>
      <PlateHeader number="#01" title="Powers" />
      <div class={styles.pentGrid}>
        {#each HUE_PAIRED_ORDER as power (power)}
          <button
            type="button"
            class={[styles.pentCell, activePower === power && styles.isActive]}
            aria-pressed={activePower === power}
            onclick={() => selectPower(power)}
          >
            <CornerPentagon
              {power}
              iconPath={store.iconOverrides[power]}
              selected={activePower === power}
              ariaLabel={powerButtonLabel(power)}
            />
          </button>
        {/each}
      </div>
    </Plate>

    <Plate>
      <PlateHeader
        number="#02"
        title={`${activeMeta?.displayName ?? activePower} Icons (${activeCandidates.length})`}
      />
      <div class={styles.candGrid}>
        {#each activeCandidates as cand (cand.id)}
          <button
            type="button"
            class={[styles.candCard, activeSelectedId === cand.id && styles.isSel]}
            aria-pressed={activeSelectedId === cand.id}
            aria-label={`#${cand.rankWithinPower} ${cand.totalScore100.toFixed(1)} — ${cand.power} option${activeSelectedId === cand.id ? ', selected' : ''}`}
            onclick={() => pickCandidate(cand)}
          >
            <div class={[styles.candTop, 'mono']}>
              <strong>#{cand.rankWithinPower}</strong>
              <span>{cand.totalScore100.toFixed(1)}</span>
            </div>
            <div class={styles.candGraphic}>
              <CornerPentagon
                power={cand.power}
                iconPath={cand.balancedSvgPathD ?? cand.svgPathD}
                compact
                selected={activeSelectedId === cand.id}
              />
            </div>
          </button>
        {/each}
      </div>
    </Plate>
  {/if}
</PageShell>

<JsonExportDialog
  bind:open={exportOpen}
  eyebrow="Icon Studio Export"
  title="Selected 16-power icon SVG paths JSON"
  payload={exportPayload}
/>
