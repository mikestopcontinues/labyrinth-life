<script lang="ts">
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import type { Snippet } from 'svelte';
  import styles from './Disclosure.module.css';

  interface Props {
    readonly id?: string;
    readonly title: string | Snippet;
    readonly summary?: string | Snippet;
    open?: boolean;
    readonly defaultOpen?: boolean;
    readonly class?: string;
    readonly ontoggle?: (open: boolean) => void;
    readonly children?: Snippet;
  }

  let {
    id,
    title,
    summary,
    open = $bindable(),
    defaultOpen = false,
    class: className,
    ontoggle,
    children,
  }: Props = $props();
</script>

<details
  {id}
  class={[styles.details, className]}
  open={open !== undefined ? open : defaultOpen}
  ontoggle={(e) => {
    const next = e.currentTarget.open;
    if (open !== undefined) open = next;
    ontoggle?.(next);
  }}
>
  <summary class={styles.summary}>
    <ChevronRight size={14} strokeWidth={1.9} class={styles.chevron} aria-hidden="true" />
    <span class={styles.title}>
      {#if typeof title === 'string'}
        {title}
      {:else}
        {@render title()}
      {/if}
    </span>
    {#if summary}
      <span class={styles.meta}>
        {#if typeof summary === 'string'}
          {summary}
        {:else}
          {@render summary()}
        {/if}
      </span>
    {/if}
  </summary>
  <div class={styles.content}>{@render children?.()}</div>
</details>
