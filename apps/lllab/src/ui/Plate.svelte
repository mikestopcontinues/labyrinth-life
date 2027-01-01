<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { AriaRole, ClassValue } from 'svelte/elements';
  import styles from './Plate.module.css';
  import type { PlateVariant } from './types';

  interface Props {
    readonly id?: string;
    readonly role?: AriaRole;
    readonly 'aria-label'?: string;
    readonly variant?: PlateVariant;
    readonly class?: ClassValue;
    readonly children?: Snippet;
  }

  let {
    id,
    role,
    'aria-label': ariaLabel,
    variant = 'default',
    class: className,
    children,
  }: Props = $props();

  const variantClass = $derived(
    variant === 'soft' ? styles.soft : variant === 'danger' ? styles.danger : undefined,
  );
</script>

<section {id} {role} aria-label={ariaLabel} class={[styles.plate, variantClass, className]}>
  {@render children?.()}
</section>
