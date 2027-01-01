<script lang="ts">
  import { getPowerThemeMeta } from '@lablife/contract';
  import {
    CANONICAL_POWER_META,
    CardSvg,
    CornerPentagon,
    EIGHT_SHOWCASE_PAIRS,
    HUE_PAIRED_ORDER,
  } from '@lablife/ui/svelte';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import { untrack } from 'svelte';
  import * as v from 'valibot';
  import { ICON_STUDIO_STORAGE_KEY, IconStorageSchema } from '~/lib/client/iconStudioState';
  import { readStorage } from '~/lib/client/persisted';
  import { iconStudioQuerySpec, useQuery } from '~/lib/client/queries.svelte';
  import IconReadabilityStudies from '~/lib/components/IconReadabilityStudies.svelte';
  import { resolveDeckCorridors } from '~/lib/domain/deckTiles';
  import {
    Disclosure,
    EmptyState,
    LinkButton,
    PageHeader,
    PageShell,
    Plate,
    PlateHeader,
  } from '~/ui';
  import { useIconCandidateStore } from './roles/useIconCandidateStore.svelte';
  import styles from './StyleOverviewPage.module.css';

  const iconQuery = useQuery(() => iconStudioQuerySpec(null));

  let selectedByPower = $state.raw<Record<string, string>>({});
  let initialized = $state(false);

  const store = useIconCandidateStore({
    getPermutations: () => iconQuery.data?.permutations,
    getSelectedByPower: () => selectedByPower,
    setSelectedByPower: (next) => {
      selectedByPower = next;
    },
    getInitialized: () => initialized,
    pruneStale: true,
  });

  let didHydrate = false;
  $effect(() => {
    if (didHydrate || typeof window === 'undefined') return;
    didHydrate = true;
    untrack(() => {
      const parsed = readStorage(ICON_STUDIO_STORAGE_KEY, v.nullable(IconStorageSchema), null);
      if (parsed?.selectedByPower) {
        selectedByPower = parsed.selectedByPower;
      }
      initialized = true;
    });
  });

  function powerLinkLabel(power: string): string {
    const meta = getPowerThemeMeta(power);
    const title = meta?.displayName ?? CANONICAL_POWER_META[power]?.displayName ?? power;
    const blurb = (meta?.blurb ?? '').toLowerCase();
    return blurb ? `${title} ${blurb} — configure icon` : `${title} — configure icon`;
  }

  function iconHref(power: string): string {
    const qs = new URLSearchParams({ power });
    return `/style/icons?${qs.toString()}`;
  }
</script>

<PageShell>
  <PageHeader title="Style Overview">
    {#snippet actions()}
      <LinkButton href="/style/icons" variant="primary">
        <span>Icon Config</span>
        <ArrowRight size={13} strokeWidth={1.8} aria-hidden="true" />
      </LinkButton>
    {/snippet}
  </PageHeader>

  {#if iconQuery.error && !iconQuery.data}
    <EmptyState
      variant="danger"
      role="alert"
      title="Could not load style overview"
      description={
        iconQuery.error instanceof Error ? iconQuery.error.message : String(iconQuery.error)
      }
    />
  {:else}
    <Plate>
      <PlateHeader title="Power Icons" />
      <div class={styles.powerGrid}>
        {#each HUE_PAIRED_ORDER as power (power)}
          <a href={iconHref(power)} class={styles.powerCell}>
            <CornerPentagon
              {power}
              iconPath={store.iconOverrides[power]}
              ariaLabel={powerLinkLabel(power)}
            />
          </a>
        {/each}
      </div>
    </Plate>

    <Plate>
      <PlateHeader title="Card Spread" />
      <div class={styles.spreadGrid}>
        {#each EIGHT_SHOWCASE_PAIRS as pair, idx (`${pair[0]}:${pair[1]}`)}
          <div class={styles.spreadCard}>
            <CardSvg
              roleText={`${CANONICAL_POWER_META[pair[0]]?.displayName ?? pair[0]}\n&\n${CANONICAL_POWER_META[pair[1]]?.displayName ?? pair[1]}`}
              powers={pair}
              corridors={resolveDeckCorridors(iconQuery.data?.canonicalTileLoops, null, pair)}
              clipId={`style-ov-spread-${idx}`}
              iconOverrides={store.iconOverrides}
            />
          </div>
        {/each}
      </div>
    </Plate>

    {#if iconQuery.data?.iconStudies}
      <Disclosure
        title="Card legibility, contrast & rotational audit"
        summary="WCAG · CVD · shape IoU · tilt angle"
      >
        <IconReadabilityStudies
          iconAudit={iconQuery.data.iconStudies.iconAudit}
          legibilityAudit={iconQuery.data.iconStudies.legibilityAudit}
        />
      </Disclosure>
    {/if}
  {/if}
</PageShell>
