<script lang="ts">
  import Eye from '@lucide/svelte/icons/eye';
  import { Popover } from 'bits-ui';
  import type { SoloHudChip, SoloOpenCard } from '../controllers/soloAdapters';
  import type { TableCardView } from '../controllers/tableSessionAdapter';
  import styles from './FloatingScoreStrip.module.css';
  import soloStyles from './SoloHudStrip.module.css';

  interface Props {
    readonly title: string;
    readonly chips: readonly SoloHudChip[];
    readonly openCards: readonly SoloOpenCard[];
    readonly cardsById: Readonly<Record<number, TableCardView>>;
    readonly turn: number;
    readonly onInspectCard: (cardId: number, subtitle: string) => void;
  }

  let { title, chips, openCards, cardsById, turn, onInspectCard }: Props = $props();

  let popoverOpen = $state(false);
  let inspectTimer: number | null = null;

  function handleInspectOpenCard(cardId: number, tag: string): void {
    popoverOpen = false;
    if (inspectTimer !== null && typeof window !== 'undefined') {
      window.clearTimeout(inspectTimer);
      inspectTimer = null;
    }
    if (typeof window === 'undefined') {
      onInspectCard(cardId, tag);
      return;
    }
    // Let bits-ui Popover teardown finish before mounting the Dialog FocusScope / BodyScrollLock.
    inspectTimer = window.setTimeout(() => {
      inspectTimer = null;
      onInspectCard(cardId, tag);
    }, 40);
  }

  $effect(() => () => {
    if (inspectTimer !== null && typeof window !== 'undefined') {
      window.clearTimeout(inspectTimer);
      inspectTimer = null;
    }
  });

  const openCardItems = $derived(
    openCards.map((oc) => ({
      ...oc,
      roleTitle: cardsById[oc.id]?.roleName.replace(/\s+/g, ' ').trim() ?? `Card #${String(oc.id)}`,
    })),
  );
</script>

<div class={`${styles.scoreHud ?? ''} ${soloStyles.soloHud ?? ''}`} aria-label="Solo status">
  <Popover.Root bind:open={popoverOpen}>
    <Popover.Trigger class={`${styles.stripTrigger ?? ''} ${soloStyles.soloTrigger ?? ''}`}>
      <span class={styles.statusTag}>Solo</span>
      <span class={soloStyles.soloTitle}>{title}</span>
      {#each chips as chip (chip.label)}
        <span
          class={[
            styles.twinSummaryChip,
            { [soloStyles.chipSecondary ?? '']: chip.tier === 'secondary' },
          ]}
        >
          <span class={soloStyles.chipLabelFull}>{`${chip.label} `}</span>
          {#if chip.shortLabel}
            <span class={soloStyles.chipLabelShort} aria-hidden="true">
              {`${chip.shortLabel} `}
            </span>
          {/if}
          <strong>{chip.value}</strong>
        </span>
      {/each}
    </Popover.Trigger>

    <Popover.Portal>
      <Popover.Content class={styles.popoverCard}>
        <div class={styles.popoverHeader}>
          <strong>{title}</strong>
          <span class={styles.popoverMeta}>1P Solo · Turn {turn}</span>
        </div>
        <div class={soloStyles.popoverChips}>
          {#each chips as chip (chip.label)}
            <span class={styles.twinSummaryChip}>
              {chip.label} <strong>{chip.popoverValue ?? chip.value}</strong>
            </span>
          {/each}
        </div>
        <div class={styles.detailList}>
          {#each openCardItems as oc (`${oc.tag}-${oc.id}`)}
            <button
              type="button"
              class={styles.goalInspectBtn}
              onclick={() => handleInspectOpenCard(oc.id, oc.tag)}
            >
              <Eye size={13} />
              <strong>{oc.tag}</strong>
              <span class={styles.goalTitle}>{oc.roleTitle}</span>
            </button>
          {/each}
        </div>
      </Popover.Content>
    </Popover.Portal>
  </Popover.Root>
</div>
