<script lang="ts">
  import type { SoloPresetId } from '@lablife/engine';
  import { Dialog, DialogCloseButton, DialogTitle } from '@lablife/ui';
  import X from '@lucide/svelte/icons/x';
  import { getSoloHowToPlayGuide } from '../soloRulesCopy';
  import styles from './HowToPlayModal.module.css';
  import ui from './ui.module.css';

  interface Props {
    readonly presetId: SoloPresetId;
    readonly onClose: () => void;
  }

  let { presetId, onClose }: Props = $props();

  const guide = $derived(getSoloHowToPlayGuide(presetId));
</script>

<Dialog
  open={true}
  onOpenChange={(open) => {
    if (!open) onClose();
  }}
  ariaLabel={`How to play ${guide.title}`}
  contentClass={styles.sheet}
>
  <header class={styles.header}>
    <div>
      <DialogTitle>How to Play — {guide.title}</DialogTitle>
      <p>{guide.subtitle}</p>
    </div>
    <DialogCloseButton class={styles.closeBtn} aria-label="Close">
      <X size={16} />
    </DialogCloseButton>
  </header>

  <div class={styles.body}>
    <p><strong>Goal:</strong> {guide.goalLine}</p>

    {#each guide.steps as step, idx (step.heading)}
      <section class={styles.step}>
        <span class={styles.stepNum}>{idx + 1}</span>
        <div>
          <h3>{step.heading}</h3>
          <p>{step.body}</p>
        </div>
      </section>
    {/each}
  </div>

  <footer class={styles.footer}>
    <span class={styles.shortcutHint}>
      Shortcuts: <code>Space</code> step · <code>Q</code>/<code>E</code> rotate ·
      <code>Enter</code> confirm · <code>H</code> history · <code>Esc</code> cancel
    </span>
    <button type="button" class={ui.btnPrimary} onclick={onClose}>Got it</button>
  </footer>
</Dialog>
