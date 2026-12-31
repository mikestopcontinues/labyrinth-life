<script lang="ts">
  import { getPowerThemeMeta } from '@lablife/contract';
  import styles from '../badges.module.css';
  import type { PowerPillProps } from './types';

  let { power, label, size = 'md', title, class: className = '' }: PowerPillProps = $props();

  const key = $derived(power.toLowerCase());
  const bg = $derived(getPowerThemeMeta(key)?.hex ?? '#e5e7eb');
  const text = $derived(label ?? (size === 'sm' ? key : key.toUpperCase()));
</script>

<span
  class={[styles.powerPill, size === 'sm' ? styles.powerPillSm : '', className]}
  style:background={bg}
  {title}
>
  {text}
</span>
