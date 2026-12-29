import { render, type JSX } from '@solidjs/web';
import { afterEach, describe, expect, it } from 'vitest';
import { PowerPill, SeatDot } from './badges';

const disposers: (() => void)[] = [];

function mount(view: () => JSX.Element) {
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

describe('PowerPill and SeatDot', () => {
  it('renders PowerPill in default uppercase and compact lowercase modes with custom labels', () => {
    const defaultHost = mount(() => <PowerPill power="Gusto" title="Move 5 more" />);
    const defaultSpan = defaultHost.querySelector('span');
    expect(defaultSpan?.textContent).toBe('GUSTO');
    expect(defaultSpan?.getAttribute('title')).toBe('Move 5 more');

    const smallHost = mount(() => (
      <PowerPill power="unknown" size="sm" label="Custom" class="extra-pill" />
    ));
    const smallSpan = smallHost.querySelector('span');
    expect(smallSpan?.textContent).toBe('Custom');
    expect(smallSpan?.className).toContain('extra-pill');

    const fallbackSmall = mount(() => <PowerPill power="Wit" size="sm" />);
    expect(fallbackSmall.querySelector('span')?.textContent).toBe('wit');
  });

  it('renders SeatDot with explicit color or seat index fallback', () => {
    const indexedHost = mount(() => <SeatDot seatIndex={1} size="sm" title="Seat 2" />);
    const indexedSpan = indexedHost.querySelector('span');
    expect(indexedSpan?.getAttribute('title')).toBe('Seat 2');
    expect(indexedSpan?.style.background).not.toBe('');

    const customHost = mount(() => <SeatDot color="#112233" class="extra-dot" />);
    const customSpan = customHost.querySelector('span');
    expect(customSpan?.className).toContain('extra-dot');
    expect(customSpan?.style.background).toBe('rgb(17, 34, 51)');
  });
});
