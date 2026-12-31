import type { SvgButtonAttrs, SvgButtonPropsOptions } from './types';

/**
 * Builds keyboard-accessible Svelte 5 ARIA button attributes for interactive SVG controls
 * (`<g>`, `<svg>`), activating on click and on `Enter` / `Space` while preventing scroll on `Space`.
 */
export function svgButtonAttrs(options: SvgButtonPropsOptions): SvgButtonAttrs {
  return {
    role: 'button',
    tabindex: 0,
    ...(options.label !== undefined ? { 'aria-label': options.label } : {}),
    onclick: (e: MouseEvent) => {
      e.stopPropagation();
      if (options.shouldIgnoreClick?.()) return;
      options.onActivate();
    },
    onkeydown: (e: KeyboardEvent) => {
      if (e.key === 'Enter' || e.key === ' ' || e.code === 'Space') {
        e.preventDefault();
        e.stopPropagation();
        options.onActivate();
      }
    },
  };
}
