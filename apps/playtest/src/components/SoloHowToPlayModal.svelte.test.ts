import { SOLO_PRESET_IDS } from '@lablife/engine';
import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { getSoloHowToPlayGuide } from '../soloRulesCopy';
import { createMountRegistry } from '../test/mount';
import SoloHowToPlayModal from './SoloHowToPlayModal.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
});

describe('SoloHowToPlayModal', () => {
  it('provides a complete plain-English guide for every solo preset without internal lab jargon', () => {
    for (const presetId of SOLO_PRESET_IDS) {
      const guide = getSoloHowToPlayGuide(presetId);
      expect(guide.title.length).toBeGreaterThan(0);
      expect(guide.goalLine.length).toBeGreaterThan(10);
      expect(guide.steps).toHaveLength(4);
      const joined = [guide.subtitle, guide.goalLine, ...guide.steps.map((s) => s.body)].join(' ');
      expect(joined).not.toMatch(/ZERO-BFS|Rung \d|\(0,\s*0\)|#dead-cc|SoloCQR|Ismcts/i);
    }
  });

  it('renders mode-specific solo rules (never MP v13 copy) and closes cleanly', () => {
    window.scrollTo = vi.fn();
    const onClose = vi.fn();
    const host = registry.mountHost();
    const inst = mount(SoloHowToPlayModal, {
      target: host,
      props: { presetId: 'shadow-hunt-clean', onClose },
    });
    flushSync();
    registry.track(inst, host);

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog).not.toBeNull();
    expect(dialog?.textContent).toContain('How to Play — Shadow Hunt');
    expect(dialog?.textContent).toContain('Score 9 points');
    expect(dialog?.textContent).toContain('Know-How shields you');
    expect(dialog?.textContent).not.toContain('v13 Rules');

    const gotIt = [...document.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === 'Got it',
    );
    expect(gotIt).toBeDefined();
    gotIt?.click();
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
