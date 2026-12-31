import type { SoloPresetId } from '@lablife/engine';
import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import { createMountRegistry } from '../test/mount';
import SoloModePicker from './SoloModePicker.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
});

describe('SoloModePicker', () => {
  it('renders only the 4 top confirmed modes with no variant switcher and selects cleanly', () => {
    let preset = $state<SoloPresetId>('usurpers-wake');
    const host = registry.mountHost();
    const instance = mount(SoloModePicker, {
      target: host,
      props: {
        get value() {
          return preset;
        },
        onChange: (next: SoloPresetId) => {
          preset = next;
        },
      },
    });
    flushSync();
    registry.track(instance, host);

    expect(host.querySelector('[aria-label="Solo rules variant"]')).toBeNull();
    expect(host.textContent).not.toContain('Wave 1 Simpler');
    expect(host.textContent).not.toContain('v7 Classic');

    const modeButtons = () => [
      ...(host.querySelector('[aria-label="Solo game mode"]')?.querySelectorAll('button') ?? []),
    ];
    expect(modeButtons()).toHaveLength(4);

    const auditorBtn = modeButtons().find((b) => b.textContent?.includes("Auditor's Spotlight"));
    expect(auditorBtn?.getAttribute('aria-pressed')).toBe('true');

    const grandTourBtn = modeButtons().find((b) => b.textContent?.includes('The Grand Tour'));
    grandTourBtn?.click();
    flushSync();

    expect(preset).toBe('patron-tour-dual-lens');
    expect(grandTourBtn?.getAttribute('aria-pressed')).toBe('true');
    expect(auditorBtn?.getAttribute('aria-pressed')).toBe('false');
  });
});
