import { describe, expect, it, vi } from 'vitest';
import { svgButtonProps } from './svgButtonProps';

describe('svgButtonProps', () => {
  it('sets role, tabindex, aria-label, and triggers activation on click and Enter/Space', () => {
    const onActivate = vi.fn();
    const attrs = svgButtonProps({ label: 'Place card at (0, 0)', onActivate });

    expect(attrs.role).toBe('button');
    expect(attrs.tabindex).toBe(0);
    expect(attrs['aria-label']).toBe('Place card at (0, 0)');

    const clickStop = vi.fn();
    attrs.onClick({ stopPropagation: clickStop } as unknown as MouseEvent);
    expect(clickStop).toHaveBeenCalledTimes(1);
    expect(onActivate).toHaveBeenCalledTimes(1);

    const enterPrevent = vi.fn();
    const enterStop = vi.fn();
    attrs.onKeyDown({
      key: 'Enter',
      code: 'Enter',
      preventDefault: enterPrevent,
      stopPropagation: enterStop,
    } as unknown as KeyboardEvent);
    expect(enterPrevent).toHaveBeenCalledTimes(1);
    expect(enterStop).toHaveBeenCalledTimes(1);
    expect(onActivate).toHaveBeenCalledTimes(2);

    const spacePrevent = vi.fn();
    const spaceStop = vi.fn();
    attrs.onKeyDown({
      key: ' ',
      code: 'Space',
      preventDefault: spacePrevent,
      stopPropagation: spaceStop,
    } as unknown as KeyboardEvent);
    expect(spacePrevent).toHaveBeenCalledTimes(1);
    expect(spaceStop).toHaveBeenCalledTimes(1);
    expect(onActivate).toHaveBeenCalledTimes(3);

    const otherPrevent = vi.fn();
    const otherStop = vi.fn();
    attrs.onKeyDown({
      key: 'Tab',
      code: 'Tab',
      preventDefault: otherPrevent,
      stopPropagation: otherStop,
    } as unknown as KeyboardEvent);
    expect(otherPrevent).not.toHaveBeenCalled();
    expect(otherStop).not.toHaveBeenCalled();
    expect(onActivate).toHaveBeenCalledTimes(3);
  });

  it('omits aria-label when unspecified and respects shouldIgnoreClick without blocking keyboard activation', () => {
    const onActivate = vi.fn();
    let dragged = true;
    const attrs = svgButtonProps({
      onActivate,
      shouldIgnoreClick: () => dragged,
    });

    expect('aria-label' in attrs).toBe(false);

    attrs.onClick({ stopPropagation: vi.fn() } as unknown as MouseEvent);
    expect(onActivate).not.toHaveBeenCalled();

    // Keyboard activation still succeeds even when a prior pointer gesture left dragged=true
    attrs.onKeyDown({
      key: 'Spacebar',
      code: 'Space',
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as KeyboardEvent);
    expect(onActivate).toHaveBeenCalledTimes(1);

    dragged = false;
    attrs.onClick({ stopPropagation: vi.fn() } as unknown as MouseEvent);
    expect(onActivate).toHaveBeenCalledTimes(2);
  });
});
