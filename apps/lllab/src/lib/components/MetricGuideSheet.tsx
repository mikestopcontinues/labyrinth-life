import { Dialog, DialogCloseButton, DialogTitle } from '@lablife/ui';
import { X } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import { METRIC_GUIDE, type MetricGuideItem } from '~/lib/domain/ruleset';
import { buttonClassName } from '~/ui';
import styles from './MetricGuideSheet.module.css';

export interface MetricGuideSheetProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  focusGroup?: MetricGuideItem['group'];
}

const BASE_GROUPS: readonly { id: MetricGuideItem['group']; label: string }[] = [
  { id: 'ai', label: 'AI Playtest Metrics' },
  { id: 'audience', label: 'Player & Market Model' },
  { id: 'evidence', label: 'Sample Size & Checks' },
  { id: 'roles', label: 'Role & Card Studio' },
];

export function MetricGuideSheet(props: MetricGuideSheetProps) {
  const orderedGroups = createMemo(() => {
    const fg = props.focusGroup;
    if (!fg) return BASE_GROUPS;
    return [...BASE_GROUPS.filter((g) => g.id === fg), ...BASE_GROUPS.filter((g) => g.id !== fg)];
  });

  return (
    <Dialog
      open={props.open}
      onOpenChange={props.onOpenChange}
      overlayClass={styles.overlay}
      contentClass={styles.dialog}
    >
      <header class={styles.guideHead}>
        <div>
          <span class="eyebrow">Field Guide</span>
          <DialogTitle class={styles.guideTitle}>What every LLLab metric measures</DialogTitle>
        </div>
        <DialogCloseButton class={buttonClassName('quiet')} aria-label="Close metric guide">
          <X size={15} />
        </DialogCloseButton>
      </header>

      <div class={styles.guideBody}>
        <For each={orderedGroups()}>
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
    </Dialog>
  );
}
