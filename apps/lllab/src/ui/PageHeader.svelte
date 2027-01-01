<script lang="ts">
  import type { Snippet } from 'svelte';
  import styles from './PageShell.module.css';

  interface Props {
    readonly title: string | Snippet;
    readonly subtitle?: string | Snippet;
    readonly actions?: Snippet;
    readonly class?: string;
  }

  let { title, subtitle, actions, class: className }: Props = $props();
</script>

<header class={[styles.header, className]}>
  <div class={styles.titleBlock}>
    <h1 class={styles.title}>
      {#if typeof title === 'string'}
        {title}
      {:else}
        {@render title()}
      {/if}
    </h1>
    {#if subtitle}
      <p class={styles.subtitle}>
        {#if typeof subtitle === 'string'}
          {subtitle}
        {:else}
          {@render subtitle()}
        {/if}
      </p>
    {/if}
  </div>
  {#if actions}
    <div class={styles.actions}>{@render actions()}</div>
  {/if}
</header>
