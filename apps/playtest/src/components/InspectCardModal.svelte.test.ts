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
    const card = deck.find((c) => c.powers.includes('know-how')) ?? deck[0];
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
    expect(dialog?.textContent?.toUpperCase()).toContain('KNOW-HOW');
    expect(dialog?.textContent?.toUpperCase()).not.toContain('SANCTUARY');
    expect(dialog?.textContent).toContain('shield self or card');

    const closeBtn = [...document.querySelectorAll('button')].find(
      (btn) => btn.textContent?.trim() === 'Close',
    );
    expect(closeBtn).toBeDefined();
    closeBtn?.click();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('uses Solo power descriptions when descriptionOverrides are provided', () => {
    window.scrollTo = vi.fn();
    const deck = createCanonicalDeck('inspect-modal-solo-seed');
    const card = deck.find((c) => c.powers.includes('know-how') && c.powers.includes('luck'));
    expect(card).toBeDefined();
    const host = registry.mountHost();
    const instance = mount(InspectCardModal, {
      target: host,
      props: {
        card: card!,
        ruleset: createRuleset({}),
        subtitle: 'Solo hand',
        blurbOverrides: { 'know-how': 'shield 1 turn', luck: 'draw 2, keep 3' },
        descriptionOverrides: {
          'know-how': 'Shield your Explorer for 1 turn (1-turn cooldown).',
          luck: 'Draw 2 cards from the solo deck, keeping 3.',
        },
        onClose: vi.fn(),
      },
    });
    flushSync();
    registry.track(instance, host);

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog?.textContent).toContain('Shield your Explorer for 1 turn (1-turn cooldown).');
    expect(dialog?.textContent).toContain('Draw 2 cards from the solo deck, keeping 3.');
    expect(dialog?.textContent).not.toContain('7-card neighborhood');
  });
});
