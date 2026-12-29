import * as KobalteDialog from '@kobalte/core/dialog';
import type { JSX } from '@solidjs/web';
import styles from './Dialog.module.css';

export type DialogProps = {
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly ariaLabel?: string;
  readonly overlayClass?: string;
  readonly positionerClass?: string;
  readonly contentClass?: string;
  readonly children: JSX.Element;
};

export const DialogTitle = KobalteDialog.Title;
export const DialogCloseButton = KobalteDialog.CloseButton;

/**
 * Accessible headless-backed modal dialog primitive wrapping `@kobalte/core/dialog`
 * with focus trapping, `Esc` dismiss, backdrop click dismiss, and ARIA dialog semantics.
 */
export function Dialog(props: DialogProps) {
  return (
    <KobalteDialog.Root open={props.open} onOpenChange={(open) => props.onOpenChange(open)}>
      <KobalteDialog.Portal>
        <KobalteDialog.Overlay
          class={`${styles.overlay}${props.overlayClass ? ` ${props.overlayClass}` : ''}`}
        />
        <div
          class={`${styles.positioner}${props.positionerClass ? ` ${props.positionerClass}` : ''}`}
        >
          <KobalteDialog.Content
            class={`${styles.content}${props.contentClass ? ` ${props.contentClass}` : ''}`}
            aria-label={props.ariaLabel}
          >
            {props.children}
          </KobalteDialog.Content>
        </div>
      </KobalteDialog.Portal>
    </KobalteDialog.Root>
  );
}
