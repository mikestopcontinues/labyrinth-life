<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { X } from '@lucide/svelte';
  import { METRIC_GUIDE } from '$lib/domain/ruleset';

  interface Props {
    open: boolean;
    onOpenChange: (open: boolean) => void;
  }

  let { open = $bindable(), onOpenChange }: Props = $props();

  const groups = [
    { id: 'ai', label: 'AlphaZero CRN Mechanics' },
    { id: 'audience', label: 'BGG Audience & Market Model' },
    { id: 'evidence', label: 'Sample Precision & Gates' },
  ] as const;
</script>

<Dialog.Root bind:open {onOpenChange}>
  <Dialog.Portal>
    <Dialog.Overlay class="ll-overlay" />
    <Dialog.Content class="ll-dialog">
      <header class="guide-head">
        <div>
          <span class="eyebrow">Field Guide</span>
          <Dialog.Title class="guide-title">What every LLLab metric measures</Dialog.Title>
        </div>
        <Dialog.Close class="btn btn-quiet" aria-label="Close metric guide">
          <X size={15} />
        </Dialog.Close>
      </header>

      <div class="guide-body">
        {#each groups as grp (grp.id)}
          <section class="guide-group">
            <h3 class="eyebrow group-title">{grp.label}</h3>
            <dl class="metric-dl">
              {#each METRIC_GUIDE.filter((m) => m.group === grp.id) as item (item.key)}
                <div class="metric-item">
                  <dt>
                    <strong>{item.name}</strong>
                    <span class="mono unit">{item.unit} · {item.direction}</span>
                  </dt>
                  <dd>
                    <p>{item.plainEnglish}</p>
                    {#if item.caveat}
                      <p class="caveat">Caveat: {item.caveat}</p>
                    {/if}
                  </dd>
                </div>
              {/each}
            </dl>
          </section>
        {/each}
      </div>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>

<style>
  .guide-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--border-strong);
  }

  .guide-head :global(.guide-title) {
    font-size: 19px;
    font-weight: 600;
    margin-top: 2px;
    letter-spacing: -0.015em;
  }

  .guide-body {
    display: grid;
    gap: 18px;
    margin-top: 14px;
  }

  .group-title {
    margin-bottom: 8px;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .metric-dl {
    display: grid;
    gap: 10px;
  }

  .metric-item {
    display: grid;
    grid-template-columns: 210px 1fr;
    gap: 14px;
    font-size: 12.5px;
    line-height: 1.45;
  }

  .metric-item dt {
    display: grid;
    gap: 2px;
    align-content: start;
  }

  .unit {
    font-size: 10.5px;
    color: var(--ink-muted);
  }

  .caveat {
    margin-top: 3px;
    font-size: 11.5px;
    color: var(--accent-caution);
  }

  @media (max-width: 680px) {
    .metric-item {
      grid-template-columns: 1fr;
      gap: 4px;
    }
  }
</style>
