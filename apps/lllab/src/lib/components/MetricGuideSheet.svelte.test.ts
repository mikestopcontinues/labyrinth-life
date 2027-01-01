import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import MetricGuideSheet from './MetricGuideSheet.svelte';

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

describe('MetricGuideSheet', () => {
  it('renders via shared @lablife/ui Dialog, reorders focused group first, and closes cleanly', async () => {
    window.scrollTo = vi.fn();
    const onOpenChange = vi.fn<(next: boolean) => void>();

    const host = mountHost();
    const app = mount(MetricGuideSheet, {
      target: host,
      props: {
        open: true,
        onOpenChange,
        focusGroup: 'audience',
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog).not.toBeNull();
    expect(dialog?.textContent).toContain('What every LLLab metric measures');

    const groupHeadings = [...dialog!.querySelectorAll('h3')].map((h) => h.textContent?.trim());
    expect(groupHeadings).toEqual([
      'Player & Market Model',
      'AI Playtest Metrics',
      'Sample Size & Checks',
      'Role & Card Studio',
    ]);

    const closeBtn = document.querySelector<HTMLButtonElement>(
      'button[aria-label="Close metric guide"]',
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
