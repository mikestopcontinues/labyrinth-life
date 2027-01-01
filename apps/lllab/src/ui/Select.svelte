<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { ChangeEventHandler } from 'svelte/elements';
  import styles from './Controls.module.css';

  interface Props {
    readonly id?: string;
    readonly name?: string;
    value?: string;
    readonly disabled?: boolean;
    readonly title?: string;
    readonly 'aria-label'?: string;
    readonly class?: string;
    readonly onchange?: ChangeEventHandler<HTMLSelectElement>;
    readonly children?: Snippet;
  }

  let {
    id,
    name,
    value = $bindable(),
    disabled,
    title,
    'aria-label': ariaLabel,
    class: className,
    onchange,
    children,
  }: Props = $props();
</script>

<select
  {id}
  {name}
  bind:value
  {disabled}
  {title}
  aria-label={ariaLabel}
  class={[styles.select, className]}
  {onchange}
>
  {@render children?.()}
</select>
