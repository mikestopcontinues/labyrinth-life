import { createRuleset } from '@lablife/engine';
import { render } from '@solidjs/web';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PLAYTEST_CANONICAL_RULESET } from '../lockedRulesetAxes';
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
  it('shows Canonical empty state when zero overrides are active and closes cleanly', () => {
    const onClose = vi.fn();
    const host = mount(() => (
      <ActiveRulesDrawer
        open={true}
        seed="canon-seed"
        targetPoints={18}
        playerCount={3}
        ruleset={PLAYTEST_CANONICAL_RULESET}
        activeRulesSummary="Canonical rules"
        settingsHref="/settings"
        onClose={onClose}
      />
    ));

    expect(host.textContent).toContain('Matches Canonical baseline');
    expect(host.textContent).toContain('canon-seed');
    host.querySelector<HTMLButtonElement>('button[aria-label="Close active rules"]')?.click();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('lists exact rule-by-rule diffs vs Canonical for custom rulesets', () => {
    const custom = createRuleset({
      ...PLAYTEST_CANONICAL_RULESET,
      marketMode: 'open3',
      midStridePlay: true,
    });
    const host = mount(() => (
      <ActiveRulesDrawer
        open={true}
        seed="diff-seed"
        targetPoints={20}
        playerCount={2}
        ruleset={custom}
        activeRulesSummary="Canonical · 2 custom"
        settingsHref="/settings?mk=open-3&ms=on"
        onClose={vi.fn()}
      />
    ));

    expect(host.textContent).toContain('Changes vs Canonical');
    expect(host.textContent).toContain('Enabled');
    const link = host.querySelector<HTMLAnchorElement>('a[href="/settings?mk=open-3&ms=on"]');
    expect(link).not.toBeNull();
  });
});
