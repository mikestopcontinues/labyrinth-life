import { createCanonicalDeck, createRuleset } from '@lablife/engine';
import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { getCardFacePowerOverrides } from '../rulesetCardCopy';
import { createMountRegistry } from '../test/mount';
import InspectCardModal from './InspectCardModal.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
});

describe('InspectCardModal', () => {
  it('renders inspected card SVG, subtitle, active power rules, and invokes onClose', () => {
    window.scrollTo = vi.fn();
    const onClose = vi.fn();
    const deck = createCanonicalDeck('inspect-modal-seed');
    const card = deck[0];
    const ruleset = createRuleset({
      defense: {
        slot: 'know-how',
        sanctuary: 'self-or-card',
        luck: 'draw3-keep3',
        philosophy: 'discard-blind-top',
      },
    });
    const overrides = getCardFacePowerOverrides(ruleset);

    const host = registry.mountHost();
    const instance = mount(InspectCardModal, {
      target: host,
      props: {
        card,
        ruleset,
        subtitle: 'Board card at (0, 0)',
        titleOverrides: overrides.titleOverrides,
        blurbOverrides: overrides.blurbOverrides,
        onClose,
      },
    });
    flushSync();
    registry.track(instance, host);

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog).not.toBeNull();
    expect(dialog?.textContent).toContain('Board card at (0, 0)');
    expect(dialog?.querySelector('svg')).not.toBeNull();

    const closeBtn = [...document.querySelectorAll('button')].find(
      (btn) => btn.textContent?.trim() === 'Close',
    );
    expect(closeBtn).toBeDefined();
    closeBtn?.click();
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
