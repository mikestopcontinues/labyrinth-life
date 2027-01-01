<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { MouseEventHandler } from 'svelte/elements';
  import { buttonClassName } from './buttonClass';
  import type { ButtonSize, ButtonVariant } from './types';

  interface Props {
    readonly variant?: ButtonVariant;
    readonly size?: ButtonSize;
    readonly active?: boolean;
    readonly type?: 'button' | 'submit' | 'reset';
    readonly disabled?: boolean;
    readonly title?: string;
    readonly id?: string;
    readonly class?: string;
    readonly 'aria-label'?: string;
    readonly 'aria-pressed'?: boolean | 'true' | 'false' | 'mixed';
    readonly 'aria-expanded'?: boolean | 'true' | 'false';
    readonly onclick?: MouseEventHandler<HTMLButtonElement>;
    readonly children?: Snippet;
  }

  let {
    variant,
    size,
    active,
    type = 'button',
    disabled,
    title,
    id,
    class: className,
    'aria-label': ariaLabel,
    'aria-pressed': ariaPressed,
    'aria-expanded': ariaExpanded,
    onclick,
    children,
  }: Props = $props();
</script>

<button
  {id}
  {type}
  {disabled}
  {title}
  aria-label={ariaLabel}
  aria-pressed={ariaPressed}
  aria-expanded={ariaExpanded}
  class={buttonClassName(variant, size, active, className)}
  {onclick}
>
  {@render children?.()}
</button>
