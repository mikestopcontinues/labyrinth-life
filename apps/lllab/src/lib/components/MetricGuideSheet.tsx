import * as Dialog from '@kobalte/core/dialog';
import { X } from '@lucide/solid';
import { For, Show } from 'solid-js';
import { METRIC_GUIDE } from '$lib/domain/ruleset';
import styles from './MetricGuideSheet.module.css';

export interface MetricGuideSheetProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

const GROUPS = [
  { id: 'ai', label: 'AlphaZero CRN Mechanics' },
  { id: 'audience', label: 'BGG Audience & Market Model' },
  { id: 'evidence', label: 'Sample Precision & Gates' },
] as const;

export function MetricGuideSheet(props: MetricGuideSheetProps) {
  return (
    <Dialog.Root open={props.open} onOpenChange={props.onOpenChange}>
      <Dialog.Portal>
        <Dialog.Overlay class="ll-overlay" />
        <Dialog.Content class="ll-dialog">
          <header class={styles.guideHead}>
            <div>
              <span class="eyebrow">Field Guide</span>
              <Dialog.Title class={styles.guideTitle}>
                What every LLLab metric measures
              </Dialog.Title>
            </div>
            <Dialog.CloseButton class="btn btn-quiet" aria-label="Close metric guide">
              <X size={15} />
            </Dialog.CloseButton>
          </header>

          <div class={styles.guideBody}>
            <For each={GROUPS}>
              {(grp) => (
                <section>
                  <h3 class={`eyebrow ${styles.groupTitle}`}>{grp.label}</h3>
                  <dl class={styles.metricDl}>
                    <For each={METRIC_GUIDE.filter((m) => m.group === grp.id)}>
                      {(item) => (
                        <div class={styles.metricItem}>
                          <dt>
                            <strong>{item.name}</strong>
                            <span class={`mono ${styles.unit}`}>
                              {item.unit} · {item.direction}
                            </span>
                          </dt>
                          <dd>
                            <p>{item.plainEnglish}</p>
                            <Show when={item.caveat}>
                              {(cav) => <p class={styles.caveat}>Caveat: {cav()}</p>}
                            </Show>
                          </dd>
                        </div>
                      )}
                    </For>
                  </dl>
                </section>
              )}
            </For>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
