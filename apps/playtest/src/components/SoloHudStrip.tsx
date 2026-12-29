import { Popover } from '@kobalte/core/popover';
import { Eye } from '@lucide/solid';
import { For, Show } from 'solid-js';
import type { SoloHudChip, SoloOpenCard } from '../controllers/soloAdapters';
import type { TableCardView } from '../controllers/tableSessionAdapter';
import styles from './FloatingScoreStrip.module.css';
import soloStyles from './SoloHudStrip.module.css';

export type SoloHudStripProps = {
  readonly title: string;
  readonly chips: readonly SoloHudChip[];
  readonly openCards: readonly SoloOpenCard[];
  readonly cardsById: Readonly<Record<number, TableCardView>>;
  readonly turn: number;
  readonly onInspectCard: (cardId: number, subtitle: string) => void;
};

export function SoloHudStrip(props: SoloHudStripProps) {
  return (
    <div class={`${styles.scoreHud} ${soloStyles.soloHud}`} aria-label="Solo status">
      <Popover>
        <Popover.Trigger
          class={`${styles.stripTrigger} ${soloStyles.soloTrigger}`}
          aria-label="View solo objectives and status"
        >
          <span class={styles.statusTag}>Solo</span>
          <span class={soloStyles.soloTitle}>{props.title}</span>
          <For each={props.chips}>
            {(chip) => (
              <span
                class={`${styles.twinSummaryChip}${chip.tier === 'secondary' ? ` ${soloStyles.chipSecondary}` : ''}`}
              >
                <span class={soloStyles.chipLabelFull}>{chip.label} </span>
                <Show when={chip.shortLabel}>
                  {(short) => (
                    <span class={soloStyles.chipLabelShort} aria-hidden="true">
                      {short()}{' '}
                    </span>
                  )}
                </Show>
                <strong>{chip.value}</strong>
              </span>
            )}
          </For>
        </Popover.Trigger>

        <Popover.Portal>
          <Popover.Content class={styles.popoverCard}>
            <div class={styles.popoverHeader}>
              <strong>{props.title}</strong>
              <span class={styles.popoverMeta}>1P Solo · Turn {props.turn}</span>
            </div>
            <div class={soloStyles.popoverChips}>
              <For each={props.chips}>
                {(chip) => (
                  <span class={styles.twinSummaryChip}>
                    {chip.label} <strong>{chip.popoverValue ?? chip.value}</strong>
                  </span>
                )}
              </For>
            </div>
            <div class={styles.detailList}>
              <For each={props.openCards}>
                {(oc) => {
                  const card = () => props.cardsById[oc.id];
                  return (
                    <button
                      type="button"
                      class={styles.goalInspectBtn}
                      onClick={() => props.onInspectCard(oc.id, oc.tag)}
                    >
                      <Eye size={13} />
                      <strong>{oc.tag}</strong>
                      <span class={styles.goalTitle}>
                        {card()?.roleName.replace(/\s+/g, ' ').trim() ?? `Card #${String(oc.id)}`}
                      </span>
                    </button>
                  );
                }}
              </For>
            </div>
          </Popover.Content>
        </Popover.Portal>
      </Popover>
    </div>
  );
}
