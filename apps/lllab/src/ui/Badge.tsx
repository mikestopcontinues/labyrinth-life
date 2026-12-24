import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import styles from './Badge.module.css';

export type BadgeTone = 'neutral' | 'accent' | 'baseline' | 'caution' | 'danger';

export interface BadgeProps {
  tone?: BadgeTone;
  title?: string;
  class?: string;
  children: JSX.Element;
}

export function Badge(props: BadgeProps) {
  return (
    <span
      title={props.title}
      class={cx(
        styles.badge,
        props.tone === 'accent' && styles.accent,
        props.tone === 'baseline' && styles.baseline,
        props.tone === 'caution' && styles.caution,
        props.tone === 'danger' && styles.danger,
        props.class,
      )}
    >
      {props.children}
    </span>
  );
}

export interface LowConfMarkProps {
  title?: string;
  class?: string;
}

export function LowConfMark(props: LowConfMarkProps) {
  return (
    <span
      class={cx(styles.lowConf, props.class)}
      title={props.title ?? 'Low confidence'}
      aria-label="Low confidence"
    >
      ◌
    </span>
  );
}

export interface PowerSwatchProps {
  color: string;
  class?: string;
}

export function PowerSwatch(props: PowerSwatchProps) {
  return <i class={cx(styles.swatch, props.class)} style={{ background: props.color }} />;
}
