import type { SoloPresetId } from '@lablife/engine';
import { render } from '@solidjs/web';
import { createSignal, flush } from 'solid-js';
import { afterEach, describe, expect, it } from 'vitest';
import { SoloModePicker } from './SoloModePicker';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof SoloModePicker>) {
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

describe('SoloModePicker', () => {
  it('renders only the 4 top confirmed modes with no variant switcher and selects cleanly', () => {
    const [preset, setPreset] = createSignal<SoloPresetId>('usurpers-wake');
    const host = mount(() => <SoloModePicker value={preset()} onChange={setPreset} />);

    expect(host.querySelector('[aria-label="Solo rules variant"]')).toBeNull();
    expect(host.textContent).not.toContain('Wave 1 Simpler');
    expect(host.textContent).not.toContain('v7 Classic');

    const modeButtons = () => [
      ...(host.querySelector('[aria-label="Solo game mode"]')?.querySelectorAll('button') ?? []),
    ];
    expect(modeButtons()).toHaveLength(4);

    // Legacy v7 preset value still highlights the matching archetype card cleanly
    const auditorBtn = modeButtons().find((b) => b.textContent?.includes("Auditor's Spotlight"));
    expect(auditorBtn?.getAttribute('aria-pressed')).toBe('true');

    const grandTourBtn = modeButtons().find((b) => b.textContent?.includes('The Grand Tour'));
    grandTourBtn?.click();
    flush();

    expect(preset()).toBe('patron-tour-dual-lens');
    expect(grandTourBtn?.getAttribute('aria-pressed')).toBe('true');
    expect(auditorBtn?.getAttribute('aria-pressed')).toBe('false');
  });
});
