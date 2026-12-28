export interface SvgButtonPropsOptions {
  readonly label?: string;
  readonly onActivate: () => void;
  readonly shouldIgnoreClick?: () => boolean;
}

export interface SvgButtonAttrs {
  readonly role: 'button';
  readonly tabindex: 0;
  readonly 'aria-label'?: string;
  readonly onClick: (e: MouseEvent) => void;
  readonly onKeyDown: (e: KeyboardEvent) => void;
}

/**
 * Builds keyboard-accessible ARIA button props for interactive SVG controls (`<g>`, `<svg>`),
 * activating on click and on `Enter` / `Space` while preventing page scroll on `Space`.
 */
export function svgButtonProps(options: SvgButtonPropsOptions): SvgButtonAttrs {
  return {
    role: 'button',
    tabindex: 0,
    ...(options.label !== undefined ? { 'aria-label': options.label } : {}),
    onClick: (e: MouseEvent) => {
      e.stopPropagation();
      if (options.shouldIgnoreClick?.()) return;
      options.onActivate();
    },
    onKeyDown: (e: KeyboardEvent) => {
      if (e.key === 'Enter' || e.key === ' ' || e.code === 'Space') {
        e.preventDefault();
        e.stopPropagation();
        options.onActivate();
      }
    },
  };
}
