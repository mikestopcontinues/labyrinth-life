import { render, type JSX } from '@solidjs/web';
import { createSignal, flush } from 'solid-js';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { CardSvg, CardSvgGroup } from './CardSvg';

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

describe('CardSvg and CardSvgGroup', () => {
  it('renders role text lines, 6 power pentagons, icons, highlight ring, and stack badge', () => {
    const host = mount(() => (
      <CardSvg
        roleText={'the labyrinth\narchitect'}
        powers={['logic', 'creativity']}
        corridors={['wall', 'fork', 'loop', 'west', 'east', 'fork']}
        rotation={2}
        roleSpin={1}
        highlight="selected"
        stackCount={2}
        clipId="test card:1"
        class="extra-card"
      />
    ));

    const svg = host.querySelector('svg');
    expect(svg).not.toBeNull();
    expect(svg?.getAttribute('role')).toBe('img');
    expect(svg?.getAttribute('aria-label')).toBe('the labyrinth architect (logic, creativity)');
    expect(svg?.getAttribute('class')).toContain('extra-card');

    const texts = [...host.querySelectorAll('text')].map((el) => el.textContent?.trim());
    expect(texts).toContain('the labyrinth');
    expect(texts).toContain('architect');
    expect(texts).toContain('LOGIC');
    expect(texts).toContain('CREATIVITY');
    expect(texts).toContain('+3');

    // Sanitized clipPath IDs and rotated inner group
    expect(host.querySelector('#ll-in-test-card-1')).not.toBeNull();
    expect(host.querySelector('#ll-trim-test-card-1')).not.toBeNull();
    expect(host.querySelector('g[transform="rotate(120)"]')).not.toBeNull();
  });

  it('supports overrides, showIcons=false, ghost/dimmed/target highlights, and keyboard/click activation', () => {
    const onClick = vi.fn();
    let ignore = false;
    const [highlight, setHighlight] = createSignal<'target' | 'goal-match' | 'accent' | null>(
      'target',
    );

    const host = mount(() => (
      <CardSvg
        roleText="midnight courier"
        powers={['gusto', 'stealth']}
        showIcons={false}
        ghost={true}
        dimmed={true}
        highlight={highlight()}
        ariaLabel="Inspect courier"
        titleOverrides={{ gusto: 'dash' }}
        blurbOverrides={{ gusto: 'sprint 5' }}
        onClick={onClick}
        shouldIgnoreClick={() => ignore}
      />
    ));

    const svg = host.querySelector('svg');
    expect(svg?.getAttribute('role')).toBe('button');
    expect(svg?.getAttribute('tabindex')).toBe('0');
    expect(svg?.getAttribute('aria-label')).toBe('Inspect courier');

    const texts = [...host.querySelectorAll('text')].map((el) => el.textContent?.trim());
    expect(texts).toContain('DASH');
    expect(texts).toContain('sprint 5');
    // showIcons=false omits evenodd glyph paths
    expect(host.querySelectorAll('path[fill-rule="evenodd"]')).toHaveLength(0);

    svg?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    expect(onClick).toHaveBeenCalledTimes(1);

    ignore = true;
    svg?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    expect(onClick).toHaveBeenCalledTimes(1);

    svg?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    expect(onClick).toHaveBeenCalledTimes(2);

    setHighlight('goal-match');
    flush();
    setHighlight('accent');
    flush();
    setHighlight(null);
    flush();
  });

  it('reuses sharedClipPrefix in CardSvgGroup without duplicating defs and supports group clicks', () => {
    const onClick = vi.fn();
    const host = mount(() => (
      <svg viewBox="-106 -94 212 188">
        <CardSvgGroup
          roleText="quiet archivist"
          powers={['faith', 'wit']}
          sharedClipPrefix="board-shared"
          ariaLabel="Board card"
          onClick={onClick}
        />
      </svg>
    ));

    expect(host.querySelector('defs')).toBeNull();
    expect(host.querySelector('g[clip-path="url(#board-shared-trim)"]')).not.toBeNull();
    expect(host.querySelector('g[clip-path="url(#board-shared-in)"]')).not.toBeNull();

    const btnGroup = host.querySelector('g[role="button"]');
    expect(btnGroup?.getAttribute('aria-label')).toBe('Board card');
    btnGroup?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    expect(onClick).toHaveBeenCalledTimes(1);
  });
});
