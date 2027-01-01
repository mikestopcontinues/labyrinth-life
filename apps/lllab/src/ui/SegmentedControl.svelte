<script lang="ts" generics="T extends string">
  import styles from './Controls.module.css';
  import type { SegmentedOption } from './types';

  interface Props {
    readonly 'aria-label': string;
    readonly value: T;
    readonly options: readonly SegmentedOption<T>[];
    readonly onchange: (value: T) => void;
    readonly class?: string;
  }

  let { 'aria-label': ariaLabel, value, options, onchange, class: className }: Props = $props();
</script>

<div class={[styles.segmented, className]} role="group" aria-label={ariaLabel}>
  {#each options as opt (opt.value)}
    <button
      type="button"
      class={[styles.segOption, value === opt.value && styles.segActive]}
      aria-pressed={value === opt.value}
      title={opt.title}
      onclick={() => onchange(opt.value)}
    >
      {opt.label}
    </button>
  {/each}
</div>
