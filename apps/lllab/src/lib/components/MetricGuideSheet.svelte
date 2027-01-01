<script lang="ts">
  import { Dialog, DialogCloseButton, DialogTitle } from '@lablife/ui/svelte';
  import X from '@lucide/svelte/icons/x';
  import { METRIC_GUIDE, type MetricGuideItem } from '~/lib/domain/ruleset';
  import { buttonClassName } from '~/ui/svelte';
  import styles from './MetricGuideSheet.module.css';

  interface Props {
    open?: boolean;
    readonly onOpenChange?: (open: boolean) => void;
    readonly focusGroup?: MetricGuideItem['group'];
  }

  let { open = $bindable(false), onOpenChange, focusGroup }: Props = $props();

  const BASE_GROUPS: readonly { readonly id: MetricGuideItem['group']; readonly label: string }[] =
    [
      { id: 'ai', label: 'AI Playtest Metrics' },
      { id: 'audience', label: 'Player & Market Model' },
      { id: 'evidence', label: 'Sample Size & Checks' },
      { id: 'roles', label: 'Role & Card Studio' },
    ];

  const orderedGroups = $derived.by(() => {
    if (!focusGroup) return BASE_GROUPS;
    return [
      ...BASE_GROUPS.filter((g) => g.id === focusGroup),
      ...BASE_GROUPS.filter((g) => g.id !== focusGroup),
    ];
  });
</script>

<Dialog
  bind:open
  {onOpenChange}
  overlayClass={styles.overlay ?? ''}
  contentClass={styles.dialog ?? ''}
>
  <header class={styles.guideHead}>
    <div>
      <span class="eyebrow">Field Guide</span>
      <DialogTitle class={styles.guideTitle ?? ''}>What every LLLab metric measures</DialogTitle>
    </div>
    <DialogCloseButton class={buttonClassName('quiet')} aria-label="Close metric guide">
      <X size={15} aria-hidden="true" />
    </DialogCloseButton>
  </header>

  <div class={styles.guideBody}>
    {#each orderedGroups as grp (grp.id)}
      <section>
        <h3 class={['eyebrow', styles.groupTitle]}>{grp.label}</h3>
        <dl class={styles.metricDl}>
          {#each METRIC_GUIDE.filter((m) => m.group === grp.id) as item (item.name)}
            <div class={styles.metricItem}>
              <dt>
                <strong>{item.name}</strong>
                <span class={['mono', styles.unit]}>{item.unit} · {item.direction}</span>
              </dt>
              <dd>
                <p>{item.plainEnglish}</p>
                {#if item.caveat}
                  <p class={styles.caveat}>Caveat: {item.caveat}</p>
                {/if}
              </dd>
            </div>
          {/each}
        </dl>
      </section>
    {/each}
  </div>
</Dialog>
