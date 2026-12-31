import type { TileType } from '@lablife/contract';
import type { Snippet } from 'svelte';

export type CardHighlight = 'selected' | 'target' | 'goal-match' | 'accent';

export type CardSvgGroupProps = {
  readonly roleText: string;
  readonly powers: readonly [string, string] | readonly string[];
  readonly clipId?: string;
  readonly sharedClipPrefix?: string;
  readonly corridors?: readonly TileType[];
  readonly rotation?: 0 | 1 | 2 | 3 | 4 | 5;
  readonly roleSpin?: 0 | 1;
  readonly iconOverrides?: Readonly<Record<string, string>>;
  readonly titleOverrides?: Readonly<Record<string, string>>;
  readonly blurbOverrides?: Readonly<Record<string, string>>;
  readonly showIcons?: boolean;
  readonly corridorFill?: string;
  readonly ghost?: boolean;
  readonly dimmed?: boolean;
  readonly highlight?: CardHighlight | null;
  readonly stackCount?: number;
  readonly ariaLabel?: string;
  readonly onClick?: () => void;
  readonly shouldIgnoreClick?: () => boolean;
};

export type CardSvgProps = Omit<CardSvgGroupProps, 'sharedClipPrefix'> & {
  readonly class?: string;
};

export type CornerPentagonProps = {
  readonly power: string;
  readonly iconPath?: string;
  readonly selected?: boolean;
  readonly compact?: boolean;
  readonly ariaLabel?: string;
};

export type DialogProps = {
  open?: boolean;
  readonly onOpenChange?: (open: boolean) => void;
  readonly ariaLabel?: string;
  readonly overlayClass?: string;
  readonly positionerClass?: string;
  readonly contentClass?: string;
  readonly children?: Snippet;
};

export type DialogTitleProps = {
  readonly class?: string;
  readonly children?: Snippet;
};

export type DialogCloseButtonProps = {
  readonly class?: string;
  readonly 'aria-label'?: string;
  readonly children?: Snippet;
};

export type PowerPillProps = {
  readonly power: string;
  readonly label?: string;
  readonly size?: 'sm' | 'md';
  readonly title?: string;
  readonly class?: string;
};

export type SeatDotProps = {
  readonly color?: string;
  readonly seatIndex?: number;
  readonly size?: 'sm' | 'md';
  readonly title?: string;
  readonly ariaLabel?: string;
  readonly class?: string;
};

export interface SvgButtonPropsOptions {
  readonly label?: string;
  readonly onActivate: () => void;
  readonly shouldIgnoreClick?: () => boolean;
}

export interface SvgButtonAttrs {
  readonly role: 'button';
  readonly tabindex: 0;
  readonly 'aria-label'?: string;
  readonly onclick: (e: MouseEvent) => void;
  readonly onkeydown: (e: KeyboardEvent) => void;
}
