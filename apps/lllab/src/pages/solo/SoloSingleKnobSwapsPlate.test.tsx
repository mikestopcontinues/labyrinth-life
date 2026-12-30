import { render } from '@solidjs/web';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { SoloSingleKnobSwap } from '~/lib/domain/solo';
import { SoloSingleKnobSwapsPlate } from './SoloSingleKnobSwapsPlate';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof SoloSingleKnobSwapsPlate>) {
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

describe('SoloSingleKnobSwapsPlate', () => {
  it('renders clean 1-line empty state when there are zero 1-knob neighbors', () => {
    const host = mount(() => <SoloSingleKnobSwapsPlate swaps={[]} onSelectConfig={vi.fn()} />);

    expect(host.querySelector('#solo-single-knob-swaps')).toBeTruthy();
    expect(host.textContent).toContain('No exact 1-knob neighbors in this wave.');
    expect(host.querySelector('table')).toBeNull();
  });

  it('renders enum values, control badges, click, and Enter/Space keyboard selection', () => {
    const onSelectConfig = vi.fn();
    const swaps: SoloSingleKnobSwap[] = [
      {
        axis: 'archetype.scoring',
        fromValue: 'strict-sightline',
        toValue: 'distance-scaled(cap=3)',
        neighborConfigId: 'n-dist',
        neighborLabel: 'p/dist',
        neighborIsControl: false,
        deltaSoloScore: 3.25,
        deltaSoloBgg: 0.08,
        deltaWinRate: 0.04,
      },
      {
        axis: 'common.charm_command',
        fromValue: 'verbatim-pawn',
        toValue: 'dead-charm-command',
        neighborConfigId: 'n-ctrl',
        neighborLabel: 'p/dist#dead-cc',
        neighborIsControl: true,
        deltaSoloScore: -18.5,
        deltaSoloBgg: null,
        deltaWinRate: null,
      },
    ];
    const host = mount(() => (
      <SoloSingleKnobSwapsPlate swaps={swaps} onSelectConfig={onSelectConfig} />
    ));

    expect(host.textContent).toContain('Scoring');
    expect(host.textContent).toContain('Distance-scaled (cap 3)');
    expect(host.textContent).toContain('control');

    const rows = host.querySelectorAll('tbody tr');
    expect(rows).toHaveLength(2);
    (rows[0] as HTMLTableRowElement).click();
    expect(onSelectConfig).toHaveBeenCalledWith('n-dist');

    rows[1]!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    expect(onSelectConfig).toHaveBeenCalledWith('n-ctrl');

    rows[0]!.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
    expect(onSelectConfig).toHaveBeenCalledTimes(3);
    expect(onSelectConfig).toHaveBeenLastCalledWith('n-dist');
  });
});
