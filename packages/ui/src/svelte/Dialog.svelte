<script lang="ts">
  import { Dialog as BitsDialog } from 'bits-ui';
  import styles from '../Dialog.module.css';
  import type { DialogProps } from './types';

  let {
    open = $bindable(false),
    onOpenChange,
    ariaLabel,
    overlayClass = '',
    positionerClass = '',
    contentClass = '',
    children,
  }: DialogProps = $props();

  function handleOpenChange(next: boolean): void {
    open = next;
    onOpenChange?.(next);
  }
</script>

<BitsDialog.Root {open} onOpenChange={handleOpenChange}>
  <BitsDialog.Portal>
    <BitsDialog.Overlay class={[styles.overlay, overlayClass].filter(Boolean).join(' ')} />
    <div class={[styles.positioner, positionerClass].filter(Boolean).join(' ')}>
      <BitsDialog.Content
        class={[styles.content, contentClass].filter(Boolean).join(' ')}
        aria-label={ariaLabel}
      >
        {@render children?.()}
      </BitsDialog.Content>
    </div>
  </BitsDialog.Portal>
</BitsDialog.Root>
