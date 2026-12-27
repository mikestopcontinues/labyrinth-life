import { CANONICAL_POWER_META, CANONICAL_SEAT_COLORS } from '@lablife/contract';
import styles from './badges.module.css';

export type PowerPillProps = {
  readonly power: string;
  readonly label?: string;
  readonly size?: 'sm' | 'md';
  readonly title?: string;
  readonly class?: string;
};

export function PowerPill(props: PowerPillProps) {
  const key = () => props.power.toLowerCase();
  const bg = () => CANONICAL_POWER_META[key()]?.hex ?? '#e5e7eb';
  const text = () => props.label ?? (props.size === 'sm' ? key() : key().toUpperCase());

  return (
    <span
      class={`${styles.powerPill}${props.size === 'sm' ? ` ${styles.powerPillSm}` : ''}${props.class ? ` ${props.class}` : ''}`}
      style={{ background: bg() }}
      title={props.title}
    >
      {text()}
    </span>
  );
}

export type SeatDotProps = {
  readonly color?: string;
  readonly seatIndex?: number;
  readonly size?: 'sm' | 'md';
  readonly title?: string;
  readonly class?: string;
};

export function SeatDot(props: SeatDotProps) {
  const resolvedColor = () =>
    props.color ??
    CANONICAL_SEAT_COLORS[(props.seatIndex ?? 0) % CANONICAL_SEAT_COLORS.length] ??
    '#0e0e11';

  return (
    <span
      class={`${styles.seatDot}${props.size === 'sm' ? ` ${styles.seatDotSm}` : ''}${props.class ? ` ${props.class}` : ''}`}
      style={{ background: resolvedColor() }}
      title={props.title}
    />
  );
}
