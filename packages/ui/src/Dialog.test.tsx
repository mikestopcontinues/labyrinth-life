import { render } from '@solidjs/web';
import { createSignal, flush } from 'solid-js';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Dialog, DialogCloseButton, DialogTitle } from './Dialog';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof Dialog>) {
  const host = document.createElement('div');
  document.body.append(host);
  const dispose = render(view, host);
  disposers.push(() => {
    dispose();
    host.remove();
  });
  return host;
}

afterEach(() => {
  while (disposers.length > 0) {
    disposers.pop()?.();
  }
});

describe('Dialog', () => {
  it('mounts modal dialog content into portal when open and dismisses via close button and Escape', async () => {
    window.scrollTo = vi.fn();
    const onOpenChange = vi.fn();
    const [open, setOpen] = createSignal(false);

    mount(() => (
      <Dialog
        open={open()}
        onOpenChange={(next) => {
          onOpenChange(next);
          setOpen(next);
        }}
        ariaLabel="Test modal"
        overlayClass="custom-overlay"
        positionerClass="custom-pos"
        contentClass="custom-content"
      >
        <DialogTitle>Modal Heading</DialogTitle>
        <p>Body copy</p>
        <DialogCloseButton aria-label="Dismiss modal">Close</DialogCloseButton>
      </Dialog>
    ));

    // Closed initially: no dialog role in document
    expect(document.querySelector('[role="dialog"]')).toBeNull();

    setOpen(true);
    flush();

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog).not.toBeNull();
    expect(dialog?.className).toContain('custom-content');
    expect(dialog?.textContent).toContain('Modal Heading');
    expect(dialog?.textContent).toContain('Body copy');
    expect(document.querySelector('.custom-overlay')).not.toBeNull();
    expect(document.querySelector('.custom-pos')).not.toBeNull();

    // Clicking DialogCloseButton triggers onOpenChange(false)
    const closeBtn = document.querySelector<HTMLButtonElement>(
      'button[aria-label="Dismiss modal"]',
    );
    expect(closeBtn).not.toBeNull();
    closeBtn?.click();
    flush();
    expect(onOpenChange).toHaveBeenCalledWith(false);
    await vi.waitFor(() => {
      expect(document.querySelector('[role="dialog"]')).toBeNull();
    });

    // Re-open and dismiss with Escape key
    setOpen(true);
    flush();
    const reopened = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(reopened).not.toBeNull();
    reopened?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    flush();
    expect(onOpenChange).toHaveBeenLastCalledWith(false);
    await vi.waitFor(() => {
      expect(document.querySelector('[role="dialog"]')).toBeNull();
    });
  });
});
