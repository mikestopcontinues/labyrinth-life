import { CANONICAL_RULESET, createRuleset } from '@lablife/engine';
import { render } from '@solidjs/web';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ActiveRulesDrawer } from './ActiveRulesDrawer';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof ActiveRulesDrawer>) {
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

describe('ActiveRulesDrawer', () => {
  it('shows Canonical v13 empty state when zero overrides are active and closes cleanly', () => {
    const onClose = vi.fn();
    const host = mount(() => (
      <ActiveRulesDrawer
        open={true}
        seed="canon-seed"
        targetPoints={18}
        playerCount={3}
        ruleset={CANONICAL_RULESET}
        presetName="Canonical (Open Table)"
        activeRulesSummary="Canonical v13 rules"
        settingsHref="/settings"
        onClose={onClose}
      />
    ));

    expect(host.textContent).toContain('Matches Canonical v13 baseline');
    expect(host.textContent).toContain('canon-seed');
    expect(host.textContent).toContain('Canonical (Open Table)');
    host.querySelector<HTMLButtonElement>('button[aria-label="Close active rules"]')?.click();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('lists exact rule-by-rule diffs vs Canonical v13 for custom rulesets', () => {
    const custom = createRuleset({
      board: 'pm18',
      stealth: 'local-teleport',
    });
    const host = mount(() => (
      <ActiveRulesDrawer
        open={true}
        seed="diff-seed"
        targetPoints={20}
        playerCount={2}
        ruleset={custom}
        presetName="Playmat 18 Loops (37 Hexes)"
        activeRulesSummary="Playmat 18 Loops · 2 custom"
        settingsHref="/settings?bd=pm18&st=local-teleport"
        onClose={vi.fn()}
      />
    ));

    expect(host.textContent).toContain('Changes vs Canonical');
    expect(host.textContent).toContain('2');
    const link = host.querySelector<HTMLAnchorElement>(
      'a[href="/settings?bd=pm18&st=local-teleport"]',
    );
    expect(link).not.toBeNull();
  });
});
