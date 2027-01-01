import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import JsonExportDialog from './JsonExportDialog.svelte';

const cleanups: (() => void)[] = [];

function mountHost(): HTMLDivElement {
  const host = document.createElement('div');
  document.body.append(host);
  return host;
}

afterEach(() => {
  while (cleanups.length > 0) {
    cleanups.pop()?.();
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

    const onOpenChange = vi.fn<(next: boolean) => void>();
    const payload = '{"ruleset":"kit1","score":0.91}';
    const host = mountHost();
    const app = mount(JsonExportDialog, {
      target: host,
      props: {
        open: true,
        onOpenChange,
        eyebrow: 'Export',
        title: 'Ruleset JSON',
        payload,
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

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
    flushSync();

    expect(writeText).toHaveBeenCalledWith(payload);
    expect(copyBtn?.textContent).toContain('Copied to clipboard');

    const closeBtn = document.querySelector<HTMLButtonElement>(
      'button[aria-label="Close export dialog"]',
    );
    expect(closeBtn).not.toBeNull();
    closeBtn?.click();
    flushSync();
    expect(onOpenChange).toHaveBeenCalledWith(false);
    await vi.waitFor(() => {
      expect(document.querySelector('[role="dialog"]')).toBeNull();
    });
  });
});
