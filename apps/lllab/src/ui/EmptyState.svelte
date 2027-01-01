<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { AriaRole } from 'svelte/elements';
  import styles from './EmptyState.module.css';
  import Plate from './Plate.svelte';
  import type { PlateVariant } from './types';

  interface Props {
    readonly icon?: Snippet;
    readonly eyebrow?: string;
    readonly title: string | Snippet;
    readonly description?: string | Snippet;
    readonly actions?: Snippet;
    readonly variant?: PlateVariant;
    readonly role?: AriaRole;
    readonly class?: string;
  }

  let {
    icon,
    eyebrow,
    title,
    description,
    actions,
    variant,
    role,
    class: className,
  }: Props = $props();
</script>

<Plate {variant} {role} class={[styles.empty, className].filter(Boolean).join(' ')}>
  {#if icon}
    <div class={styles.icon}>{@render icon()}</div>
  {/if}
  {#if eyebrow}
    <span class={styles.eyebrow}>{eyebrow}</span>
  {/if}
  <h2 class={styles.title}>
    {#if typeof title === 'string'}
      {title}
    {:else}
      {@render title()}
    {/if}
  </h2>
  {#if description}
    <p class={styles.desc}>
      {#if typeof description === 'string'}
        {description}
      {:else}
        {@render description()}
      {/if}
    </p>
  {/if}
  {#if actions}
    <div class={styles.actions}>{@render actions()}</div>
  {/if}
</Plate>
