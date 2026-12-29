import { render } from '@solidjs/web';
import { afterEach, describe, expect, it } from 'vitest';
import { CornerPentagon } from './CornerPentagon';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof CornerPentagon>) {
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

describe('CornerPentagon', () => {
  it('renders full power title, blurb, icon glyph, and selected stroke accent', () => {
    const host = mount(() => <CornerPentagon power="gusto" selected={true} />);

    const svg = host.querySelector('svg');
    expect(svg?.getAttribute('role')).toBe('img');
    expect(svg?.getAttribute('aria-label')).toContain('corner pentagon');

    const texts = [...host.querySelectorAll('text')].map((t) => t.textContent?.trim());
    expect(texts[0]).toBe('GUSTO');
    expect(texts[1]).toBe('move again');

    const paths = host.querySelectorAll('path');
    expect(paths).toHaveLength(2);
    expect(paths[0]?.getAttribute('stroke')).toBe('#1b5e7a');
    expect(paths[1]?.getAttribute('fill-rule')).toBe('evenodd');
  });

  it('omits text in compact mode and honors custom iconPath, ariaLabel, and unknown power fallback', () => {
    const host = mount(() => (
      <CornerPentagon
        power="unknown-power"
        compact={true}
        iconPath="M0 0 L5 5 Z"
        ariaLabel="Custom compact pentagon"
      />
    ));

    const svg = host.querySelector('svg');
    expect(svg?.getAttribute('aria-label')).toBe('Custom compact pentagon');
    expect(host.querySelectorAll('text')).toHaveLength(0);

    const paths = host.querySelectorAll('path');
    expect(paths[0]?.getAttribute('fill')).toBe('#dddddd');
    expect(paths[1]?.getAttribute('d')).toBe('M0 0 L5 5 Z');
  });
});
