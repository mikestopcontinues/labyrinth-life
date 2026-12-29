import { render } from '@solidjs/web';
import { createSignal, flush } from 'solid-js';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { MetricGuideSheet } from './MetricGuideSheet';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof MetricGuideSheet>) {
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

describe('MetricGuideSheet', () => {
  it('renders via shared @lablife/ui Dialog, reorders focused group first, and closes cleanly', async () => {
    window.scrollTo = vi.fn();
    const onOpenChange = vi.fn();
    const [open, setOpen] = createSignal(false);

    mount(() => (
      <MetricGuideSheet
        open={open()}
        onOpenChange={(next) => {
          onOpenChange(next);
          setOpen(next);
        }}
        focusGroup="audience"
      />
    ));

    expect(document.querySelector('[role="dialog"]')).toBeNull();

    setOpen(true);
    flush();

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
    flush();
    expect(onOpenChange).toHaveBeenCalledWith(false);
    await vi.waitFor(() => {
      expect(document.querySelector('[role="dialog"]')).toBeNull();
    });
  });
});
