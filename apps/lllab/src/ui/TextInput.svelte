<script lang="ts">
  import type { FormEventHandler, KeyboardEventHandler } from 'svelte/elements';
  import styles from './Controls.module.css';

  interface Props {
    readonly id?: string;
    readonly name?: string;
    readonly type?: 'text' | 'search' | 'number';
    value?: string;
    readonly placeholder?: string;
    readonly disabled?: boolean;
    readonly title?: string;
    readonly 'aria-label'?: string;
    readonly class?: string;
    readonly oninput?: FormEventHandler<HTMLInputElement>;
    readonly onkeydown?: KeyboardEventHandler<HTMLInputElement>;
  }

  let {
    id,
    name,
    type = 'text',
    value = $bindable(''),
    placeholder,
    disabled,
    title,
    'aria-label': ariaLabel,
    class: className,
    oninput,
    onkeydown,
  }: Props = $props();
</script>

<input
  {id}
  {name}
  {type}
  bind:value
  {placeholder}
  {disabled}
  {title}
  aria-label={ariaLabel}
  class={[styles.input, className]}
  {oninput}
  {onkeydown}
/>
