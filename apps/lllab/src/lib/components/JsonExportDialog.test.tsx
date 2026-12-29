import { render } from '@solidjs/web';
import { createSignal, flush } from 'solid-js';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { JsonExportDialog } from './JsonExportDialog';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof JsonExportDialog>) {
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

describe('JsonExportDialog', () => {
  it('renders payload inside shared @lablife/ui Dialog, copies JSON to clipboard, and closes', async () => {
    window.scrollTo = vi.fn();
    const writeText = vi.fn<(text: string) => Promise<void>>().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });

    const onOpenChange = vi.fn();
    const [open, setOpen] = createSignal(true);
    const payload = '{"ruleset":"kit1","score":0.91}';

    mount(() => (
      <JsonExportDialog
        open={open()}
        onOpenChange={(next) => {
          onOpenChange(next);
          setOpen(next);
        }}
        eyebrow="Export"
        title="Ruleset JSON"
        payload={payload}
      />
    ));

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog).not.toBeNull();
    expect(dialog?.textContent).toContain('Ruleset JSON');
    expect(dialog?.querySelector('pre')?.textContent).toBe(payload);

    const copyBtn = [...dialog!.querySelectorAll('button')].find((btn) =>
      btn.textContent?.includes('Copy JSON'),
    );
    expect(copyBtn).toBeDefined();
    copyBtn?.click();
    await Promise.resolve();
    flush();

    expect(writeText).toHaveBeenCalledWith(payload);
    expect(copyBtn?.textContent).toContain('Copied to clipboard');

    const closeBtn = document.querySelector<HTMLButtonElement>(
      'button[aria-label="Close export dialog"]',
    );
    expect(closeBtn).not.toBeNull();
    closeBtn?.click();
    flush();
    expect(onOpenChange).toHaveBeenCalledWith(false);
    await vi.waitFor(() => {
      expect(document.querySelector('[role="dialog"]')).toBeNull();
    });
  });
});
