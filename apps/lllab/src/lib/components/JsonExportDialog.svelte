<script lang="ts">
  import { Dialog, DialogCloseButton, DialogTitle } from '@lablife/ui/svelte';
  import Check from '@lucide/svelte/icons/check';
  import Copy from '@lucide/svelte/icons/copy';
  import X from '@lucide/svelte/icons/x';
  import { Button, buttonClassName } from '~/ui/svelte';
  import styles from './JsonExportDialog.module.css';

  interface Props {
    open?: boolean;
    readonly onOpenChange?: (open: boolean) => void;
    readonly eyebrow: string;
    readonly title: string;
    readonly payload: string;
  }

  let { open = $bindable(false), onOpenChange, eyebrow, title, payload }: Props = $props();

  let copied = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => () => {
    if (copyTimer !== undefined) clearTimeout(copyTimer);
  });

  async function copyExport(): Promise<void> {
    try {
      await navigator.clipboard.writeText(payload);
      copied = true;
      if (copyTimer !== undefined) clearTimeout(copyTimer);
      copyTimer = setTimeout(() => {
        copied = false;
      }, 2000);
    } catch {
      copied = false;
    }
  }
</script>

<Dialog
  bind:open
  {onOpenChange}
  overlayClass={styles.overlay ?? ''}
  contentClass={styles.dialog ?? ''}
>
  <header class={styles.dlgHead}>
    <div>
      <span class="eyebrow">{eyebrow}</span>
      <DialogTitle class={styles.dlgTitle ?? ''}>{title}</DialogTitle>
    </div>
    <DialogCloseButton class={buttonClassName('quiet')} aria-label="Close export dialog">
      <X size={15} aria-hidden="true" />
    </DialogCloseButton>
  </header>
  <div class={styles.dlgActions}>
    <Button variant="primary" onclick={() => void copyExport()}>
      {#if copied}
        <Check size={13} aria-hidden="true" />
        <span>Copied to clipboard</span>
      {:else}
        <Copy size={13} aria-hidden="true" />
        <span>Copy JSON</span>
      {/if}
    </Button>
  </div>
  <pre class={[styles.exportPre, 'mono']}>{payload}</pre>
</Dialog>
