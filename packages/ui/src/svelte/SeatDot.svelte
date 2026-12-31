<script lang="ts">
  import { CANONICAL_SEAT_COLORS } from '@lablife/contract';
  import styles from '../badges.module.css';
  import type { SeatDotProps } from './types';

  let {
    color,
    seatIndex = 0,
    size = 'md',
    title,
    ariaLabel,
    class: className = '',
  }: SeatDotProps = $props();

  const resolvedColor = $derived(
    color ?? CANONICAL_SEAT_COLORS[seatIndex % CANONICAL_SEAT_COLORS.length] ?? '#0e0e11',
  );
  const dotClass = $derived([styles.seatDot, size === 'sm' ? styles.seatDotSm : '', className]);
</script>

{#if ariaLabel}
  <span
    class={dotClass}
    style:background={resolvedColor}
    {title}
    role="img"
    aria-label={ariaLabel}
  ></span>
{:else}
  <span class={dotClass} style:background={resolvedColor} {title} aria-hidden="true"></span>
{/if}
