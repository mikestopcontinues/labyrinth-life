<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { MouseEventHandler } from 'svelte/elements';
  import { buttonClassName } from './buttonClass';
  import type { ButtonSize, ButtonVariant } from './types';

  interface Props {
    readonly href: string;
    readonly variant?: ButtonVariant;
    readonly size?: ButtonSize;
    readonly active?: boolean;
    readonly title?: string;
    readonly target?: string;
    readonly rel?: string;
    readonly class?: string;
    readonly 'aria-label'?: string;
    readonly 'aria-current'?: 'page' | 'step' | 'location' | 'date' | 'time' | 'true' | 'false';
    readonly 'data-sveltekit-preload-data'?: 'hover' | 'tap' | 'off';
    readonly onclick?: MouseEventHandler<HTMLAnchorElement>;
    readonly children?: Snippet;
  }

  let {
    href,
    variant,
    size,
    active,
    title,
    target,
    rel,
    class: className,
    'aria-label': ariaLabel,
    'aria-current': ariaCurrent,
    'data-sveltekit-preload-data': preloadData,
    onclick,
    children,
  }: Props = $props();
</script>

<a
  {href}
  {title}
  {target}
  {rel}
  aria-label={ariaLabel}
  aria-current={ariaCurrent}
  data-sveltekit-preload-data={preloadData}
  class={buttonClassName(variant, size, active, className)}
  {onclick}
>
  {@render children?.()}
</a>
