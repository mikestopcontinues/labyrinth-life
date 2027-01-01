import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import CardSvg from './CardSvg.svelte';
import CardSvgGroup from './CardSvgGroup.svelte';
import CornerPentagon from './CornerPentagon.svelte';
import DialogHarness from './DialogHarness.svelte';
import PowerPill from './PowerPill.svelte';
import SeatDot from './SeatDot.svelte';
import { svgButtonAttrs } from './svgButtonAttrs';

const cleanups: (() => void)[] = [];

function mountHost(): HTMLDivElement {
  const host = document.createElement('div');
  document.body.append(host);
  return host;
}

function track(instance: Record<string, unknown>, host: HTMLElement): void {
  cleanups.push(() => {
    void unmount(instance);
    host.remove();
  });
}

afterEach(() => {
  while (cleanups.length > 0) {
    cleanups.pop()?.();
  }
});

describe('@lablife/ui primitives', () => {
  it('renders CardSvg with role lines, 6 power pentagons, icons, highlight ring, and stack badge', () => {
    const host = mountHost();
    const instance = mount(CardSvg, {
      target: host,
      props: {
        roleText: 'the labyrinth\narchitect',
        powers: ['logic', 'creativity'],
        corridors: ['wall', 'fork', 'loop', 'west', 'east', 'fork'],
        rotation: 2,
        roleSpin: 1,
        highlight: 'selected',
        stackCount: 2,
        clipId: 'test card:1',
        class: 'extra-card',
      },
    });
    flushSync();
    track(instance, host);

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
    expect(host.querySelector('#ll-in-test-card-1')).not.toBeNull();
    expect(host.querySelector('#ll-trim-test-card-1')).not.toBeNull();
    expect(host.querySelector('g[transform="rotate(120)"]')).not.toBeNull();
  });

  it('supports CardSvg interactive clicks, overrides, showIcons=false, and highlights', () => {
    const onClick = vi.fn();
    let ignore = false;
    const host = mountHost();
    const instance = mount(CardSvg, {
      target: host,
      props: {
        roleText: 'midnight courier',
        powers: ['gusto', 'stealth'],
        showIcons: false,
        ghost: true,
        dimmed: true,
        highlight: 'target',
        ariaLabel: 'Inspect courier',
        titleOverrides: { gusto: 'dash' },
        blurbOverrides: { gusto: 'sprint 5' },
        onClick,
        shouldIgnoreClick: () => ignore,
      },
    });
    flushSync();
    track(instance, host);

    const svg = host.querySelector('svg');
    expect(svg?.getAttribute('role')).toBe('button');
    expect(svg?.getAttribute('tabindex')).toBe('0');
    expect(svg?.getAttribute('aria-label')).toBe('Inspect courier');
    expect(host.querySelectorAll('path[fill-rule="evenodd"]')).toHaveLength(0);

    const texts = [...host.querySelectorAll('text')].map((el) => el.textContent?.trim());
    expect(texts).toContain('DASH');
    expect(texts).toContain('sprint 5');

    svg?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    expect(onClick).toHaveBeenCalledTimes(1);

    ignore = true;
    svg?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    expect(onClick).toHaveBeenCalledTimes(1);

    svg?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    expect(onClick).toHaveBeenCalledTimes(2);

    svg?.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
    expect(onClick).toHaveBeenCalledTimes(3);

    // Non-activating key ignored
    svg?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    expect(onClick).toHaveBeenCalledTimes(3);
  });

  it('reuses sharedClipPrefix in CardSvgGroup without duplicating defs and supports highlight variants', () => {
    const onClick = vi.fn();
    const host = mountHost();
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '-106 -94 212 188');
    host.append(svg);

    const instance = mount(CardSvgGroup, {
      target: svg,
      props: {
        roleText: 'quiet archivist',
        powers: ['faith', 'wit'],
        sharedClipPrefix: 'board-shared',
        highlight: 'goal-match',
        ariaLabel: 'Board card',
        onClick,
      },
    });
    flushSync();
    track(instance, host);

    expect(svg.querySelector('defs')).toBeNull();
    expect(svg.querySelector('g[clip-path="url(#board-shared-trim)"]')).not.toBeNull();
    expect(svg.querySelector('g[clip-path="url(#board-shared-in)"]')).not.toBeNull();

    const btnGroup = svg.querySelector('g[role="button"]');
    expect(btnGroup?.getAttribute('aria-label')).toBe('Board card');
    btnGroup?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    expect(onClick).toHaveBeenCalledTimes(1);

    const accentHost = mountHost();
    const accentSvg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    accentHost.append(accentSvg);
    const accentInstance = mount(CardSvgGroup, {
      target: accentSvg,
      props: {
        roleText: 'accent card',
        powers: ['brawn', 'charm'],
        highlight: 'accent',
      },
    });
    flushSync();
    track(accentInstance, accentHost);
    expect(accentSvg.querySelector('defs')).not.toBeNull();
  });

  it('renders CornerPentagon in full and compact modes', () => {
    const fullHost = mountHost();
    const full = mount(CornerPentagon, {
      target: fullHost,
      props: { power: 'gusto', selected: true },
    });
    flushSync();
    track(full, fullHost);

    expect(fullHost.querySelector('svg')?.getAttribute('role')).toBe('img');
    const texts = [...fullHost.querySelectorAll('text')].map((t) => t.textContent?.trim());
    expect(texts[0]).toBe('GUSTO');
    expect(texts[1]).toBe('move again');
    expect(fullHost.querySelector('svg')?.textContent).toContain('GUSTO move again');
    expect(fullHost.querySelectorAll('path')[0]?.getAttribute('stroke')).toBe('#1b5e7a');

    const compactHost = mountHost();
    const compact = mount(CornerPentagon, {
      target: compactHost,
      props: {
        power: 'unknown-power',
        compact: true,
        iconPath: 'M0 0 L5 5 Z',
        ariaLabel: 'Custom compact pentagon',
      },
    });
    flushSync();
    track(compact, compactHost);

    expect(compactHost.querySelector('svg')?.getAttribute('aria-label')).toBe(
      'Custom compact pentagon',
    );
    expect(compactHost.querySelectorAll('text')).toHaveLength(0);
    expect(compactHost.querySelectorAll('path')[0]?.getAttribute('fill')).toBe('#dddddd');
    expect(compactHost.querySelectorAll('path')[1]?.getAttribute('d')).toBe('M0 0 L5 5 Z');
  });

  it('renders PowerPill and SeatDot with accessible standalone indicator semantics', () => {
    const pillHost = mountHost();
    const pill = mount(PowerPill, {
      target: pillHost,
      props: { power: 'Gusto', title: 'Move 5 more' },
    });
    flushSync();
    track(pill, pillHost);
    expect(pillHost.querySelector('span')?.textContent).toBe('GUSTO');
    expect(pillHost.querySelector('span')?.getAttribute('title')).toBe('Move 5 more');

    const smPillHost = mountHost();
    const smPill = mount(PowerPill, {
      target: smPillHost,
      props: { power: 'Wit', size: 'sm', class: 'extra-pill' },
    });
    flushSync();
    track(smPill, smPillHost);
    expect(smPillHost.querySelector('span')?.textContent).toBe('wit');
    expect(smPillHost.querySelector('span')?.className).toContain('extra-pill');

    const labeledDotHost = mountHost();
    const labeledDot = mount(SeatDot, {
      target: labeledDotHost,
      props: { seatIndex: 1, size: 'sm', ariaLabel: 'Seat 2', title: 'Seat 2' },
    });
    flushSync();
    track(labeledDot, labeledDotHost);
    const dotEl = labeledDotHost.querySelector('span');
    expect(dotEl?.getAttribute('role')).toBe('img');
    expect(dotEl?.getAttribute('aria-label')).toBe('Seat 2');

    const decorativeDotHost = mountHost();
    const decorativeDot = mount(SeatDot, {
      target: decorativeDotHost,
      props: { color: '#112233', class: 'extra-dot' },
    });
    flushSync();
    track(decorativeDot, decorativeDotHost);
    const decEl = decorativeDotHost.querySelector('span');
    expect(decEl?.getAttribute('aria-hidden')).toBe('true');
    expect(decEl?.getAttribute('aria-label')).toBeNull();
    expect(decEl?.style.background).toBe('#112233');
  });

  it('mounts bits-ui Dialog with h2 DialogTitle and dismisses via close button and Escape', async () => {
    const onOpenChange = vi.fn();
    const host = mountHost();
    const instance = mount(DialogHarness, {
      target: host,
      props: { onOpenChange },
    });
    flushSync();
    track(instance, host);

    expect(document.body.querySelector('[role="dialog"]')).toBeNull();

    host.querySelector<HTMLButtonElement>('button')?.click();
    flushSync();

    const dialog = document.body.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog).not.toBeNull();
    expect(dialog?.className).toContain('custom-content');
    expect(document.body.querySelector('.custom-overlay')).not.toBeNull();
    expect(document.body.querySelector('.custom-pos')).not.toBeNull();

    const heading = dialog?.querySelector('h2');
    expect(heading?.textContent).toBe('Modal Heading');
    expect(heading?.className).toContain('custom-title');

    const closeBtn = dialog?.querySelector<HTMLButtonElement>('button[aria-label="Dismiss modal"]');
    expect(closeBtn).not.toBeNull();
    closeBtn?.click();
    flushSync();
    expect(onOpenChange).toHaveBeenCalledWith(false);
    await vi.waitFor(() => {
      expect(document.body.querySelector('[role="dialog"]')).toBeNull();
    });

    // Re-open and dismiss with Escape
    host.querySelector<HTMLButtonElement>('button')?.click();
    flushSync();
    const reopened = document.body.querySelector<HTMLElement>('[role="dialog"]');
    expect(reopened).not.toBeNull();
    reopened?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    flushSync();
    expect(onOpenChange).toHaveBeenLastCalledWith(false);
    await vi.waitFor(() => {
      expect(document.body.querySelector('[role="dialog"]')).toBeNull();
    });
  });

  it('svgButtonAttrs activates on click/Enter/Space and omits aria-label when undefined', () => {
    const onActivate = vi.fn();
    const attrs = svgButtonAttrs({ onActivate });
    expect(attrs.role).toBe('button');
    expect(attrs.tabindex).toBe(0);
    expect('aria-label' in attrs).toBe(false);

    const ev = new KeyboardEvent('keydown', { key: ' ', code: 'Space', cancelable: true });
    const preventDefault = vi.spyOn(ev, 'preventDefault');
    const stopPropagation = vi.spyOn(ev, 'stopPropagation');
    attrs.onkeydown(ev);
    expect(preventDefault).toHaveBeenCalledTimes(1);
    expect(stopPropagation).toHaveBeenCalledTimes(1);
    expect(onActivate).toHaveBeenCalledTimes(1);
  });
});
