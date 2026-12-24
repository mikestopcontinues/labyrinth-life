import { Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import { Plate, type PlateVariant } from './Plate';
import styles from './EmptyState.module.css';

export interface EmptyStateProps {
  icon?: JSX.Element;
  eyebrow?: string;
  title: JSX.Element;
  description?: JSX.Element;
  actions?: JSX.Element;
  variant?: PlateVariant;
  role?: JSX.AriaAttributes['role'];
  class?: string;
}

export function EmptyState(props: EmptyStateProps) {
  return (
    <Plate variant={props.variant} role={props.role} class={cx(styles.empty, props.class)}>
      <Show when={props.icon}>{(ic) => <div class={styles.icon}>{ic()}</div>}</Show>
      <Show when={props.eyebrow}>{(ey) => <span class={styles.eyebrow}>{ey()}</span>}</Show>
      <h2 class={styles.title}>{props.title}</h2>
      <Show when={props.description}>{(d) => <p class={styles.desc}>{d()}</p>}</Show>
      <Show when={props.actions}>{(act) => <div class={styles.actions}>{act()}</div>}</Show>
    </Plate>
  );
}
