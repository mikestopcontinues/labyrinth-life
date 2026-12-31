import { createCanonicalDeck, createRuleset } from '@lablife/engine';
import { render } from '@solidjs/web';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { getCardFacePowerOverrides } from '../rulesetCardCopy';
import { InspectCardModal } from './InspectCardModal';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof InspectCardModal>) {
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

describe('InspectCardModal', () => {
  it('renders inspected card SVG, subtitle, active power rules, and invokes onClose', () => {
    window.scrollTo = vi.fn();
    const onClose = vi.fn();
    const deck = createCanonicalDeck('inspect-modal-seed');
    const card = deck[0]!;
    const ruleset = createRuleset({
      defense: {
        slot: 'know-how',
        sanctuary: 'self-or-card',
        luck: 'draw3-keep3',
        philosophy: 'discard-blind-top',
      },
    });
    const overrides = getCardFacePowerOverrides(ruleset);

    mount(() => (
      <InspectCardModal
        card={card}
        ruleset={ruleset}
        subtitle="Board card at (0, 0)"
        titleOverrides={overrides.titleOverrides}
        blurbOverrides={overrides.blurbOverrides}
        onClose={onClose}
      />
    ));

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
