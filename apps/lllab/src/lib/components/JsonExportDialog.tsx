import * as Dialog from '@kobalte/core/dialog';
import { Check, Copy, X } from '@lucide/solid';
import { createSignal, onCleanup, Show } from 'solid-js';
import { Button, buttonClassName } from '~/ui';
import styles from './JsonExportDialog.module.css';

export interface JsonExportDialogProps {
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly eyebrow: string;
  readonly title: string;
  readonly payload: string;
}

export function JsonExportDialog(props: JsonExportDialogProps) {
  const [copied, setCopied] = createSignal(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  onCleanup(() => {
    if (copyTimer !== undefined) clearTimeout(copyTimer);
  });

  async function copyExport() {
    try {
      await navigator.clipboard.writeText(props.payload);
      setCopied(true);
      if (copyTimer !== undefined) clearTimeout(copyTimer);
      copyTimer = setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  }

  return (
    <Dialog.Root open={props.open} onOpenChange={(next) => props.onOpenChange(next)}>
      <Dialog.Portal>
        <Dialog.Overlay class="ll-overlay" />
        <Dialog.Content class="ll-dialog">
          <header class={styles.dlgHead}>
            <div>
              <span class="eyebrow">{props.eyebrow}</span>
              <Dialog.Title class={styles.dlgTitle}>{props.title}</Dialog.Title>
            </div>
            <Dialog.CloseButton class={buttonClassName('quiet')} aria-label="Close export dialog">
              <X size={15} />
            </Dialog.CloseButton>
          </header>
          <div class={styles.dlgActions}>
            <Button variant="primary" onClick={() => void copyExport()}>
              <Show
                when={copied()}
                fallback={
                  <>
                    <Copy size={13} />
                    <span>Copy JSON</span>
                  </>
                }
              >
                <Check size={13} />
                <span>Copied to clipboard</span>
              </Show>
            </Button>
          </div>
          <pre class={`${styles.exportPre} mono`}>{props.payload}</pre>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
