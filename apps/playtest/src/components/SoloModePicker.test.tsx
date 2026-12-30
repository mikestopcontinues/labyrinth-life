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
  it('renders only 4 unique cards per variant and preserves archetype when switching variants', () => {
    const [preset, setPreset] = createSignal<SoloPresetId>('usurpers-wake');
    const host = mount(() => <SoloModePicker value={preset()} onChange={setPreset} />);

    const modeButtons = () => [
      ...(host.querySelector('[aria-label="Solo game mode"]')?.querySelectorAll('button') ?? []),
    ];
    expect(modeButtons()).toHaveLength(4);

    const wave1Btn = [...host.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === 'Wave 1 Simpler',
    );
    expect(wave1Btn?.getAttribute('aria-pressed')).toBe('false');
    wave1Btn?.click();
    flush();

    expect(preset()).toBe('usurpers-wake-clean');
    expect(wave1Btn?.getAttribute('aria-pressed')).toBe('true');
    expect(modeButtons()).toHaveLength(4);

    const v7Btn = [...host.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === 'v7 Classic',
    );
    v7Btn?.click();
    flush();
    expect(preset()).toBe('usurpers-wake');
    expect(modeButtons()).toHaveLength(4);
  });
});
